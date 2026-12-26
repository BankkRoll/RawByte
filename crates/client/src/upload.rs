//! A request body that is sent while it arrives, so that it never has to fit in memory.

use std::task::{Context, Poll, ready};

use tokio::sync::mpsc;

use crate::{ClientError, Unclear, reading::UploadScan};

/// Parts that wait between the two sides.
const PARTS: usize = 4;

/// The end of an upload that the client reads.
#[derive(Debug)]
pub struct Upload(mpsc::Receiver<Vec<u8>>);

/// The end of an upload that its source fills. Dropping it before the announced length is reached
/// ends the exchange.
#[derive(Clone, Debug)]
pub struct UploadSource(mpsc::Sender<Vec<u8>>);

/// A place for one part of an upload.
#[derive(Debug)]
pub struct UploadPlace<'a>(mpsc::Permit<'a, Vec<u8>>);

/// Creates both ends of an upload. Few parts fit between them, so a slow server slows the source.
pub fn upload() -> (UploadSource, Upload) {
    let (source, upload) = mpsc::channel(PARTS);
    (UploadSource(source), Upload(upload))
}

impl UploadSource {
    /// Waits until another part fits. `None` means that the exchange is over. Nothing is lost when
    /// this future is dropped.
    pub async fn place(&self) -> Option<UploadPlace<'_>> {
        self.0.reserve().await.ok().map(UploadPlace)
    }
}

impl UploadPlace<'_> {
    /// Hands over the next part. Keep it small, such as 16 KiB, because parts wait in memory.
    pub fn fill(self, part: Vec<u8>) {
        self.0.send(part);
    }
}

/// The side of the connection.
pub(crate) struct Uploading {
    input: mpsc::Receiver<Vec<u8>>,
    scan: UploadScan,
    /// Bytes that have not arrived yet.
    left: u64,
    /// Bytes that were searched and may leave.
    pub(crate) cleared: Vec<u8>,
}

impl Uploading {
    pub(crate) fn new(upload: Upload, length: u64) -> Self {
        Self {
            input: upload.0,
            scan: UploadScan::new(),
            left: length,
            cleared: Vec::new(),
        }
    }

    /// Waits until more may leave.
    pub(crate) fn poll_more(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), ClientError>> {
        const WRONG_LENGTH: ClientError =
            ClientError::Settings("the upload does not have the length that its head announces");
        // SECURITY: after a refusal nothing of this body may follow.
        let hidden = |_| ClientError::Unclear(Unclear::Upload);
        while self.cleared.is_empty() {
            if self.left == 0 {
                return Poll::Pending;
            }
            let Some(part) = ready!(self.input.poll_recv(cx)) else {
                return Poll::Ready(Err(WRONG_LENGTH));
            };
            let length = u64::try_from(part.len()).unwrap_or(u64::MAX);
            let Some(left) = self.left.checked_sub(length) else {
                return Poll::Ready(Err(WRONG_LENGTH));
            };
            self.scan.feed(&part, &mut self.cleared).map_err(hidden)?;
            self.left = left;
            if left == 0 {
                self.scan.finish(&mut self.cleared).map_err(hidden)?;
            }
        }
        Poll::Ready(Ok(()))
    }
}
