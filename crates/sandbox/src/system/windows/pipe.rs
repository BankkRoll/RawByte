//! The private pipe from the forwarder of one run to the engine.
#![allow(
    unsafe_code,
    reason = "the runtime creates a pipe with its own access list only through a raw pointer"
)]

use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};

use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
};

use super::{identity, profile_name};
use crate::{exit::Stream, folder::RunFolder};

pub(super) fn address(folder: &RunFolder) -> String {
    format!(r"\\.\pipe\rawbyte-run-{}", folder.id())
}

/// Accepts connections from one run.
pub(crate) struct Endpoint {
    address: String,
    rights: identity::Descriptor,
    next: Option<NamedPipeServer>,
}

// SAFETY: the access list is plain memory that nothing changes after it was made.
unsafe impl Send for Endpoint {}

impl Endpoint {
    pub(crate) fn open(folder: &RunFolder) -> io::Result<Self> {
        let package = identity::package_of(&profile_name(folder.id()))?;
        let mut endpoint = Self {
            address: address(folder),
            rights: identity::shared_with(&package, "GRGW")?,
            next: None,
        };
        endpoint.next = Some(endpoint.create(true)?);
        Ok(endpoint)
    }

    fn create(&self, is_first: bool) -> io::Result<NamedPipeServer> {
        let mut attributes = self.rights.attributes();
        // SAFETY: the pointer refers to a complete `SECURITY_ATTRIBUTES` whose access list lives
        // in `self`. Both outlive the call.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(is_first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(&self.address, (&raw mut attributes).cast())
        }
    }

    pub(crate) async fn accept(&mut self) -> io::Result<Stream> {
        let pipe = match self.next.take() {
            Some(pipe) => pipe,
            None => self.create(false)?,
        };
        pipe.connect().await?;
        // Created before the last one is handed out, so that the name is never free for others.
        self.next = Some(self.create(false)?);
        Ok(Box::new(Connection(Some(pipe))))
    }
}

/// One connection. A pipe cannot close only one direction, and says nothing when asked to. So the
/// end of writing closes all of it, or the program would wait for more. What was written stays
/// readable.
struct Connection(Option<NamedPipeServer>);

impl Connection {
    fn pipe(&mut self) -> io::Result<Pin<&mut NamedPipeServer>> {
        self.0
            .as_mut()
            .map(Pin::new)
            .ok_or_else(|| io::ErrorKind::BrokenPipe.into())
    }
}

impl AsyncRead for Connection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.pipe() {
            Ok(pipe) => pipe.poll_read(context, buffer),
            Err(_) => Poll::Ready(Ok(())),
        }
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.pipe()?.poll_write(context, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.pipe() {
            Ok(pipe) => pipe.poll_flush(context),
            Err(_) => Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.0 = None;
        Poll::Ready(Ok(()))
    }
}
