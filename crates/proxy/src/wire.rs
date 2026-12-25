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
    time::timeout,
};

use crate::http1::{Body, Framing, HeadEnd, Malformed};

/// Most bytes read ahead while a client waits for an answer. They can only be further requests.
const MOST_AHEAD: usize = 64 * 1024;

/// Time for a client to finish a head once it has started it.
const HEAD_TIME: Duration = Duration::from_secs(30);

/// Time between two parts of a request body.
const BODY_TIME: Duration = Duration::from_secs(60);

/// Time to write one part to a client that reads nothing.
const WRITE_TIME: Duration = Duration::from_secs(300);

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

    /// Reads a whole body exactly as it arrives, chunk framing included.
    pub(crate) async fn body(
        &mut self,
        framing: Framing,
        limit: usize,
    ) -> Result<Vec<u8>, ReadProblem> {
        let mut reader = Body::new(framing);
        let mut body = Vec::new();
        while !reader.is_done() {
            timeout(BODY_TIME, self.ready())
                .await
                .map_err(|_| ReadProblem::Gone)??;
            let used = reader.feed(&self.pending).map_err(ReadProblem::Malformed)?;
            if body.len().saturating_add(used) > limit {
                return Err(ReadProblem::TooLarge);
            }
            body.append(&mut self.cut(used));
        }
        Ok(body)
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
