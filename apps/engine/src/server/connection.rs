//! One connection after the handshake.
//!
//! Memory is bounded at every step: a client has at most [`MAX_CALLS`] calls, each keeps its
//! place until its answer is written, and events wait in a queue of fixed length that is shared
//! by all. A client that does not read loses events first and its connection after
//! [`WRITE_LIMIT`]. Nothing in the engine ever waits for a client.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rawbyte_commands::{
    Call as Request, Caller, Executor, Response,
    events::Event as Change,
    job::{JobHandle, JobState},
    operation::OperationId,
};
use rawbyte_core::{Actor, CommandError, ErrorCode, id::ProjectId};
use rawbyte_protocol::{
    frame::{self, FrameError, MAX_MESSAGE},
    message::{Asking, Call, ClientMessage, EngineMessage, Event, Failed, MAX_CALLS, Reply, Topic},
    transport::{ReadHalf, WriteHalf},
};
use serde::Serialize;
use serde_json::value::RawValue;
use tokio::{
    sync::{
        OwnedSemaphorePermit, Semaphore,
        broadcast::{self, error::RecvError},
        mpsc,
    },
    time::timeout,
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use super::door::Guest;
use crate::{
    commands::{Place, Route},
    engine::Engine,
};

/// Places that ordinary calls cannot take, so that stopping and answering always find a free one.
const RESERVED: usize = 4;
const RESERVED_FOR: [&str; 4] = [
    "traffic.stop",
    "job.cancel",
    "approval.question",
    "approval.answer",
];

/// How long the system may refuse to take the bytes of one message.
const WRITE_LIMIT: Duration = Duration::from_secs(30);

/// How long a closing engine tries to deliver the last answers.
const FAREWELL: Duration = Duration::from_secs(2);

/// An answer that waits to be written. It keeps the place of its call until then.
struct Outgoing {
    message: EngineMessage,
    _place: Option<OwnedSemaphorePermit>,
}

/// What a client wants to know or do.
enum Task {
    Run(Call),
    Forecast(Call),
}

impl Task {
    const fn call(&self) -> &Call {
        match self {
            Self::Run(call) | Self::Forecast(call) => call,
        }
    }

    /// Whether it may use a reserved place. Calls that wait for the person would otherwise keep
    /// the answer out.
    fn is_urgent(&self) -> bool {
        RESERVED_FOR.contains(&self.call().command.as_str())
    }
}

/// Calls of one connection, with a way to stop each.
#[derive(Clone, Default)]
struct Running(Arc<Mutex<HashMap<u64, CancellationToken>>>);

impl Running {
    fn lock(&self) -> MutexGuard<'_, HashMap<u64, CancellationToken>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What every connection of the app shares.
pub(super) struct Session {
    pub(super) engine: Arc<Engine>,
    executor: Executor,
    routes: BTreeMap<&'static str, Route>,
}

impl Session {
    pub(super) const fn new(
        engine: Arc<Engine>,
        executor: Executor,
        routes: BTreeMap<&'static str, Route>,
    ) -> Self {
        Self {
            engine,
            executor,
            routes,
        }
    }

    /// Serves the app until its connection ends.
    pub(super) async fn serve(
        self: Arc<Self>,
        read: ReadHalf,
        write: WriteHalf,
        guest: &Guest,
        closing: &CancellationToken,
    ) {
        let events = self.engine.listen();
        let (answers, queue) = mpsc::channel(MAX_CALLS);
        let calls = TaskTracker::new();
        let running = Running::default();
        let farewell = CancellationToken::new();
        let reading = self.read(read, &answers, &calls, &running);
        let writing = write_all(write, queue, events, &farewell);
        tokio::pin!(writing);
        tokio::select! {
            () = reading => {}
            () = &mut writing => {}
            () = guest.replaced() => {}
            () = closing.cancelled() => {
                // The commands are being stopped. Their answers still go out.
                farewell.cancel();
                calls.close();
                drop(answers);
                let last = async {
                    tokio::join!(calls.wait(), &mut writing);
                };
                tokio::select! {
                    () = last => {}
                    () = self.engine.installation.closing.cancelled() => {
                        let _ = timeout(FAREWELL, &mut writing).await;
                    }
                }
            }
        }
        for (_, call) in running.lock().drain() {
            call.cancel();
        }
    }

    /// Takes messages until the client closes the connection or sends something wrong.
    async fn read(
        self: &Arc<Self>,
        mut stream: ReadHalf,
        answers: &mpsc::Sender<Outgoing>,
        calls: &TaskTracker,
        running: &Running,
    ) {
        let places = Arc::new(Semaphore::new(MAX_CALLS));
        loop {
            let task = match frame::receive(&mut stream, MAX_MESSAGE).await {
                Ok(ClientMessage::Call(call)) => Task::Run(call),
                Ok(ClientMessage::Forecast(call)) => Task::Forecast(call),
                Ok(ClientMessage::Cancel(cancel)) => {
                    if let Some(call) = running.lock().get(&cancel.id) {
                        call.cancel();
                    }
                    continue;
                }
                Err(FrameError::Closed) => return,
                Err(error) => {
                    // After a wrong message the place of the next one is unknown.
                    self.engine
                        .log
                        .write("a connection sent a wrong message", &error);
                    return;
                }
            };
            let id = task.call().id;
            let refusal = match accept(&places, &task, running) {
                Ok((place, cancel)) => {
                    let (session, answers) = (Arc::clone(self), answers.clone());
                    let running = running.clone();
                    calls.spawn(async move {
                        let result = session.perform(task, &cancel, &answers).await;
                        running.lock().remove(&id);
                        let outgoing = Outgoing {
                            message: answer(id, result),
                            _place: Some(place),
                        };
                        let _ = answers.send(outgoing).await;
                    });
                    continue;
                }
                Err(refusal) => refusal,
            };
            // Waiting here stops reading, so a client that floods the engine only slows itself.
            let outgoing = Outgoing {
                message: answer(id, Err(refusal)),
                _place: None,
            };
            if answers.send(outgoing).await.is_err() {
                return;
            }
        }
    }

    async fn perform(
        &self,
        task: Task,
        cancel: &CancellationToken,
        answers: &mpsc::Sender<Outgoing>,
    ) -> Result<Box<RawValue>, CommandError> {
        match task {
            Task::Run(call) => self.run(call, cancel, answers).await,
            Task::Forecast(call) => self.forecast(call, cancel).await,
        }
    }

    /// Turns a message into a request of the person.
    ///
    /// SECURITY: the actor is written here and comes from the handshake. The message has no field
    /// for it.
    fn request(&self, call: Call) -> Result<(Request, Option<Route>), CommandError> {
        // An unknown command goes on without a route, and the command layer refuses it.
        let route = self.routes.get(call.command.as_str()).copied();
        let project = self.place(route, call.project)?;
        let operation = call.operation.map(OperationId::try_from).transpose()?;
        let input = Box::<str>::from(call.input).into_string().into_bytes();
        let mut request = Request::new(Caller::new(Actor::User, project), call.command, input);
        request.operation = operation;
        Ok((request, route))
    }

    fn place(
        &self,
        route: Option<Route>,
        named: Option<ProjectId>,
    ) -> Result<ProjectId, CommandError> {
        let invalid = |reason| Err(CommandError::before_send(ErrorCode::InvalidInput, reason));
        let place = route.map_or(Place::Either, |route| route.place);
        match (place, named) {
            (Place::Installation | Place::Either, None) => Ok(self.engine.installation.id()),
            (Place::Project | Place::Either, Some(id)) if self.engine.is_open(id) => Ok(id),
            (Place::Project | Place::Either, Some(_)) => Err(CommandError::before_send(
                ErrorCode::Conflict,
                "This project is not open.",
            )
            .with_next("Open the project.")),
            (Place::Installation, Some(_)) => {
                invalid("This command is not about the open project, so it must not name one.")
            }
            (Place::Project, None) => invalid("Name the project that this command is about."),
        }
    }

    async fn run(
        &self,
        call: Call,
        cancel: &CancellationToken,
        answers: &mpsc::Sender<Outgoing>,
    ) -> Result<Box<RawValue>, CommandError> {
        let id = call.id;
        let (request, route) = self.request(call)?;
        let events = self.engine.shared.events.subscribe();
        let continues = request.operation.is_some();
        let job = self.executor.start(request)?;
        let changes = route.is_some_and(|route| !route.topics.is_empty());
        if changes {
            self.engine.announce(Topic::Jobs);
        }
        let result = tokio::select! {
            result = job.result() => result,
            () = tell_questions(id, &job, events, answers) => job.result().await,
            () = cancel.cancelled() => {
                // A named operation goes on, so that repeating it returns its result.
                if !continues {
                    job.cancel();
                }
                job.result().await
            }
        };
        if changes || result.is_err() {
            self.engine.announce(Topic::Jobs);
            self.engine.announce(Topic::Activity);
        }
        match result? {
            Response::Done(reply) => {
                for topic in route.iter().flat_map(|route| route.topics) {
                    self.engine.announce(*topic);
                }
                to_json(&*reply)
            }
            Response::Waiting(_) => Err(CommandError::before_send(
                ErrorCode::ApprovalRequired,
                "A person must answer first.",
            )),
        }
    }

    async fn forecast(
        &self,
        call: Call,
        cancel: &CancellationToken,
    ) -> Result<Box<RawValue>, CommandError> {
        let (request, _) = self.request(call)?;
        tokio::select! {
            forecast = self.executor.forecast(&request) => to_json(&forecast?),
            () = cancel.cancelled() => Err(CommandError::before_send(
                ErrorCode::Cancelled,
                "The preview was stopped.",
            )),
        }
    }
}

/// Tells the client each time the call starts to wait for the person. It completes only when the
/// client or the command layer is gone.
async fn tell_questions(
    id: u64,
    job: &JobHandle,
    mut events: broadcast::Receiver<Change>,
    answers: &mpsc::Sender<Outgoing>,
) {
    let mut told = None;
    loop {
        if let JobState::WaitingForPerson(approval) = job.state()
            && told != Some(approval)
        {
            told = Some(approval);
            let outgoing = Outgoing {
                message: EngineMessage::Asking(Asking { id, approval }),
                _place: None,
            };
            if answers.send(outgoing).await.is_err() {
                return;
            }
        }
        // The state is read again after every change, so missed events do not matter.
        if matches!(events.recv().await, Err(RecvError::Closed)) {
            return;
        }
    }
}

/// Reserves a place for a call, or says why there is none.
fn accept(
    places: &Arc<Semaphore>,
    task: &Task,
    running: &Running,
) -> Result<(OwnedSemaphorePermit, CancellationToken), CommandError> {
    let busy = || {
        CommandError::before_send(ErrorCode::LimitReached, "Too many calls are running.")
            .with_next("Wait for a call to finish.")
    };
    if !task.is_urgent() && places.available_permits() <= RESERVED {
        return Err(busy());
    }
    let place = Arc::clone(places).try_acquire_owned().map_err(|_| busy())?;
    let mut calls = running.lock();
    if calls.contains_key(&task.call().id) {
        return Err(CommandError::before_send(
            ErrorCode::Conflict,
            "A running call has the same number.",
        ));
    }
    let cancel = CancellationToken::new();
    calls.insert(task.call().id, cancel.clone());
    Ok((place, cancel))
}

fn to_json(value: &impl Serialize) -> Result<Box<RawValue>, CommandError> {
    serde_json::value::to_raw_value(value).map_err(|_| {
        CommandError::before_send(
            ErrorCode::Internal,
            "The command finished, but its result cannot be shown.",
        )
    })
}

fn answer(id: u64, result: Result<Box<RawValue>, CommandError>) -> EngineMessage {
    match result {
        Ok(result) => EngineMessage::Reply(Reply { id, result }),
        Err(error) => EngineMessage::Failed(Failed { id, error }),
    }
}

/// Writes answers before events, so that a flood of events never delays an answer.
async fn write_all(
    mut stream: WriteHalf,
    mut answers: mpsc::Receiver<Outgoing>,
    mut events: broadcast::Receiver<Event>,
    farewell: &CancellationToken,
) {
    let mut has_said_goodbye = false;
    loop {
        let outgoing = tokio::select! {
            biased;
            () = farewell.cancelled(), if !has_said_goodbye => {
                has_said_goodbye = true;
                Outgoing { message: EngineMessage::Event(Event::Closing {}), _place: None }
            }
            answer = answers.recv() => match answer {
                Some(answer) => answer,
                None => return,
            },
            event = events.recv(), if !has_said_goodbye => {
                let event = match event {
                    Ok(event) => event,
                    Err(RecvError::Lagged(count)) => Event::Missed { count },
                    Err(RecvError::Closed) => return,
                };
                Outgoing { message: EngineMessage::Event(event), _place: None }
            }
        };
        if write(&mut stream, &outgoing.message).await.is_err() {
            return;
        }
    }
}

async fn write(stream: &mut WriteHalf, message: &EngineMessage) -> Result<(), FrameError> {
    let sent = frame::send(stream, message, MAX_MESSAGE);
    match timeout(WRITE_LIMIT, sent).await {
        Err(_) => Err(FrameError::Closed),
        Ok(Err(FrameError::TooLarge { .. })) if let EngineMessage::Reply(reply) = message => {
            // Nothing was written yet, so the client can still hear why there is no result.
            let error = CommandError::before_send(
                ErrorCode::TooLarge,
                "The command finished, but its result is too large to show.",
            )
            .with_next("Ask for a smaller part.");
            let failed = answer(reply.id, Err(error));
            timeout(WRITE_LIMIT, frame::send(stream, &failed, MAX_MESSAGE))
                .await
                .unwrap_or(Err(FrameError::Closed))
        }
        Ok(result) => result,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use rawbyte_protocol::{
        frame::{self, MAX_MESSAGE},
        message::{EngineMessage, Event, MAX_CALLS, Topic},
        transport::{Listener, connect},
    };
    use tokio::{sync::mpsc, time::timeout};
    use tokio_util::sync::CancellationToken;

    use super::write_all;
    use crate::commands::tests::World;

    /// The engine never waits for a client that does not read, and the client learns that it
    /// missed something.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_client_that_does_not_read_is_told_what_it_missed() {
        const EVENTS: u64 = 200_000;
        let folder = crate::testing::Folder::new();
        let listener = Listener::bind(folder.path()).unwrap();
        let (client, server) = tokio::join!(connect(listener.address()), listener.accept());
        let (_, write) = server.unwrap().split();
        let (mut read, _write) = client.unwrap().split();
        let world = World::new().await;
        let (_answers, queue) = mpsc::channel(MAX_CALLS);
        let events = world.engine.listen();
        let writer = tokio::spawn(async move {
            write_all(write, queue, events, &CancellationToken::new()).await;
        });

        let start = Instant::now();
        for _ in 0..EVENTS {
            world.engine.announce(Topic::Traffic);
        }
        assert!(start.elapsed() < Duration::from_secs(10));

        let (mut accounted, mut missed) = (0_u64, 0_u64);
        while accounted < EVENTS {
            let message = timeout(
                Duration::from_secs(10),
                frame::receive(&mut read, MAX_MESSAGE),
            );
            match message.await.expect("an event got lost silently").unwrap() {
                EngineMessage::Event(Event::Missed { count }) => {
                    missed = missed.saturating_add(count);
                    accounted = accounted.saturating_add(count);
                }
                EngineMessage::Event(_) => accounted = accounted.saturating_add(1),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(accounted, EVENTS);
        assert!(missed > 0);
        writer.abort();
    }
}
