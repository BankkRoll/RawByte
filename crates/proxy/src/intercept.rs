//! What waits for a decision before it goes on.
//!
//! Requests, responses and `WebSocket` messages have separate switches. An item waits inside its
//! own exchange, so the number of items is bounded by the number of exchanges, and an item
//! disappears when its client leaves.

use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rawbyte_client::{Field, Message};
use rawbyte_core::Timestamp;
use rawbyte_gate::{Host, Target};
use thiserror::Error;
use tokio::sync::{oneshot, watch};

use crate::{Decider, Source};

/// Which way a message goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// From the browser to the server.
    ToServer,
    /// From the server to the browser.
    ToBrowser,
}

/// Which kinds of traffic wait.
#[expect(clippy::struct_excessive_bools, reason = "four independent switches")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Switches {
    /// Requests before they are sent.
    pub requests: bool,
    /// Responses before the browser gets them.
    pub responses: bool,
    /// `WebSocket` messages in both directions.
    pub messages: bool,
    /// Requests outside the scope as well. They show only their method and host.
    pub outside: bool,
}

/// What happens to items that wait when their switch is turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhenOff {
    /// They go on unchanged.
    Forward,
    /// They are dropped.
    Drop,
}

/// A complete response.
#[derive(Clone, PartialEq, Eq)]
pub enum Reply {
    /// For a client that speaks HTTP/1.1: head and body exactly as they go to the browser. The
    /// connection is closed afterwards if they do not say clearly where the body ends.
    Http1(Vec<u8>),
    /// For a client that speaks HTTP/2.
    Http2 {
        /// `:status` and headers.
        fields: Vec<Field>,
        /// Body.
        body: Vec<u8>,
        /// Fields after the body.
        trailers: Vec<Field>,
    },
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http1(bytes) => write!(f, "Http1({} bytes)", bytes.len()),
            Self::Http2 { fields, body, .. } => {
                write!(f, "Http2({} fields, {} bytes)", fields.len(), body.len())
            }
        }
    }
}

/// The content of a waiting item.
#[derive(Clone, PartialEq, Eq)]
pub enum Content {
    /// A request.
    Request(Message),
    /// A response.
    Response(Reply),
    /// A `WebSocket` message after decompression.
    Message {
        /// Which way it goes.
        direction: Direction,
        /// Whether it is text.
        is_text: bool,
        /// Its content.
        payload: Vec<u8>,
    },
    /// A request outside the scope. Nothing else about it may be shown.
    Outside {
        /// Its method.
        method: String,
    },
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Request(_) => "Request(..)",
            Self::Response(_) => "Response(..)",
            Self::Message { .. } => "Message(..)",
            Self::Outside { .. } => "Outside(..)",
        })
    }
}

/// An item that waits for a decision.
#[derive(Clone, Debug)]
pub struct Waiting {
    /// Number of the item. Later items have higher numbers.
    pub item: u64,
    /// Number of the exchange it belongs to. Zero if that is not recorded.
    pub exchange: u64,
    /// Where the request goes.
    pub target: Target,
    /// When it started to wait.
    pub since: Timestamp,
    /// When the client will probably give up.
    pub client_leaves: Timestamp,
    /// What waits.
    pub content: Arc<Content>,
}

/// What to do with a waiting item.
#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    /// Pass it on unchanged.
    Forward,
    /// Do not pass it on. A request gets an error page, and a message disappears.
    Drop,
    /// Send this request instead. Rawbyte does not correct lengths or anything else.
    EditRequest(Message),
    /// Pass on this response instead. For a waiting request it is the answer, and nothing is sent.
    Answer(Reply),
    /// Pass on this content instead, as one message of the same kind.
    EditMessage(Vec<u8>),
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Forward => "Forward",
            Self::Drop => "Drop",
            Self::EditRequest(_) => "EditRequest(..)",
            Self::Answer(_) => "Answer(..)",
            Self::EditMessage(_) => "EditMessage(..)",
        })
    }
}

/// Why a decision was refused. The item still waits, unless it is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum DecideError {
    /// It was decided already, or its client left.
    #[error("this item no longer waits")]
    Gone,
    /// This action does not fit the item or its HTTP version.
    #[error("this action does not fit the item")]
    WrongAction,
    /// It is outside the scope.
    #[error("a request outside the scope can only be forwarded or dropped")]
    Outside,
    /// It would become a test on a connection of the person's browsing.
    #[error("only a person can change a message that the browser sends on an open WebSocket")]
    NeedsPerson,
    /// The person's browser would follow what somebody else chose. See [`crate::Confirmed`].
    #[error("a person has to confirm exactly this change to the traffic of their browser")]
    NotConfirmed,
}

/// Decides what waits, in addition to the switches. It must be quick.
pub type Filter = Arc<dyn Fn(&Target, &Content) -> bool + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub(crate) action: Action,
    /// Who decided. `None` when a switch was turned off.
    pub(crate) by: Option<Decider>,
}

struct Item {
    waiting: Waiting,
    source: Source,
    reply: oneshot::Sender<Verdict>,
}

#[derive(Default)]
struct State {
    switches: Switches,
    filter: Option<Filter>,
    skipped: Vec<Host>,
    next: u64,
    items: BTreeMap<u64, Item>,
}

/// The queue of one listener.
pub struct Intercept {
    state: Mutex<State>,
    changed: watch::Sender<u64>,
    patience: Duration,
}

impl fmt::Debug for Intercept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state();
        f.debug_struct("Intercept")
            .field("switches", &state.switches)
            .field("waiting", &state.items.len())
            .finish_non_exhaustive()
    }
}

const fn is_on(switches: Switches, content: &Content) -> bool {
    match content {
        Content::Request(_) => switches.requests,
        Content::Response(_) => switches.responses,
        Content::Message { .. } => switches.messages,
        Content::Outside { .. } => switches.requests && switches.outside,
    }
}

impl Intercept {
    pub(crate) fn new(patience: Duration) -> Self {
        Self {
            state: Mutex::default(),
            changed: watch::Sender::new(0),
            patience,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn notify(&self) {
        self.changed
            .send_modify(|number| *number = number.wrapping_add(1));
    }

    /// What waits at the moment.
    pub fn switches(&self) -> Switches {
        self.state().switches
    }

    /// Turns kinds of traffic on or off. Items whose switch is now off are forwarded or dropped.
    /// Returns how many there were, so ask the person first if [`Intercept::waiting`] is not empty.
    pub fn set(&self, switches: Switches, when_off: WhenOff) -> usize {
        let released: Vec<Item> = {
            let mut state = self.state();
            state.switches = switches;
            state
                .items
                .extract_if(.., |_, item| !is_on(switches, &item.waiting.content))
                .map(|(_, item)| item)
                .collect()
        };
        let count = released.len();
        for item in released {
            let action = match when_off {
                WhenOff::Forward => Action::Forward,
                WhenOff::Drop => Action::Drop,
            };
            // An error means that the client left at the same moment.
            let _ = item.reply.send(Verdict { action, by: None });
        }
        self.notify();
        count
    }

    /// Lets only matching items wait. `None` removes the filter.
    pub fn set_filter(&self, filter: Option<Filter>) {
        self.state().filter = filter;
    }

    /// Traffic of these hosts never waits.
    pub fn skip_hosts(&self, hosts: Vec<Host>) {
        self.state().skipped = hosts;
    }

    /// Everything that waits, in the order in which it arrived.
    pub fn waiting(&self) -> Vec<Waiting> {
        let state = self.state();
        state
            .items
            .values()
            .map(|item| item.waiting.clone())
            .collect()
    }

    /// Changes whenever an item arrives or leaves.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// Decides about one item.
    pub fn decide(&self, item: u64, by: &Decider, action: Action) -> Result<(), DecideError> {
        let removed = {
            let mut state = self.state();
            let waiting = state.items.get(&item).ok_or(DecideError::Gone)?;
            check(waiting, by, &action)?;
            // SECURITY: whoever writes an answer decides what the browser asks for next, also
            // outside the scope and without limits. A changed request does the same if a site in
            // scope redirects to any address.
            let steers = waiting.source == Source::Person
                && !matches!(action, Action::Forward | Action::Drop);
            let is_confirmed = by
                .confirmed
                .as_deref()
                .is_some_and(|confirmed| confirmed.item == item && confirmed.action == action);
            if steers && !by.actor.is_person() && !is_confirmed {
                return Err(DecideError::NotConfirmed);
            }
            state.items.remove(&item).ok_or(DecideError::Gone)?
        };
        let verdict = Verdict {
            action,
            by: Some(Decider {
                confirmed: None,
                ..by.clone()
            }),
        };
        self.notify();
        removed.reply.send(verdict).map_err(|_| DecideError::Gone)
    }

    /// Whether something of this kind could wait, so that it has to be collected first.
    pub(crate) fn may_hold(&self, target: &Target, is_wanted: fn(Switches) -> bool) -> bool {
        let state = self.state();
        is_wanted(state.switches) && !state.skipped.contains(&target.host)
    }

    /// Waits for a decision if the item should wait. `warn` is called when the client will
    /// probably give up soon.
    pub(crate) async fn hold(
        &self,
        exchange: u64,
        source: Source,
        target: &Target,
        content: Content,
        warn: impl FnOnce(u64) + Send,
    ) -> Verdict {
        let forward = Verdict {
            action: Action::Forward,
            by: None,
        };
        let filter = self.state().filter.clone();
        if filter.is_some_and(|filter| !filter(target, &content)) {
            return forward;
        }
        let (reply, answer) = oneshot::channel();
        let number = {
            let mut state = self.state();
            if !is_on(state.switches, &content) || state.skipped.contains(&target.host) {
                return forward;
            }
            state.next = state.next.saturating_add(1);
            let (item, since) = (state.next, Timestamp::now());
            let waiting = Waiting {
                item,
                exchange,
                target: target.clone(),
                since,
                client_leaves: since.saturating_add(self.patience),
                content: Arc::new(content),
            };
            let entry = Item {
                waiting,
                source,
                reply,
            };
            state.items.insert(item, entry);
            item
        };
        let _leaving = Leaving {
            queue: self,
            number,
        };
        self.notify();
        tokio::pin!(answer);
        let most = self.patience.mul_f32(0.75);
        let verdict = if let Ok(verdict) = tokio::time::timeout(most, &mut answer).await {
            verdict
        } else {
            warn(number);
            answer.await
        };
        verdict.unwrap_or(forward)
    }
}

/// Removes an item whose client left.
struct Leaving<'a> {
    queue: &'a Intercept,
    number: u64,
}

impl Drop for Leaving<'_> {
    fn drop(&mut self) {
        let removed = self.queue.state().items.remove(&self.number);
        if removed.is_some() {
            self.queue.notify();
        }
    }
}

fn check(item: &Item, by: &Decider, action: &Action) -> Result<(), DecideError> {
    let fits = match (&*item.waiting.content, action) {
        (_, Action::Forward | Action::Drop) => true,
        (Content::Outside { .. }, _) => return Err(DecideError::Outside),
        (Content::Request(old), Action::EditRequest(new)) => {
            std::mem::discriminant(old) == std::mem::discriminant(new)
        }
        (Content::Request(old), Action::Answer(new)) => {
            matches!(old, Message::Http1(_)) == matches!(new, Reply::Http1(_))
        }
        (Content::Response(old), Action::Answer(new)) => {
            std::mem::discriminant(old) == std::mem::discriminant(new)
        }
        (Content::Message { direction, .. }, Action::EditMessage(_)) => {
            // SECURITY: the connection was opened as browsing, and it never changes its class.
            let is_test = item.source == Source::Person && !by.actor.is_person();
            if is_test && *direction == Direction::ToServer {
                return Err(DecideError::NeedsPerson);
            }
            true
        }
        _ => false,
    };
    fits.then_some(()).ok_or(DecideError::WrongAction)
}

#[cfg(test)]
mod tests;
