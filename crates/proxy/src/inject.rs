//! New messages on an open `WebSocket`, written by a person or a tool.
//!
//! SECURITY: the connection may be the person's own browsing, which has no limits. So a message of
//! anybody else is checked and counted as a test, although the connection is not one, and a person
//! has to confirm exactly this message.

use std::{
    collections::BTreeMap,
    fmt,
    net::IpAddr,
    sync::{Mutex, MutexGuard, PoisonError},
};

use rawbyte_client::{Guard, Message};
use rawbyte_core::{Actor, Timestamp};
use rawbyte_gate::{GateError, LimitError, MessagePermit, Requests, Target, TestKind};
use thiserror::Error;
use tokio::{
    sync::{mpsc, oneshot},
    time::sleep,
};

use crate::{
    Direction, Failure, Source,
    route::{Lane, tool_lane},
    shared::Shared,
};

/// Messages that wait until one direction can take them. More callers wait for a place.
const WAITING: usize = 4;

/// A `WebSocket` in scope that is open now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenSocket {
    /// Number of its exchange, as in [`crate::Opening`].
    pub exchange: u64,
    /// Where it leads.
    pub target: Target,
    /// When the server agreed to it.
    pub since: Timestamp,
}

/// A new message.
#[derive(Clone, PartialEq, Eq)]
pub struct Injection {
    /// Number of the exchange of an [`OpenSocket`].
    pub exchange: u64,
    /// Who gets it.
    pub direction: Direction,
    /// Whether it is text. Nobody checks that the payload is, because a test may want that.
    pub is_text: bool,
    /// Its content, which is sent in one frame without compression.
    pub payload: Vec<u8>,
}

impl fmt::Debug for Injection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Injection")
            .field("exchange", &self.exchange)
            .field("direction", &self.direction)
            .field("bytes", &self.payload.len())
            .finish_non_exhaustive()
    }
}

/// A person has seen and confirmed this message.
///
/// SECURITY: the engine creates it only from the person's answer to a question that showed all of
/// the message. It cannot be cloned and is used up, so one answer sends one message.
#[derive(Debug, PartialEq, Eq)]
pub struct ConfirmedInjection(Injection);

impl ConfirmedInjection {
    /// Notes that a person has confirmed this message.
    pub const fn new(injection: Injection) -> Self {
        Self(injection)
    }
}

/// Who adds a message.
///
/// SECURITY: the engine fills this in from the connection on which the command arrived.
#[derive(Debug, PartialEq, Eq)]
pub struct Injector {
    /// Who it is.
    pub actor: Actor,
    /// What kind of test it is if this is not a person.
    pub kind: TestKind,
    /// What a person confirmed, if anybody was asked.
    pub confirmed: Option<ConfirmedInjection>,
}

/// Why a message was not sent.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum InjectError {
    /// The connection has ended, or this direction of it was closed.
    #[error("this WebSocket is no longer open")]
    Gone,
    /// It is larger than the limit for messages.
    #[error("the message is larger than the limit of this proxy")]
    TooLarge,
    /// The traffic belongs to a person's browser, and the person has not confirmed this message.
    #[error("a person has to confirm exactly this message to the traffic of their browser")]
    NotConfirmed,
    /// The scope or a limit does not allow it.
    #[error("{0}")]
    Refused(Failure),
}

/// A message on its way to the task that owns the direction.
pub(crate) struct Order {
    pub(crate) injection: Injection,
    pub(crate) actor: Actor,
    /// Asked again when the message is sent, because it may have waited.
    pub(crate) guard: Option<Guard>,
    /// Ends when the message was sent.
    pub(crate) _permit: Option<MessagePermit>,
    pub(crate) done: oneshot::Sender<Result<(), InjectError>>,
}

/// What a test on an open connection is checked with.
#[derive(Clone)]
pub(crate) struct Handshake {
    pub(crate) message: Message,
    pub(crate) address: Option<IpAddr>,
    pub(crate) requests: Requests,
}

struct Entry {
    socket: OpenSocket,
    handshake: Handshake,
    to_server: mpsc::Sender<Order>,
    to_browser: mpsc::Sender<Order>,
}

/// The open `WebSocket` connections of one listener.
#[derive(Default)]
pub(crate) struct Sockets(Mutex<BTreeMap<u64, Entry>>);

/// Where the two directions of one connection get new messages from. Dropping it ends the entry.
pub(crate) struct Orders<'a> {
    sockets: &'a Sockets,
    exchange: u64,
    pub(crate) to_server: Option<mpsc::Receiver<Order>>,
    pub(crate) to_browser: Option<mpsc::Receiver<Order>>,
}

impl Drop for Orders<'_> {
    fn drop(&mut self) {
        self.sockets.entries().remove(&self.exchange);
    }
}

impl Sockets {
    fn entries(&self) -> MutexGuard<'_, BTreeMap<u64, Entry>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn add(&self, exchange: u64, target: &Target, handshake: Handshake) -> Orders<'_> {
        let (to_server, server_orders) = mpsc::channel(WAITING);
        let (to_browser, browser_orders) = mpsc::channel(WAITING);
        let entry = Entry {
            socket: OpenSocket {
                exchange,
                target: target.clone(),
                since: Timestamp::now(),
            },
            handshake,
            to_server,
            to_browser,
        };
        self.entries().insert(exchange, entry);
        Orders {
            sockets: self,
            exchange,
            to_server: Some(server_orders),
            to_browser: Some(browser_orders),
        }
    }

    pub(crate) fn open(&self) -> Vec<OpenSocket> {
        self.entries()
            .values()
            .map(|entry| entry.socket.clone())
            .collect()
    }
}

/// Sends a message as soon as the current one of its direction is complete.
pub(crate) async fn inject(
    shared: &Shared,
    injection: Injection,
    by: Injector,
) -> Result<(), InjectError> {
    if injection.payload.len() > shared.settings.limits.message_bytes {
        return Err(InjectError::TooLarge);
    }
    let Injector {
        actor,
        kind,
        confirmed,
    } = by;
    // SECURITY: a message to the browser decides what the page does next, and a message to the
    // server acts with the session of the person.
    let is_confirmed = confirmed.is_some_and(|confirmed| confirmed.0 == injection);
    if shared.settings.source == Source::Person && !actor.is_person() && !is_confirmed {
        return Err(InjectError::NotConfirmed);
    }
    let (socket, handshake, orders) = {
        let entries = shared.sockets.entries();
        let entry = entries.get(&injection.exchange).ok_or(InjectError::Gone)?;
        let orders = match injection.direction {
            Direction::ToServer => &entry.to_server,
            Direction::ToBrowser => &entry.to_browser,
        };
        (
            entry.socket.clone(),
            entry.handshake.clone(),
            orders.clone(),
        )
    };
    // A place first, so that nothing is counted for a message that cannot be sent soon.
    let place = orders.reserve().await.map_err(|_| InjectError::Gone)?;
    let lane = tool_lane(shared.settings.source, &actor, kind);
    let (guard, permit) = match lane {
        Lane::Testing(kind) if injection.direction == Direction::ToServer => {
            let (guard, permit) = count(shared, &socket.target, &handshake, kind)
                .await
                .map_err(InjectError::Refused)?;
            (Some(guard), Some(permit))
        }
        _ => (None, None),
    };
    let (done, result) = oneshot::channel();
    place.send(Order {
        injection,
        actor,
        guard,
        _permit: permit,
        done,
    });
    result.await.unwrap_or(Err(InjectError::Gone))
}

/// Checks and counts a message as a test of this kind, and waits for its turn.
async fn count(
    shared: &Shared,
    target: &Target,
    handshake: &Handshake,
    kind: TestKind,
) -> Result<(Guard, MessagePermit), Failure> {
    let guard = Guard::new(shared.gate.clone(), kind, target, &handshake.message)
        .map_err(|error| Failure::from(&error))?
        .at(handshake.address);
    loop {
        guard.check().await.map_err(|error| Failure::from(&error))?;
        match handshake.requests.count_message(kind) {
            Ok(permit) => return Ok((guard, permit)),
            Err(GateError::Limit(LimitError::Rate(wait))) => sleep(wait).await,
            Err(error) => return Err(Failure::from(&error)),
        }
    }
}
