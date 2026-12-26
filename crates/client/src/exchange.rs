//! Moves the bytes of one exchange, and keeps an honest account of what left.

use std::{
    fmt,
    future::poll_fn,
    io::{self, ErrorKind},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use rawbyte_gate::GateStream;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    time::{Instant, sleep_until},
};
use tokio_util::sync::CancellationToken;

use crate::{ClientError, Exchange, Response, Step, announce::Cleared};

/// Receives a response while it arrives, so that a large one never has to fit in memory.
///
/// Every call runs between two reads from the network. A slow sink slows the server down. An error
/// ends the exchange.
///
/// One read from the network can hold a head and a part of its body. All of it goes to
/// [`Sink::raw`] first. Then come [`Sink::head`] and [`Sink::body`] in the order of the message.
pub trait Sink: Send {
    /// The message is allowed and the connection is open, but nothing has left yet. `exchange`
    /// holds the exact bytes, with the headers that the program requires.
    ///
    /// Whoever keeps a record writes it here. An error means that nothing is sent.
    fn sending(&mut self, _exchange: &Exchange) -> io::Result<()> {
        Ok(())
    }

    /// Every byte received inside this exchange, exactly as it came out of TLS: heads, chunk
    /// framing, trailers, HTTP/2 frames, and whatever follows.
    fn raw(&mut self, bytes: &[u8]) -> io::Result<()>;

    /// The complete head of a response, before any part of its body. Called once for each head,
    /// also for interim responses, which [`Response::is_interim`] tells apart. A head that is cut
    /// or exceeds a limit is not passed on.
    ///
    /// The body, its length and the trailers are not known yet. [`Response::end`] is
    /// [`crate::End::Complete`] if no body follows. An answer without a head, as in HTTP/0.9, is
    /// passed on with an empty one and [`crate::Oddity::NoStatusLine`].
    fn head(&mut self, _response: &Response) -> io::Result<()> {
        Ok(())
    }

    /// The next part of a body without chunk or frame headers. `response` is its position in
    /// [`crate::Exchange::responses`].
    fn body(&mut self, response: usize, bytes: &[u8]) -> io::Result<()>;
}

/// Keeps a response in memory, up to a limit for all of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Memory {
    limit: usize,
    /// Every byte received.
    pub raw: Vec<u8>,
    /// The body of each response.
    pub bodies: Vec<Vec<u8>>,
}

impl Memory {
    /// Fails when the raw bytes or the bodies exceed this many bytes.
    pub const fn new(limit: usize) -> Self {
        Self {
            limit,
            raw: Vec::new(),
            bodies: Vec::new(),
        }
    }

    /// The first body.
    pub fn body(&self) -> &[u8] {
        self.bodies.first().map_or(&[], Vec::as_slice)
    }
}

impl fmt::Debug for Memory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Memory({} bytes)", self.raw.len())
    }
}

impl Sink for Memory {
    fn raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.raw.len().saturating_add(bytes.len()) > self.limit {
            return Err(ErrorKind::OutOfMemory.into());
        }
        self.raw.extend_from_slice(bytes);
        Ok(())
    }

    fn body(&mut self, response: usize, bytes: &[u8]) -> io::Result<()> {
        // The raw bytes are at least as long as the bodies, and they were counted.
        while self.bodies.len() <= response {
            self.bodies.push(Vec::new());
        }
        if let Some(body) = self.bodies.get_mut(response) {
            body.extend_from_slice(bytes);
        }
        Ok(())
    }
}

/// How much of a request left.
///
/// "Left" means that the operating system took the bytes. Whether they arrived is only certain
/// once the server answers. For HTTP/2 this counts header blocks and body, without frame headers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// Bytes that certainly left.
    pub at_least: u64,
    /// Bytes that may have left. It is higher than `at_least` when a TLS record was cut.
    pub at_most: u64,
    /// Bytes of the whole request.
    pub total: u64,
}

impl Sent {
    /// Whether nothing left, so the server cannot have seen the request.
    pub const fn is_nothing(&self) -> bool {
        self.at_most == 0
    }

    /// Whether all of it left.
    pub const fn is_all(&self) -> bool {
        self.at_least >= self.total && self.total > 0
    }
}

/// Time limits. Each one ends the exchange with [`ClientError::TimedOut`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeouts {
    /// Name lookup and connecting, over all addresses.
    pub connect: Duration,
    /// TLS handshake.
    pub handshake: Duration,
    /// Waiting for the rate limit. Zero fails at once instead of waiting.
    pub turn: Duration,
    /// Time without progress while sending.
    pub send: Duration,
    /// From the last byte sent to the first byte received.
    pub first_byte: Duration,
    /// Time between two parts of a response.
    pub idle: Duration,
    /// Everything together.
    pub total: Duration,
    /// How long to listen for answers to hidden requests that the server may not have seen. When
    /// it passes, the exchange ends without an error.
    pub quiet: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(30),
            handshake: Duration::from_secs(15),
            turn: Duration::from_secs(10),
            send: Duration::from_secs(30),
            first_byte: Duration::from_secs(60),
            idle: Duration::from_secs(30),
            total: Duration::from_secs(300),
            quiet: Duration::from_secs(1),
        }
    }
}

impl Timeouts {
    /// The limit of a step or of the whole exchange, whichever comes first.
    fn earliest(
        &self,
        start: Instant,
        last_progress: Instant,
        step: Step,
        wait: Duration,
    ) -> (Step, Instant) {
        let (end, next) = (later(start, self.total), later(last_progress, wait));
        if end < next {
            (Step::Total, end)
        } else {
            (step, next)
        }
    }

    /// What to wait for while nothing is left to send, and for how long.
    fn while_reading(&self, progress: Progress, waits_for_answer: bool) -> (Step, Duration) {
        if progress == Progress::MaybeMore {
            (Step::Idle, self.quiet)
        } else if waits_for_answer {
            (Step::FirstByte, self.first_byte)
        } else {
            (Step::Idle, self.idle)
        }
    }
}

/// How long each part took, counted from the start of the exchange.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timings {
    /// The connection was open. `None` if an open one was reused.
    pub connected: Option<Duration>,
    /// The TLS handshake was complete.
    pub secured: Option<Duration>,
    /// The first byte of the request was handed over.
    pub first_sent: Option<Duration>,
    /// The last byte of the request was handed over.
    pub last_sent: Option<Duration>,
    /// The first byte of the response arrived. For HTTP/2 this is its first complete head, because
    /// what comes before may belong to the connection.
    pub first_received: Option<Duration>,
    /// The exchange ended.
    pub finished: Option<Duration>,
}

/// Bytes to write next.
#[derive(Default)]
pub(crate) struct Output {
    pub(crate) bytes: Vec<u8>,
    /// How many of them count for [`Sent`].
    pub(crate) units: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    /// More has to come.
    Open,
    /// Everything certain has come, but a server may answer a hidden request as well.
    MaybeMore,
    /// Complete.
    Done,
}

/// A piece of a response, passed on while it is read.
#[derive(Clone, Copy)]
pub(crate) enum Part<'a> {
    Head(&'a Response),
    Body(&'a [u8]),
}

/// Receives the pieces of responses.
pub(crate) type OnPart<'a> = &'a mut (dyn FnMut(Part<'_>) -> io::Result<()> + Send);

/// Passes a piece of the response at this position on.
pub(crate) fn pass_on(sink: &mut dyn Sink, index: usize, part: Part<'_>) -> io::Result<()> {
    match part {
        Part::Head(response) => sink.head(response),
        Part::Body(bytes) => sink.body(index, bytes),
    }
}

/// One HTTP version, without any input or output of its own.
pub(crate) trait Protocol: Send {
    fn next_output(&mut self) -> Option<Output>;
    /// Waits until there is more output, if some of it is still to come from elsewhere.
    fn poll_output(&mut self, _: &mut Context<'_>) -> Poll<Result<(), ClientError>> {
        Poll::Pending
    }
    fn receive(&mut self, bytes: &[u8], sink: &mut dyn Sink) -> Result<(), ClientError>;
    /// The server closed the connection. `is_clean` is false if TLS did not mark the end.
    fn close(&mut self, sink: &mut dyn Sink, is_clean: bool) -> Result<(), ClientError>;
    fn progress(&self) -> Progress;
    /// Whether a part of a response has arrived.
    fn has_started(&self) -> bool;
}

/// Counts the bytes that the operating system takes, below TLS.
pub(crate) struct Counted {
    stream: GateStream,
    taken: Arc<AtomicU64>,
}

impl Counted {
    pub(crate) fn new(stream: GateStream) -> (Self, Arc<AtomicU64>) {
        let taken = Arc::new(AtomicU64::new(0));
        let counted = Self {
            stream,
            taken: Arc::clone(&taken),
        };
        (counted, taken)
    }
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buffer)
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.stream).poll_write(cx, data);
        if let Poll::Ready(Ok(count)) = &result {
            let count = u64::try_from(*count).unwrap_or(u64::MAX);
            self.taken.fetch_add(count, Ordering::SeqCst);
        }
        result
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// A connection in either form, plain or with TLS.
pub(crate) trait Wire: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Wire for T {}

/// Everything one exchange needs besides its protocol.
pub(crate) struct Transfer<'a> {
    pub(crate) wire: &'a mut dyn Wire,
    pub(crate) taken: &'a AtomicU64,
    pub(crate) is_encrypted: bool,
    pub(crate) cleared: &'a Cleared,
    pub(crate) cancel: &'a CancellationToken,
    pub(crate) timeouts: &'a Timeouts,
    pub(crate) start: Instant,
    pub(crate) sent: &'a mut Sent,
    pub(crate) timings: &'a mut Timings,
}

/// The part that is being written.
struct Writing {
    output: Output,
    at: usize,
    taken_before: u64,
}

/// Follows how much of the request left.
struct Account<'a> {
    taken: &'a AtomicU64,
    is_encrypted: bool,
    /// Units of the parts that were handed over completely.
    complete: u64,
    sent: &'a mut Sent,
}

impl Account<'_> {
    fn begin(&self, output: Output) -> Writing {
        Writing {
            output,
            at: 0,
            taken_before: self.taken.load(Ordering::SeqCst),
        }
    }

    /// Whether nothing follows the part that is being written.
    fn ends_with(&self, writing: Option<&Writing>) -> bool {
        writing.is_some_and(|writing| {
            self.complete.saturating_add(writing.output.units) >= self.sent.total
        })
    }

    fn finish(&mut self, writing: &Writing) {
        self.complete = self.complete.saturating_add(writing.output.units);
        self.sent.at_least = self.complete;
        self.sent.at_most = self.complete;
    }

    fn update(&mut self, writing: Option<&Writing>) {
        let Some(Writing {
            output,
            taken_before,
            ..
        }) = writing
        else {
            return;
        };
        let taken = self
            .taken
            .load(Ordering::SeqCst)
            .saturating_sub(*taken_before);
        let is_one_to_one = !self.is_encrypted
            && u64::try_from(output.bytes.len()).is_ok_and(|n| n == output.units);
        let (least, most) = match taken {
            0 => (0, 0),
            _ if is_one_to_one => (taken, taken),
            // Inside a TLS record or between frame headers the exact number is unknown.
            _ => (0, output.units),
        };
        self.sent.at_least = self.complete.saturating_add(least);
        self.sent.at_most = self.complete.saturating_add(most);
    }
}

/// How long an answer may still arrive after writing failed, and how long the last bytes of a
/// request may take after its answer is complete.
const AFTERMATH: Duration = Duration::from_secs(1);

impl Transfer<'_> {
    /// Sends and receives at the same time, because a server may answer before it has read
    /// everything, and may stop reading until its answer is read.
    pub(crate) async fn run(
        self,
        protocol: &mut dyn Protocol,
        sink: &mut dyn Sink,
    ) -> Result<(), ClientError> {
        let (cleared, timeouts, start) = (self.cleared, self.timeouts, self.start);
        let timings = self.timings;
        let (mut reader, mut writer) = tokio::io::split(self.wire);
        let mut account = Account {
            taken: self.taken,
            is_encrypted: self.is_encrypted,
            complete: 0,
            sent: self.sent,
        };
        let mut buffer = vec![0; 16 * 1024];
        let mut writing: Option<Writing> = None;
        let mut write_error: Option<io::Error> = None;
        let mut last_progress = Instant::now();
        loop {
            if writing.is_none()
                && write_error.is_none()
                && let Some(output) = protocol.next_output()
            {
                // SECURITY: the scope may have changed since the last part.
                check_until(cleared, self.cancel, later(start, timeouts.total)).await?;
                writing = Some(account.begin(output));
            }
            let progress = protocol.progress();
            let is_done = progress == Progress::Done;
            let is_last_part = account.ends_with(writing.as_ref());
            if is_done && !is_last_part {
                account.update(writing.as_ref());
                return Ok(());
            }
            let (step, wait) = if write_error.is_some() || is_done {
                (Step::Send, AFTERMATH)
            } else if writing.is_some() {
                (Step::Send, timeouts.send)
            } else {
                let waits_for_answer = account.sent.is_all() && !protocol.has_started();
                timeouts.while_reading(progress, waits_for_answer)
            };
            let (step, deadline) = timeouts.earliest(start, last_progress, step, wait);
            let is_writing = writing.is_some();
            let may_get_more = !is_writing && write_error.is_none();
            tokio::select! {
                biased;
                () = self.cancel.cancelled() => {
                    account.update(writing.as_ref());
                    return Err(ClientError::Cancelled);
                }
                () = sleep_until(deadline) => {
                    account.update(writing.as_ref());
                    return after_waiting(progress, step, write_error);
                }
                ready = poll_fn(|cx| protocol.poll_output(cx)), if may_get_more => {
                    ready?;
                    last_progress = Instant::now();
                }
                result = write_on(&mut writer, writing.as_mut()), if is_writing => {
                    account.update(writing.as_ref());
                    last_progress = Instant::now();
                    if account.sent.at_most > 0 {
                        timings.first_sent.get_or_insert_with(|| start.elapsed());
                    }
                    match result {
                        Ok(false) => {}
                        Ok(true) => {
                            if let Some(done) = writing.take() {
                                account.finish(&done);
                            }
                            if account.sent.is_all() {
                                timings.last_sent.get_or_insert_with(|| start.elapsed());
                            }
                        }
                        // The server may have answered and closed. Its answer is still readable.
                        Err(error) => {
                            write_error = Some(error);
                            writing = None;
                        }
                    }
                }
                result = reader.read(&mut buffer) => {
                    last_progress = Instant::now();
                    let is_clean = match result {
                        Ok(0) => true,
                        Ok(count) => {
                            let arrived = start.elapsed();
                            account.update(writing.as_ref());
                            // SECURITY: an answer can go on for hours. What arrives after its host
                            // left the scope must not be kept.
                            check_until(cleared, self.cancel, later(start, timeouts.total)).await?;
                            let bytes = buffer.get(..count).unwrap_or_default();
                            take_in(bytes, arrived, protocol, sink, timings)?;
                            continue;
                        }
                        // rustls reports a connection that ended without its closing message.
                        Err(error) if error.kind() == ErrorKind::UnexpectedEof => false,
                        Err(error) => {
                            account.update(writing.as_ref());
                            return Err(ClientError::Connection(write_error.unwrap_or(error)));
                        }
                    };
                    account.update(writing.as_ref());
                    return protocol.close(sink, is_clean);
                }
            }
        }
    }
}

/// Hands over what was read from the network, first as it is and then in parts.
fn take_in(
    bytes: &[u8],
    arrived: Duration,
    protocol: &mut dyn Protocol,
    sink: &mut dyn Sink,
    timings: &mut Timings,
) -> Result<(), ClientError> {
    sink.raw(bytes).map_err(ClientError::Sink)?;
    let received = protocol.receive(bytes, sink);
    if protocol.has_started() {
        timings.first_received.get_or_insert(arrived);
    }
    received
}

/// Checks the message again, unless the caller cancels or the time is over.
async fn check_until(
    cleared: &Cleared,
    cancel: &CancellationToken,
    end: Instant,
) -> Result<(), ClientError> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(ClientError::Cancelled),
        () = sleep_until(end) => Err(ClientError::TimedOut(Step::Total)),
        checked = cleared.check() => checked,
    }
}

/// The result once a time limit has passed.
fn after_waiting(
    progress: Progress,
    step: Step,
    write_error: Option<io::Error>,
) -> Result<(), ClientError> {
    match write_error {
        _ if progress == Progress::Done => Ok(()),
        Some(error) => Err(ClientError::Connection(error)),
        None if progress == Progress::MaybeMore && step == Step::Idle => Ok(()),
        None => Err(ClientError::TimedOut(step)),
    }
}

/// Writes or flushes once, and returns whether the part is complete. Nothing is lost when this
/// future is dropped before it finishes.
async fn write_on(
    writer: &mut (dyn AsyncWrite + Send + Unpin),
    writing: Option<&mut Writing>,
) -> io::Result<bool> {
    let Some(writing) = writing else {
        return Ok(true);
    };
    let rest = writing.output.bytes.get(writing.at..).unwrap_or_default();
    if rest.is_empty() {
        writer.flush().await?;
        return Ok(true);
    }
    let count = writer.write(rest).await?;
    if count == 0 {
        return Err(ErrorKind::WriteZero.into());
    }
    writing.at = writing.at.saturating_add(count);
    Ok(false)
}

/// A point in time that stays in reach even for an unlimited duration.
pub(crate) fn later(start: Instant, wait: Duration) -> Instant {
    const FOREVER: Duration = Duration::from_hours(24 * 365);
    start.checked_add(wait.min(FOREVER)).unwrap_or(start)
}
