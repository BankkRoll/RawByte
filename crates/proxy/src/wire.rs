//! A client's connection, with bytes that were read ahead.

use std::{
    io,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll, ready},
    time::Duration,
};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    time::{Instant, timeout},
};

use crate::{
    http1::{Body, Framing, HeadEnd, Malformed},
    shares::Account,
};

/// Most bytes read ahead while a client waits for an answer. They can only be further requests.
const MOST_AHEAD: usize = 64 * 1024;

/// Time for a client to finish a head once it has started it.
const HEAD_TIME: Duration = Duration::from_secs(30);

/// Time between two parts of a request body, and for all of it. The client is on this computer, so
/// only one that wants to keep the memory needs longer.
const BODY_TIME: Duration = Duration::from_secs(60);
const WHOLE_BODY_TIME: Duration = Duration::from_secs(120);

/// Time to write one part to a client that reads nothing.
const WRITE_TIME: Duration = Duration::from_secs(300);

/// Counts the time that a client needs for its body. Time in which the proxy itself waits does not
/// count.
pub(crate) struct BodyClock {
    left: Duration,
}

impl BodyClock {
    pub(crate) const fn new() -> Self {
        Self {
            left: WHOLE_BODY_TIME,
        }
    }

    /// Waits for the next part. `None` means that the time is over.
    pub(crate) async fn next<T>(&mut self, part: impl Future<Output = T>) -> Option<T> {
        let start = Instant::now();
        let part = timeout(BODY_TIME.min(self.left), part).await.ok();
        self.left = self.left.saturating_sub(start.elapsed());
        part.filter(|_| !self.left.is_zero())
    }
}

/// Any byte stream.
pub(crate) trait Stream: AsyncRead + AsyncWrite + Send + Unpin + 'static {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Stream for T {}

/// A stream with the bytes that were read from it but not used.
pub(crate) struct Wire {
    stream: Box<dyn Stream>,
    pending: Vec<u8>,
}

/// Why no request could be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadProblem {
    /// The other side has closed the connection, or took too long.
    Gone,
    Malformed(Malformed),
    /// The body is larger than this proxy keeps in memory.
    TooLarge,
    /// The site uses as much memory as it may.
    Busy,
}

impl From<io::Error> for ReadProblem {
    fn from(_: io::Error) -> Self {
        Self::Gone
    }
}

impl Wire {
    pub(crate) fn new(stream: Box<dyn Stream>) -> Self {
        Self {
            stream,
            pending: Vec::new(),
        }
    }

    /// A stream of these bytes and nothing else, to look at them without taking them.
    pub(crate) fn with(pending: &[u8]) -> Self {
        Self {
            stream: Box::new(tokio::io::empty()),
            pending: pending.to_vec(),
        }
    }

    /// Takes a piece of what has arrived already, with at most this many bytes.
    pub(crate) fn part(&mut self, most: u64) -> Vec<u8> {
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        self.cut(most.min(16 * 1024))
    }

    /// Removes bytes that were looked at with [`Wire::pending`].
    pub(crate) fn take(&mut self, count: usize) {
        self.cut(count);
    }

    pub(crate) fn pending(&self) -> &[u8] {
        &self.pending
    }

    /// Reads more bytes into the buffer. Nothing is lost when this is dropped early.
    pub(crate) async fn fill(&mut self) -> Result<(), ReadProblem> {
        self.pending.reserve(16 * 1024);
        let count = self.stream.read_buf(&mut self.pending).await?;
        if count == 0 {
            return Err(ReadProblem::Gone);
        }
        Ok(())
    }

    /// Waits until there is something to read.
    pub(crate) async fn ready(&mut self) -> Result<(), ReadProblem> {
        if self.pending.is_empty() {
            self.fill().await?;
        }
        Ok(())
    }

    /// Returns when the other side has closed its connection. Until then it reads ahead a little.
    pub(crate) async fn gone(&mut self) {
        while self.pending.len() < MOST_AHEAD {
            if self.fill().await.is_err() {
                return;
            }
        }
        std::future::pending::<()>().await;
    }

    fn cut(&mut self, count: usize) -> Vec<u8> {
        let rest = self.pending.split_off(count.min(self.pending.len()));
        std::mem::replace(&mut self.pending, rest)
    }

    /// Reads the next head of a request. Its first bytes should be there already.
    pub(crate) async fn head(&mut self, limit: usize) -> Result<Vec<u8>, ReadProblem> {
        let read = async {
            // One empty line before a request is a known habit of old clients.
            while self.pending.len() < 2 && b"\r\n".starts_with(&self.pending) {
                self.fill().await?;
            }
            if self.pending.starts_with(b"\r\n") {
                self.cut(2);
            }
            let mut end = HeadEnd::default();
            loop {
                let found = end.find(&self.pending, true);
                match found.map_err(ReadProblem::Malformed)? {
                    Some(length) if length <= limit => return Ok(self.cut(length)),
                    None if self.pending.len() < limit => self.fill().await?,
                    _ => return Err(ReadProblem::Malformed(Malformed::TooLarge)),
                }
            }
        };
        timeout(HEAD_TIME, read)
            .await
            .unwrap_or(Err(ReadProblem::Gone))
    }

    /// Reads a whole body exactly as it arrives, chunk framing included, and pays for its memory.
    pub(crate) async fn body(
        &mut self,
        framing: Framing,
        limit: usize,
        account: &mut Account,
    ) -> Result<Vec<u8>, ReadProblem> {
        let mut reader = Body::new(framing);
        let mut body = Vec::new();
        let mut clock = BodyClock::new();
        while !reader.is_done() {
            let ready = clock.next(self.ready()).await;
            ready.ok_or(ReadProblem::Gone)??;
            let used = reader.feed(&self.pending).map_err(ReadProblem::Malformed)?;
            let length = body.len().saturating_add(used);
            if length > limit {
                return Err(ReadProblem::TooLarge);
            }
            // The next bytes are read ahead only so far, and the part above stays where it is.
            tokio::select! {
                biased;
                paid = account.reach(length) => paid.map_err(|_| ReadProblem::Busy)?,
                () = self.gone() => return Err(ReadProblem::Gone),
            }
            body.append(&mut self.cut(used));
        }
        account.complete();
        Ok(body)
    }

    /// Reads until the next head is complete, without taking it. False if it never comes.
    pub(crate) async fn has_head(&mut self, limit: usize) -> bool {
        let mut end = HeadEnd::default();
        loop {
            // Empty lines before a request look like the end of a head.
            let start = self.pending.iter().position(|byte| !b"\r\n".contains(byte));
            if start.is_some_and(|start| start > 2) {
                return true;
            }
            if let Some(start) = start {
                let head = self.pending.get(start..).unwrap_or_default();
                match end.find(head, true) {
                    Ok(None) => {}
                    Ok(Some(_)) | Err(_) => return true,
                }
            }
            if self.pending.len() > limit {
                return true;
            }
            if self.fill().await.is_err() {
                return false;
            }
        }
    }

    /// Writes and flushes, so that a streamed part arrives at once.
    pub(crate) async fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        let write = async {
            self.stream.write_all(bytes).await?;
            self.stream.flush().await
        };
        timeout(WRITE_TIME, write)
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }

    /// Ends the connection and gives the client a moment to read what was sent. Closing with
    /// unread bytes makes some systems throw the last answer away.
    pub(crate) async fn close(mut self) {
        let _ = timeout(Duration::from_secs(1), self.stream.shutdown()).await;
        let mut buffer = [0; 4096];
        let drain = async {
            while matches!(self.stream.read(&mut buffer).await, Ok(count) if count > 0) {}
        };
        let _ = timeout(Duration::from_millis(500), drain).await;
    }
}

impl AsyncRead for Wire {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.pending.is_empty() {
            return Pin::new(&mut self.stream).poll_read(cx, buffer);
        }
        let count = self.pending.len().min(buffer.remaining());
        let part = self.cut(count);
        buffer.put_slice(&part);
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Wire {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// How long one direction may be silent after the other one has ended.
const FAREWELL: Duration = Duration::from_secs(5);

/// Passes bytes on in both directions until both sides have ended. Either side may break off at any
/// time, which is not a failure.
///
/// SECURITY: a server that keeps its side open after the browser has closed would otherwise use a
/// place of this proxy for ever.
pub(crate) async fn pipe(
    browser: impl AsyncRead + AsyncWrite + Unpin,
    server: impl AsyncRead + AsyncWrite + Unpin,
) {
    let (browser_reader, browser_writer) = tokio::io::split(browser);
    let (server_reader, server_writer) = tokio::io::split(server);
    let passed = Passed::default();
    // A browser may stop reading for long, as with a paused video. A server that takes nothing
    // hides that the browser is gone.
    let to_server = one_way(
        browser_reader,
        server_writer,
        Some(WRITE_TIME),
        &passed.written,
    );
    let to_browser = one_way(server_reader, browser_writer, None, &passed.read);
    tokio::pin!(to_server, to_browser);
    tokio::select! {
        ended = &mut to_server => if ended.is_ok() {
            last_words(to_browser, &passed.read).await;
        },
        ended = &mut to_browser => if ended.is_ok() {
            last_words(to_server, &passed.written).await;
        },
    }
}

/// Waits for the other direction as long as it goes on.
async fn last_words(rest: impl Future<Output = io::Result<()>>, passed: &AtomicU64) {
    tokio::pin!(rest);
    loop {
        let before = passed.load(Ordering::Relaxed);
        if timeout(FAREWELL, &mut rest).await.is_ok() || passed.load(Ordering::Relaxed) == before {
            return;
        }
    }
}

async fn one_way(
    mut reader: impl AsyncRead + Unpin,
    mut writer: impl AsyncWrite + Unpin,
    patience: Option<Duration>,
    passed: &AtomicU64,
) -> io::Result<()> {
    let mut buffer = vec![0; 16 * 1024];
    loop {
        let count = reader.read(&mut buffer).await?;
        if count == 0 {
            return writer.shutdown().await;
        }
        let write = async {
            let part = buffer.get(..count).unwrap_or_default();
            writer.write_all(part).await?;
            writer.flush().await
        };
        match patience {
            Some(patience) => timeout(patience, write)
                .await
                .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))?,
            None => write.await?,
        }
        add(passed, count);
    }
}

/// Bytes that passed in each direction. The numbers survive a broken connection.
#[derive(Clone, Debug, Default)]
pub(crate) struct Passed {
    read: Arc<AtomicU64>,
    written: Arc<AtomicU64>,
}

impl Passed {
    pub(crate) fn read(&self) -> u64 {
        self.read.load(Ordering::Relaxed)
    }

    pub(crate) fn written(&self) -> u64 {
        self.written.load(Ordering::Relaxed)
    }
}

/// Counts the bytes of a stream.
pub(crate) struct Counted<S> {
    pub(crate) stream: S,
    pub(crate) passed: Passed,
}

fn add(counter: &AtomicU64, count: usize) {
    counter.fetch_add(u64::try_from(count).unwrap_or(u64::MAX), Ordering::Relaxed);
}

impl<S: AsyncRead + Unpin> AsyncRead for Counted<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        ready!(Pin::new(&mut self.stream).poll_read(cx, buffer))?;
        let count = buffer.filled().len().saturating_sub(before);
        add(&self.passed.read, count);
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Counted<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let count = ready!(Pin::new(&mut self.stream).poll_write(cx, data))?;
        add(&self.passed.written, count);
        Poll::Ready(Ok(count))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt;

    use super::{ReadProblem, Wire};
    use crate::Malformed;

    #[tokio::test]
    async fn a_head_that_arrives_at_once_has_the_same_limit() {
        let head = b"GET / HTTP/1.1\r\nA: b\r\n\r\n";
        for (limit, expected) in [
            (head.len(), Ok(head.to_vec())),
            (
                head.len() - 1,
                Err(ReadProblem::Malformed(Malformed::TooLarge)),
            ),
        ] {
            let (mut client, server) = tokio::io::duplex(1024);
            client.write_all(head).await.unwrap();
            assert_eq!(Wire::new(Box::new(server)).head(limit).await, expected);
        }
    }
}
