//! One proven connection.

use std::{
    collections::{HashMap, hash_map::Entry},
    io,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rawbyte_core::{CommandError, ErrorCode, RetrySafety, SentState, id::ApprovalId};
use serde_json::value::RawValue;
use thiserror::Error;
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinSet,
    time::timeout,
};

use crate::{
    PROTOCOL,
    credential::{Credential, NoRandomness, Nonce, Side, Tag},
    frame::{self, FrameError, MAX_HANDSHAKE, MAX_MESSAGE},
    handshake::{Answer, ClientKind, Means, Opening, Proof, Refusal},
    message::{Call, Cancel, ClientMessage, EngineMessage, Event, MAX_CALLS},
    transport::{ReadHalf, Stream, WriteHalf, connect},
};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);

/// Messages waiting to be written. A caller waits when it is full.
const OUTGOING: usize = MAX_CALLS;

/// Why there is no connection.
#[derive(Debug, Error)]
pub enum ConnectError {
    /// The channel could not be opened.
    #[error("the engine cannot be reached")]
    Unreachable(#[source] io::Error),
    /// The other side did not answer in time.
    #[error("the engine did not answer in time")]
    TimedOut,
    /// The other side is not the engine that this app started or may take over.
    #[error("another program answered in place of the engine")]
    Imposter,
    /// The engine refused.
    #[error("the engine refused the connection")]
    Refused(Refusal),
    /// The app and the engine have different versions.
    #[error("the app uses protocol {PROTOCOL} and the engine uses {engine}")]
    Version {
        /// The engine's version.
        engine: u32,
    },
    /// The messages were wrong.
    #[error(transparent)]
    Frame(#[from] FrameError),
    /// No random values.
    #[error(transparent)]
    NoRandomness(#[from] NoRandomness),
}

/// How this client proves itself, and how it recognizes the engine.
#[derive(Debug)]
pub enum Identity {
    /// Both sides know this credential.
    Credential(Credential),
    /// The engine recognizes this app by its program file, and the app recognizes the engine by
    /// this one.
    Program(PathBuf),
}

impl Identity {
    const fn means(&self) -> Means {
        match self {
            Self::Credential(_) => Means::Credential,
            Self::Program(_) => Means::Program,
        }
    }
}

/// Tells the caller which confirmation its call waits for. Only the latest one counts.
pub type AskingSender = watch::Sender<Option<ApprovalId>>;

struct Waiter {
    answer: oneshot::Sender<Result<Box<RawValue>, CommandError>>,
    asking: Option<AskingSender>,
}

/// Calls that wait for an answer. `None` once the connection is closed.
#[derive(Clone)]
struct Waiting(Arc<Mutex<Option<HashMap<u64, Waiter>>>>);

impl Waiting {
    fn lock(&self) -> MutexGuard<'_, Option<HashMap<u64, Waiter>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answer(&self, id: u64, result: Result<Box<RawValue>, CommandError>) {
        let waiting = self.lock().as_mut().and_then(|calls| calls.remove(&id));
        if let Some(waiting) = waiting {
            // The caller may have stopped waiting.
            let _ = waiting.answer.send(result);
        }
    }

    fn asking(&self, id: u64, approval: ApprovalId) {
        let calls = self.lock();
        let waiter = calls.as_ref().and_then(|calls| calls.get(&id));
        if let Some(asking) = waiter.and_then(|waiter| waiter.asking.as_ref()) {
            asking.send_replace(Some(approval));
        }
    }
}

/// An open connection that both sides have proven. Dropping it closes it.
pub struct Connection {
    outgoing: mpsc::Sender<ClientMessage>,
    waiting: Waiting,
    closed: watch::Receiver<bool>,
    _tasks: JoinSet<()>,
}

impl Connection {
    /// Connects and proves both sides. Returns the credential for the next connection too.
    ///
    /// `events` receives every event. It runs on the connection's task, so it must not wait.
    pub async fn open(
        address: &str,
        identity: &Identity,
        events: impl Fn(Event) + Send + 'static,
    ) -> Result<(Self, Credential), ConnectError> {
        let opened = async {
            let stream = connect(address).await.map_err(ConnectError::Unreachable)?;
            prove(stream, identity).await
        };
        let ((read, write), next) = timeout(CONNECT_LIMIT, opened)
            .await
            .map_err(|_| ConnectError::TimedOut)??;
        let (outgoing, queue) = mpsc::channel(OUTGOING);
        let (closing, closed) = watch::channel(false);
        let waiting = Waiting(Arc::new(Mutex::new(Some(HashMap::new()))));
        let mut tasks = JoinSet::new();
        let guard = Arc::new(CloseGuard {
            waiting: waiting.clone(),
            closing,
        });
        tasks.spawn(write_all(write, queue, Arc::clone(&guard)));
        tasks.spawn(read_all(read, waiting.clone(), events, guard));
        let connection = Self {
            outgoing,
            waiting,
            closed,
            _tasks: tasks,
        };
        Ok((connection, next))
    }

    /// Sends a call and waits for its answer. Dropping the future stops the call.
    ///
    /// `asking` hears which confirmation the call waits for, if any.
    pub async fn call(
        &self,
        call: Call,
        asking: Option<AskingSender>,
    ) -> Result<Box<RawValue>, CommandError> {
        self.exchange(call.id, ClientMessage::Call(call), asking)
            .await
    }

    /// Asks the engine to stop a call that still waits for its answer. Returns whether it was told.
    pub fn stop(&self, id: u64) -> bool {
        self.outgoing
            .try_send(ClientMessage::Cancel(Cancel { id }))
            .is_ok()
    }

    /// Asks what a call would do.
    pub async fn forecast(&self, call: Call) -> Result<Box<RawValue>, CommandError> {
        self.exchange(call.id, ClientMessage::Forecast(call), None)
            .await
    }

    async fn exchange(
        &self,
        id: u64,
        message: ClientMessage,
        asking: Option<AskingSender>,
    ) -> Result<Box<RawValue>, CommandError> {
        let (answered, answer) = oneshot::channel();
        match self.waiting.lock().as_mut().map(|calls| calls.entry(id)) {
            None => return Err(unreachable()),
            Some(Entry::Occupied(_)) => {
                return Err(CommandError::before_send(
                    ErrorCode::Conflict,
                    "This call is already running.",
                ));
            }
            Some(Entry::Vacant(free)) => {
                free.insert(Waiter {
                    answer: answered,
                    asking,
                });
            }
        }
        let mut cancel = CancelOnDrop {
            connection: self,
            id: Some(id),
        };
        if self.outgoing.send(message).await.is_err() {
            return Err(unreachable());
        }
        let result = answer.await.unwrap_or_else(|_| Err(lost()));
        cancel.id = None;
        result
    }

    /// Completes when the connection is gone.
    pub async fn closed(&self) {
        let mut closed = self.closed.clone();
        let _ = closed.wait_for(|closed| *closed).await;
    }
}

struct CancelOnDrop<'a> {
    connection: &'a Connection,
    id: Option<u64>,
}

impl Drop for CancelOnDrop<'_> {
    fn drop(&mut self) {
        let Some(id) = self.id else { return };
        if let Some(calls) = self.connection.waiting.lock().as_mut() {
            calls.remove(&id);
        }
        // With a full queue the connection is stuck, and closing it stops the call as well.
        let _ = self
            .connection
            .outgoing
            .try_send(ClientMessage::Cancel(Cancel { id }));
    }
}

/// Fails every open call as soon as one direction ends.
struct CloseGuard {
    waiting: Waiting,
    closing: watch::Sender<bool>,
}

impl CloseGuard {
    fn close(&self) {
        // Dropping the senders wakes every caller, which then reports the loss.
        self.waiting.lock().take();
        self.closing.send_replace(true);
    }
}

impl Drop for CloseGuard {
    fn drop(&mut self) {
        self.close();
    }
}

async fn write_all(
    mut stream: WriteHalf,
    mut queue: mpsc::Receiver<ClientMessage>,
    guard: Arc<CloseGuard>,
) {
    while let Some(message) = queue.recv().await {
        let id = match &message {
            ClientMessage::Call(call) | ClientMessage::Forecast(call) => Some(call.id),
            ClientMessage::Cancel(_) => None,
        };
        match frame::send(&mut stream, &message, MAX_MESSAGE).await {
            Ok(()) => {}
            // Nothing was written, so the connection is still usable.
            Err(FrameError::TooLarge { limit, .. }) => {
                if let Some(id) = id {
                    let reason = format!("The input is larger than {limit} bytes.");
                    let error = CommandError::before_send(ErrorCode::TooLarge, reason);
                    guard.waiting.answer(id, Err(error));
                }
            }
            Err(_) => break,
        }
    }
    guard.close();
}

async fn read_all(
    mut stream: ReadHalf,
    waiting: Waiting,
    events: impl Fn(Event),
    guard: Arc<CloseGuard>,
) {
    while let Ok(message) = frame::receive(&mut stream, MAX_MESSAGE).await {
        match message {
            EngineMessage::Reply(reply) => waiting.answer(reply.id, Ok(reply.result)),
            EngineMessage::Failed(failed) => waiting.answer(failed.id, Err(failed.error)),
            EngineMessage::Asking(asking) => waiting.asking(asking.id, asking.approval),
            EngineMessage::Event(event) => events(event),
        }
    }
    guard.close();
}

/// The call was never sent.
pub(super) fn unreachable() -> CommandError {
    CommandError {
        retry: RetrySafety::Safe,
        ..CommandError::before_send(ErrorCode::Internal, "The engine is not connected.")
    }
    .with_next("Wait until the engine is connected again.")
}

/// The connection broke while the call ran.
fn lost() -> CommandError {
    CommandError {
        code: ErrorCode::Internal,
        reason: "The connection to the engine broke before the result arrived.".into(),
        sent: SentState::Unknown,
        retry: RetrySafety::Unsafe,
        next: Some("Look at the activity record before trying again.".into()),
    }
}

async fn prove(
    stream: Stream,
    identity: &Identity,
) -> Result<((ReadHalf, WriteHalf), Credential), ConnectError> {
    if let Identity::Program(engine) = identity {
        // SECURITY: without a shared credential, the engine's program file is the only thing that
        // tells it apart from a program that opened a channel of its own.
        let peer = stream.peer().map_err(ConnectError::Unreachable)?;
        if !peer.runs(engine) {
            return Err(ConnectError::Imposter);
        }
    }
    let (mut read, mut write) = stream.split();
    let nonce = Nonce::generate()?;
    let opening = Opening {
        protocol: PROTOCOL,
        client: ClientKind::App,
        means: identity.means(),
        nonce,
    };
    frame::send(&mut write, &opening, MAX_HANDSHAKE).await?;
    let challenge = match frame::receive(&mut read, MAX_HANDSHAKE).await? {
        Answer::Challenge(challenge) => challenge,
        other => return Err(refusal(&other)),
    };
    let tag = match identity {
        Identity::Program(_) => None,
        Identity::Credential(credential) => {
            // SECURITY: the engine proves itself first, so an imitation receives no proof.
            let is_engine = challenge
                .tag
                .is_some_and(|tag| tag.proves(credential, Side::Engine, &nonce, &challenge.nonce));
            if !is_engine {
                return Err(ConnectError::Imposter);
            }
            Some(Tag::new(credential, Side::Client, &nonce, &challenge.nonce))
        }
    };
    frame::send(&mut write, &Proof { tag }, MAX_HANDSHAKE).await?;
    match frame::receive(&mut read, MAX_HANDSHAKE).await? {
        Answer::Welcome(welcome) => Ok(((read, write), welcome.next)),
        other => Err(refusal(&other)),
    }
}

fn refusal(answer: &Answer) -> ConnectError {
    match answer {
        Answer::Refused(refused) if refused.reason == Refusal::Version => ConnectError::Version {
            engine: refused.protocol,
        },
        Answer::Refused(refused) => ConnectError::Refused(refused.reason),
        Answer::Challenge(_) | Answer::Welcome(_) | Answer::Ending {} => ConnectError::Imposter,
    }
}
