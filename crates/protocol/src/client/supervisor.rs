//! Keeps one engine running and connected.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use rawbyte_core::{
    CommandError, ErrorCode, RetrySafety, SentState,
    id::{ApprovalId, ProjectId},
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use tokio::{
    process::Child,
    runtime::Handle,
    sync::{Notify, watch},
    time::{Instant, sleep, timeout},
};

use super::{
    ConnectError, Connection, Identity, Launch, LaunchError, connection::unreachable,
    launch::Launched,
};
use crate::{
    handshake::Refusal,
    message::{Call, Event},
};

/// Engines started in a row before giving up.
pub const MAX_RESTARTS: usize = 5;

/// Time in which [`MAX_RESTARTS`] counts.
pub const RESTART_WINDOW: Duration = Duration::from_mins(1);

/// Pause before the next attempt.
const PAUSE: Duration = Duration::from_millis(250);

/// Attempts to connect to one running engine.
const MAX_CONNECTS: usize = 3;

/// How long a stopped call may take to say what it had already done.
const STOP_LIMIT: Duration = Duration::from_secs(20);

/// How long the engine may take to end after it was asked to.
const QUIT_LIMIT: Duration = Duration::from_secs(20);

/// Whether the engine can be used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
pub enum State {
    /// Starting or connecting. Calls fail until it is ready.
    Connecting,
    /// Calls work.
    Ready,
    /// It will not be tried again until [`Engine::retry`].
    Failed(String),
    /// [`Engine::quit`] was called.
    Closed,
}

/// Something the interface should know. Its JSON form is what the interface receives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    /// The engine can be used, or not. After every [`State::Ready`] the interface must read
    /// everything again, because it may be a new engine.
    State(State),
    /// An event from the engine.
    Event(Event),
    /// A call of the interface waits for a person. It can come again for the same call, because an
    /// action that changed is asked again.
    Asking(Asked),
    /// The person closes the app while commands run, and the app waits for their decision.
    Leaving(Unfinished),
}

/// A call and the question that it waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Asked {
    /// Ticket of the call.
    pub ticket: u64,
    /// The question.
    pub approval: ApprovalId,
}

/// Work that closing the app would end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Unfinished {
    /// How many commands run.
    pub running: usize,
}

/// A call as the interface makes it. It deliberately has no field for a role or credential,
/// and a message with an unknown field is refused.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Command name.
    pub command: String,
    /// Input as JSON.
    pub input: Box<RawValue>,
    /// Project that the interface is showing.
    pub project: Option<ProjectId>,
    /// Name of this attempt, for a safe repeat.
    pub operation: Option<String>,
    /// Number that the interface chose to stop this call with [`Engine::cancel`].
    pub ticket: Option<u64>,
}

/// Calls that can be stopped, by their ticket. A later call with the same ticket takes its place,
/// because a page that was loaded again counts from the start.
type Tickets = HashMap<u64, Arc<Notify>>;

type Listener = Arc<dyn Fn(Notice) + Send + Sync>;

struct Shared {
    launch: Launch,
    notify: Listener,
    state: watch::Sender<State>,
    connection: Mutex<Option<Arc<Connection>>>,
    next_id: AtomicU64,
    tickets: Mutex<Tickets>,
    quitting: AtomicBool,
    retry: Notify,
}

/// The engine as the app's backend sees it. Clones share one engine.
#[derive(Clone)]
pub struct Engine(Arc<Shared>);

impl Engine {
    /// Starts an engine, or takes over the one that is already running, and keeps it connected.
    ///
    /// It returns at once. `notify` hears about every change and every event. It must not wait.
    /// The engine process keeps running when the app crashes. Call [`Engine::quit`] when the
    /// person quits the app.
    pub fn start(
        runtime: &Handle,
        launch: Launch,
        notify: impl Fn(Notice) + Send + Sync + 'static,
    ) -> Self {
        let engine = Self(Arc::new(Shared {
            launch,
            notify: Arc::new(notify),
            state: watch::channel(State::Connecting).0,
            connection: Mutex::new(None),
            next_id: AtomicU64::new(1),
            tickets: Mutex::default(),
            quitting: AtomicBool::new(false),
            retry: Notify::new(),
        }));
        runtime.spawn(engine.clone().supervise());
        engine
    }

    /// Whether the engine can be used, and every later change of that.
    pub fn state(&self) -> watch::Receiver<State> {
        self.0.state.subscribe()
    }

    /// Runs a command. Dropping the future or [`Engine::cancel`] stops it, unless the request
    /// names an operation. After a cancel it still returns the engine's answer, which says what had
    /// already happened, such as how much of a request had left.
    ///
    /// While a call with a ticket waits for a person, [`Notice::Asking`] says for which question.
    pub async fn call(&self, request: Request) -> Result<Box<RawValue>, CommandError> {
        let connection = self.connection().ok_or_else(unreachable)?;
        let Some(ticket) = request.ticket else {
            return connection.call(self.number(request), None).await;
        };
        let stop = Arc::new(Notify::new());
        self.tickets().insert(ticket, Arc::clone(&stop));
        let _registered = Registered {
            engine: self,
            ticket,
            stop: Arc::clone(&stop),
        };
        let (asking, mut asked) = watch::channel(None);
        let call = self.number(request);
        let id = call.id;
        let call = connection.call(call, Some(asking));
        tokio::pin!(call);
        loop {
            tokio::select! {
                // The call has to be on its way before the engine can be told to stop it.
                biased;
                result = &mut call => return result,
                () = stop.notified() => {
                    if !connection.stop(id) {
                        return Err(stopped());
                    }
                    return timeout(STOP_LIMIT, call).await.unwrap_or_else(|_| Err(stopped()));
                }
                Ok(()) = asked.changed() => {
                    let approval = *asked.borrow_and_update();
                    if let Some(approval) = approval {
                        (self.0.notify)(Notice::Asking(Asked { ticket, approval }));
                    }
                }
            }
        }
    }

    /// Stops the call with this ticket. Nothing happens when it has already ended.
    ///
    /// It only reaches calls that were made through this value and its clones.
    pub fn cancel(&self, ticket: u64) {
        if let Some(stop) = self.tickets().get(&ticket) {
            stop.notify_one();
        }
    }

    fn tickets(&self) -> MutexGuard<'_, Tickets> {
        self.0
            .tickets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Describes what a command would do and how it would be decided, without doing it.
    pub async fn forecast(&self, request: Request) -> Result<Box<RawValue>, CommandError> {
        let connection = self.connection().ok_or_else(unreachable)?;
        connection.forecast(self.number(request)).await
    }

    /// Tries again after [`State::Failed`].
    pub fn retry(&self) {
        self.0.retry.notify_one();
    }

    /// Ends the engine because the person quits the app. Waits until its files are closed.
    ///
    /// Returns an error when the engine did not confirm. It then ends by itself once nothing
    /// needs it.
    pub async fn quit(&self) -> Result<(), CommandError> {
        self.0.quitting.store(true, Ordering::SeqCst);
        self.0.retry.notify_one();
        let Some(connection) = self.connection() else {
            self.set(&State::Closed);
            return Ok(());
        };
        let request = Request {
            command: "engine.quit".to_owned(),
            input: RawValue::from_string("{}".to_owned()).map_err(|_| unreachable())?,
            project: None,
            operation: None,
            ticket: None,
        };
        connection.call(self.number(request), None).await?;
        timeout(QUIT_LIMIT, connection.closed()).await.map_err(|_| {
            CommandError::before_send(ErrorCode::TimedOut, "The engine takes long to close.")
        })
    }

    fn next_id(&self) -> u64 {
        self.0.next_id.fetch_add(1, Ordering::Relaxed)
    }

    fn number(&self, request: Request) -> Call {
        Call {
            id: self.next_id(),
            command: request.command,
            input: request.input,
            project: request.project,
            operation: request.operation,
        }
    }

    fn connection(&self) -> Option<Arc<Connection>> {
        self.0
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set_connection(&self, connection: Option<Arc<Connection>>) {
        *self
            .0
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = connection;
    }

    fn set(&self, state: &State) {
        self.0.state.send_if_modified(|current| {
            let changed = current != state;
            if changed {
                current.clone_from(state);
                (self.0.notify)(Notice::State(state.clone()));
            }
            changed
        });
    }

    fn is_quitting(&self) -> bool {
        self.0.quitting.load(Ordering::SeqCst)
    }

    async fn supervise(self) {
        let mut starts: Vec<Instant> = Vec::new();
        while !self.is_quitting() {
            self.set(&State::Connecting);
            starts.retain(|start| start.elapsed() < RESTART_WINDOW);
            let problem = if starts.len() >= MAX_RESTARTS {
                Some("The engine stopped several times in a short time.".to_owned())
            } else {
                starts.push(Instant::now());
                self.run_once().await
            };
            if self.is_quitting() {
                break;
            }
            match problem {
                None => sleep(PAUSE).await,
                Some(reason) => {
                    self.set(&State::Failed(reason));
                    self.0.retry.notified().await;
                    starts.clear();
                }
            }
        }
        self.set(&State::Closed);
    }

    /// Starts or finds an engine and stays until it is gone. Returns a reason when trying again
    /// cannot help.
    async fn run_once(&self) -> Option<String> {
        match self.0.launch.run().await {
            Ok(Launched::New {
                mut child,
                address,
                credential,
            }) => {
                let result = self
                    .stay(&address, Identity::Credential(credential), Some(&mut child))
                    .await;
                reap(*child).await;
                result
            }
            Ok(Launched::Running { address }) => {
                let identity = Identity::Program(self.0.launch.program.clone());
                self.stay(&address, identity, None).await
            }
            Err(LaunchError::Refused(reason)) => Some(reason),
            Err(error @ LaunchError::Spawn(_)) => Some(capitalize(&error.to_string())),
            Err(_) => None,
        }
    }

    /// Connects, and connects again when only the connection broke.
    async fn stay(
        &self,
        address: &str,
        mut identity: Identity,
        mut child: Option<&mut Child>,
    ) -> Option<String> {
        let mut failures = 0;
        let mut problem = None;
        while failures < MAX_CONNECTS && !self.is_quitting() {
            let notify = Arc::clone(&self.0.notify);
            let events = move |event| notify(Notice::Event(event));
            match Connection::open(address, &identity, events).await {
                Ok((connection, next)) => {
                    identity = Identity::Credential(next);
                    failures = 0;
                    self.serve(Arc::new(connection)).await;
                }
                Err(error @ (ConnectError::Version { .. } | ConnectError::Imposter)) => {
                    return Some(explain(&error));
                }
                Err(ConnectError::Refused(Refusal::Closing)) => return None,
                Err(error) => {
                    failures = failures.saturating_add(1);
                    // The connection can break after the engine accepted the proof and before the
                    // next credential arrived. The program file is then the only proof left.
                    if matches!(error, ConnectError::Refused(Refusal::NotAllowed)) {
                        identity = Identity::Program(self.0.launch.program.clone());
                    }
                    // A crashed app's connection may need a moment to disappear.
                    problem = matches!(error, ConnectError::Refused(_)).then(|| explain(&error));
                }
            }
            let has_ended = child
                .as_mut()
                .is_some_and(|child| !matches!(child.try_wait(), Ok(None)));
            if has_ended {
                return None;
            }
            sleep(PAUSE).await;
        }
        problem
    }

    async fn serve(&self, connection: Arc<Connection>) {
        self.set_connection(Some(Arc::clone(&connection)));
        self.set(&State::Ready);
        connection.closed().await;
        self.set_connection(None);
        if !self.is_quitting() {
            self.set(&State::Connecting);
        }
    }
}

/// Forgets a ticket when its call ends in any way.
struct Registered<'a> {
    engine: &'a Engine,
    ticket: u64,
    stop: Arc<Notify>,
}

impl Drop for Registered<'_> {
    fn drop(&mut self) {
        let mut tickets = self.engine.tickets();
        if tickets
            .get(&self.ticket)
            .is_some_and(|stop| Arc::ptr_eq(stop, &self.stop))
        {
            tickets.remove(&self.ticket);
        }
    }
}

/// The interface stopped a call and the engine did not say what became of it.
fn stopped() -> CommandError {
    CommandError {
        code: ErrorCode::Cancelled,
        reason: "The call was stopped.".into(),
        sent: SentState::Unknown,
        retry: RetrySafety::Unsafe,
        next: None,
    }
}

/// Collects the exit status in the background, so that a finished engine does not stay in the
/// process list.
async fn reap(mut child: Child) {
    if timeout(PAUSE, child.wait()).await.is_err() {
        tokio::spawn(async move { child.wait().await });
    }
}

fn explain(error: &ConnectError) -> String {
    match error {
        ConnectError::Version { .. } => {
            "The running engine belongs to another version of Rawbyte. Quit it and start again."
                .to_owned()
        }
        ConnectError::Refused(Refusal::InUse) => {
            "Rawbyte is already open in another window.".to_owned()
        }
        other => format!("{}.", capitalize(&other.to_string())),
    }
}

fn capitalize(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Notice, Request, State};
    use crate::message::Event;

    /// The app's framework hands over a parsed value and not the text.
    #[test]
    fn a_request_from_the_interface_cannot_claim_a_role() {
        let request = json!({ "command": "a.b", "input": { "n": 1 }, "project": null });
        let read: Request = serde_json::from_value(request.clone()).unwrap();
        assert_eq!(read.input.get(), r#"{"n":1}"#);
        for field in ["actor", "role", "id", "credential"] {
            let mut claim = request.clone();
            claim[field] = json!("user");
            assert!(serde_json::from_value::<Request>(claim).is_err(), "{field}");
        }
    }

    #[test]
    fn notices_have_the_form_that_the_interface_expects() {
        let form = |notice: Notice| serde_json::to_value(notice).unwrap();
        assert_eq!(
            form(Notice::State(State::Ready)),
            json!({ "state": { "state": "ready" } })
        );
        assert_eq!(
            form(Notice::State(State::Failed("no".to_owned()))),
            json!({ "state": { "state": "failed", "reason": "no" } })
        );
        assert_eq!(
            form(Notice::Event(Event::Closing {})),
            json!({ "event": { "kind": "closing" } })
        );
    }
}
