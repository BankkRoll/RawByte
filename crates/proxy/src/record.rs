//! What the proxy hands over for storage, and the guarantee that nothing disappears silently.
//!
//! The engine implements [`Recorder`] with the project store. Every call runs on a thread that may
//! block. The next part is read from the network only after the current one was written, so a slow
//! disk slows the server down instead of filling the memory.

use std::{fmt, io, net::IpAddr, sync::Arc, time::Duration};

use bytes::Bytes;
use rawbyte_client::{ConnectionDetails, Decision, Field, Oddity, Sent, Timings};
use rawbyte_core::{Actor, Timestamp};
use rawbyte_gate::{Host, Target};
use tokio::sync::Mutex;
use tokio_util::task::TaskTracker;

use crate::{Direction, Failure, Source};

/// HTTP version between the browser, the proxy and the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Protocol {
    /// HTTP/1.0 or HTTP/1.1.
    Http1,
    /// HTTP/2.
    Http2,
    /// A `WebSocket`, which starts with an HTTP/1.1 request.
    WebSocket,
}

/// A request in scope that is about to be sent.
#[derive(Clone)]
pub struct Opening {
    /// Number of this exchange since the listener started. Events and held items use it.
    pub number: u64,
    /// Number of the browser's connection since the listener started.
    pub connection: u64,
    /// Who sent it.
    pub source: Source,
    /// Where its connection goes.
    pub target: Target,
    /// How it was sent.
    pub protocol: Protocol,
    /// Method.
    pub method: String,
    /// Path and query exactly as received. It can contain a secret.
    pub path: String,
    /// When it arrived.
    pub started: Timestamp,
}

impl fmt::Debug for Opening {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opening")
            .field("number", &self.number)
            .field("target", &self.target)
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

/// Which version of a message a piece belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The request as the browser meant it: for HTTP/1.1 every byte, except that the target has
    /// its short form and that the two header lines for the proxy itself are missing. A listener
    /// that stands for one site also replaces `Host`. Parts of a body that is sent while it
    /// arrives can come after the first parts of the response.
    Received,
    /// The request as it was sent. Only written if it differs. When it comes twice, the second one
    /// counts, because it contains the headers that the program requires. For a body that was sent
    /// while it arrived, it is only the head.
    Sent,
    /// The response as the server sent it.
    Response,
    /// The response that the browser got. Only written if it differs.
    Delivered,
}

/// A piece of a message, in order. A new head of the same part starts another message, such as an
/// interim response before the final one.
#[derive(Clone, PartialEq, Eq)]
pub enum Piece {
    /// An HTTP/1.1 head with its empty line.
    Head(Bytes),
    /// An HTTP/2 head, with pseudo-headers.
    Fields(Vec<Field>),
    /// More of the body. For HTTP/1.1 as on the wire, with chunk framing and trailers.
    Body(Bytes),
    /// HTTP/2 trailers.
    Trailers(Vec<Field>),
}

impl fmt::Debug for Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Head(bytes) => write!(f, "Head({} bytes)", bytes.len()),
            Self::Fields(fields) => write!(f, "Fields({})", fields.len()),
            Self::Body(bytes) => write!(f, "Body({} bytes)", bytes.len()),
            Self::Trailers(fields) => write!(f, "Trailers({})", fields.len()),
        }
    }
}

/// One `WebSocket` message or control frame.
#[derive(Clone, PartialEq, Eq)]
pub struct SocketMessage {
    /// Who sent it.
    pub direction: Direction,
    /// When it was complete.
    pub time: Timestamp,
    /// Kind of the first frame: 1 text, 2 binary, 8 close, 9 ping, 10 pong.
    pub opcode: u8,
    /// Whether the sender compressed it.
    pub is_compressed: bool,
    /// Length of each frame, at most the first 1,000.
    pub frames: Vec<u64>,
    /// Bytes on the wire without frame headers and masks. More than `payload` if it was cut.
    pub wire_bytes: u64,
    /// The payload as on the wire, without masks, cut at the limit.
    pub payload: Vec<u8>,
    /// The payload after decompression, cut at the limit. `None` if it was not compressed or if it
    /// is damaged.
    pub content: Option<Vec<u8>>,
    /// Whether payload and content are complete.
    pub is_complete: bool,
    /// What happened to it on its way.
    pub fate: Fate,
    /// Reserved bits, a missing mask or an unknown kind: legal programs do not send this.
    pub is_odd: bool,
    /// Who added this message through Rawbyte. `None` if the browser or the server sent it.
    pub added_by: Option<Actor>,
}

impl fmt::Debug for SocketMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SocketMessage")
            .field("direction", &self.direction)
            .field("opcode", &self.opcode)
            .field("wire_bytes", &self.wire_bytes)
            .field("fate", &self.fate)
            .finish_non_exhaustive()
    }
}

/// What happened to a `WebSocket` message.
#[derive(Clone, PartialEq, Eq)]
pub enum Fate {
    /// It was passed on unchanged.
    Forwarded,
    /// It was passed on with this content instead.
    Edited(Vec<u8>),
    /// It was not passed on.
    Dropped,
}

impl fmt::Debug for Fate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Forwarded => "Forwarded",
            Self::Edited(_) => "Edited(..)",
            Self::Dropped => "Dropped",
        })
    }
}

/// How an exchange ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Outcome {
    /// The browser got the whole answer.
    Complete,
    /// The browser, the server or Rawbyte ended it early. The record holds what passed until then.
    #[default]
    Interrupted,
    /// Someone dropped it in the intercept queue.
    Dropped,
    /// It got no answer from the server. The failure says why.
    Failed,
}

/// Everything known at the end of an exchange.
#[derive(Clone, Debug, Default)]
pub struct Ending {
    /// How it ended.
    pub outcome: Outcome,
    /// Status of the server's final response.
    pub status: Option<u16>,
    /// Why it failed.
    pub failure: Option<Failure>,
    /// The connection to the server, with its certificate and every problem of it.
    pub connection: Option<ConnectionDetails>,
    /// What the gate allowed, and which required headers were added.
    pub decision: Option<Decision>,
    /// How much of the request left.
    pub sent: Option<Sent>,
    /// How long each step took.
    pub timings: Option<Timings>,
    /// What breaks the specification in the response.
    pub oddities: Vec<Oddity>,
    /// Bytes of each part that passed but were not stored.
    pub not_stored: Vec<(Part, u64)>,
}

/// Why browsing was not captured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutsideReason {
    /// This rule excludes it.
    Excluded(String),
    /// No rule includes it.
    NotIncluded,
    /// The scope does not allow testing now, or not this kind of test.
    Closed,
    /// The person asked to leave this host encrypted.
    PassThrough,
    /// The client asked for another name than its connection.
    OtherName,
    /// The client speaks neither TLS nor HTTP.
    UnknownProtocol,
}

/// What passed outside the scope.
///
/// SECURITY: there is no path, header or body, and there must never be one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// Number of the browser's connection.
    pub connection: u64,
    /// Host, as the browser named it.
    pub host: Host,
    /// Port.
    pub port: u16,
    /// Address that the connection went to.
    pub address: Option<IpAddr>,
    /// Method, or `None` for an encrypted tunnel.
    pub method: Option<String>,
    /// Status, or `None` for a tunnel or if there was no answer.
    pub status: Option<u16>,
    /// Bytes to the server.
    pub sent: u64,
    /// Bytes from the server.
    pub received: u64,
    /// When it started.
    pub started: Timestamp,
    /// How long it took.
    pub duration: Duration,
    /// Why it was not captured.
    pub reason: OutsideReason,
}

/// Something that a person should see now.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// A connection or request failed.
    Failed {
        /// Number of the browser's connection.
        connection: u64,
        /// Host, if it is known.
        host: Option<Host>,
        /// What happened.
        failure: Failure,
    },
    /// The recorder failed. The traffic went on, and this exchange is not complete in the record.
    /// Zero stands for browsing outside the scope.
    NotRecorded {
        /// Number of the exchange.
        number: u64,
        /// Kind of failure.
        error: io::ErrorKind,
    },
    /// Something should have been held, but it was too large or has no end, so it passed.
    NotHeld {
        /// Number of the exchange.
        number: u64,
    },
    /// The client will probably give up soon on an item that waits for a decision.
    RunningOut {
        /// The item.
        item: u64,
    },
}

/// Receives everything that passes. The engine implements it with the project store.
pub trait Recorder: Send + Sync + 'static {
    /// Starts a record before anything is sent. If this fails, the request is refused.
    fn open(&self, opening: &Opening) -> io::Result<Box<dyn Recording>>;

    /// Records browsing outside the scope.
    fn facts(&self, facts: &Facts) -> io::Result<()>;

    /// Reports an event. It must return at once.
    fn event(&self, event: Event);
}

/// The record of one exchange. [`Recording::finish`] is called exactly once, also when the
/// exchange is cancelled or a write has failed.
pub trait Recording: Send + 'static {
    /// Adds a piece.
    fn write(&mut self, part: Part, piece: Piece) -> io::Result<()>;

    /// Everything of [`Part::Received`] was written, and the request is about to wait for a
    /// decision or to be sent. If this fails, the request is refused.
    ///
    /// Only for a body that is larger than [`crate::Limits::request_bytes`], more pieces of it
    /// follow while it is sent.
    fn received(&mut self) -> io::Result<()> {
        Ok(())
    }

    /// Adds a `WebSocket` message.
    fn message(&mut self, message: SocketMessage) -> io::Result<()>;

    /// Ends the record.
    fn finish(self: Box<Self>, ending: Ending) -> io::Result<()>;
}

type Slot = Arc<Mutex<Option<Box<dyn Recording>>>>;

/// Writes one record, and finishes it even if the exchange is dropped halfway.
pub(crate) struct Record {
    slot: Slot,
    recorder: Arc<dyn Recorder>,
    tasks: TaskTracker,
    number: u64,
    limit: u64,
    stored: Vec<(Part, u64)>,
    is_broken: bool,
    pub(crate) ending: Ending,
}

impl Record {
    pub(crate) async fn open(
        recorder: &Arc<dyn Recorder>,
        tasks: &TaskTracker,
        opening: Opening,
        limit: u64,
    ) -> io::Result<Self> {
        let number = opening.number;
        let opener = Arc::clone(recorder);
        let recording = tasks
            .spawn_blocking(move || opener.open(&opening))
            .await
            .map_err(io::Error::other)??;
        Ok(Self {
            slot: Arc::new(Mutex::new(Some(recording))),
            recorder: Arc::clone(recorder),
            tasks: tasks.clone(),
            number,
            limit,
            stored: Vec::new(),
            is_broken: false,
            ending: Ending::default(),
        })
    }

    pub(crate) const fn number(&self) -> u64 {
        self.number
    }

    /// Makes the request part of the record before anything is sent.
    pub(crate) async fn received(&mut self) -> io::Result<()> {
        let mut slot = Arc::clone(&self.slot).lock_owned().await;
        self.tasks
            .spawn_blocking(move || slot.as_deref_mut().map_or(Ok(()), Recording::received))
            .await
            .map_err(io::Error::other)?
    }

    async fn run(
        &mut self,
        write: impl FnOnce(&mut dyn Recording) -> io::Result<()> + Send + 'static,
    ) {
        if self.is_broken {
            return;
        }
        // The lock moves into the closure, so a record that is dropped meanwhile finishes later.
        let mut slot = Arc::clone(&self.slot).lock_owned().await;
        let result = self
            .tasks
            .spawn_blocking(move || slot.as_deref_mut().map_or(Ok(()), write))
            .await;
        if let Err(error) = result.map_err(io::Error::other).flatten() {
            self.is_broken = true;
            self.recorder.event(Event::NotRecorded {
                number: self.number,
                error: error.kind(),
            });
        }
    }

    pub(crate) async fn write(&mut self, part: Part, mut piece: Piece) {
        if let Piece::Body(bytes) = &mut piece {
            let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            let stored = entry(&mut self.stored, part);
            let left = self.limit.saturating_sub(*stored);
            let kept = length.min(left);
            *stored = stored.saturating_add(kept);
            if kept < length {
                bytes.truncate(usize::try_from(kept).unwrap_or(usize::MAX));
                let missing = entry(&mut self.ending.not_stored, part);
                *missing = missing.saturating_add(length.saturating_sub(kept));
            }
            if bytes.is_empty() {
                return;
            }
        }
        self.run(move |recording| recording.write(part, piece))
            .await;
    }

    pub(crate) async fn message(&mut self, message: SocketMessage) {
        self.run(move |recording| recording.message(message)).await;
    }
}

fn entry(list: &mut Vec<(Part, u64)>, part: Part) -> &mut u64 {
    let at = list
        .iter()
        .position(|(other, _)| *other == part)
        .unwrap_or_else(|| {
            list.push((part, 0));
            list.len().saturating_sub(1)
        });
    // The position was found or added above, so the first entry is never taken by mistake.
    #[expect(clippy::indexing_slicing, reason = "the position is always inside")]
    &mut list[at].1
}

impl Drop for Record {
    fn drop(&mut self) {
        let slot = Arc::clone(&self.slot);
        let recorder = Arc::clone(&self.recorder);
        let ending = std::mem::take(&mut self.ending);
        let (number, was_broken) = (self.number, self.is_broken);
        let finish = move || {
            let Some(recording) = slot.blocking_lock().take() else {
                return;
            };
            if let Err(error) = recording.finish(ending)
                && !was_broken
            {
                let error = error.kind();
                recorder.event(Event::NotRecorded { number, error });
            }
        };
        self.tasks.spawn_blocking(finish);
    }
}
