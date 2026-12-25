//! Named pipes.

use std::{
    fs::OpenOptions,
    io,
    os::windows::{fs::OpenOptionsExt, io::OwnedHandle},
    path::Path,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

use interprocess::os::windows::{
    named_pipe::{
        PipeListenerOptions, pipe_mode,
        tokio::{DuplexPipeStream, PipeListener},
    },
    security_descriptor::SecurityDescriptor,
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use widestring::U16CString;

const FOLDER: &str = r"\\.\pipe\";
const BUFFER: u32 = 64 * 1024;

/// Who may open the pipe, in the system's own notation.
///
/// SECURITY: `D:P` starts a list that inherits nothing. Its one entry gives access to the owner
/// (`OW`), which is the user who runs the engine. Everyone else is refused, because nothing else
/// is listed. The label after `S:` refuses reading and writing to programs that run below the
/// normal level, such as the sandboxed part of a browser.
const ACCESS: &str = "D:P(A;;GA;;;OW)S:(ML;;NWNR;;;ME)";

/// `ERROR_PIPE_BUSY`: every instance is taken, and the next one is about to appear.
const BUSY: i32 = 231;
const BUSY_WAIT: Duration = Duration::from_millis(5);

/// `SECURITY_IDENTIFICATION`: the server may learn who the client is, but cannot act as the
/// client. Without it, a planted pipe could borrow the rights of whoever connects.
const IDENTIFY_ONLY: u32 = 1 << 16;
/// `FILE_FLAG_OVERLAPPED`, which the asynchronous runtime needs.
const OVERLAPPED: u32 = 1 << 30;

type Pipe = DuplexPipeStream<pipe_mode::Bytes>;

pub(super) struct Listener {
    address: String,
    pipe: PipeListener<pipe_mode::Bytes, pipe_mode::Bytes>,
}

impl Listener {
    /// The library always asks the system to fail when a pipe of this name already exists, so a
    /// planted one is noticed.
    pub(super) fn bind(_: &Path, name: &str) -> io::Result<Self> {
        let address = format!("{FOLDER}{name}");
        let access = U16CString::from_str(ACCESS).map_err(io::Error::other)?;
        let pipe = PipeListenerOptions::new()
            .path(address.as_str())
            .security_descriptor(Some(SecurityDescriptor::deserialize(&access)?))
            .accept_remote(false)
            .inheritable(false)
            .input_buffer_size_hint(BUFFER)
            .output_buffer_size_hint(BUFFER)
            .create_tokio()?;
        Ok(Self { address, pipe })
    }

    pub(super) fn address(&self) -> &str {
        &self.address
    }

    pub(super) async fn accept(&self) -> io::Result<Stream> {
        self.pipe.accept().await.map(Stream::new)
    }
}

pub(super) async fn connect(address: &str) -> io::Result<Stream> {
    // Another folder could be on another machine, and connecting there would send this user's
    // sign-in over the network.
    let is_ours = address
        .strip_prefix(FOLDER)
        .and_then(|name| name.strip_prefix(super::NAME))
        .is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    if !is_ours {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    loop {
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OVERLAPPED)
            .security_qos_flags(IDENTIFY_ONLY)
            .open(address);
        match opened {
            Err(error) if error.raw_os_error() == Some(BUSY) => {
                tokio::time::sleep(BUSY_WAIT).await;
            }
            Err(error) => return Err(error),
            Ok(file) => {
                return Pipe::try_from(OwnedHandle::from(file))
                    .map(Stream::new)
                    .map_err(|_| io::Error::other("the pipe cannot be used"));
            }
        }
    }
}

struct Shared(Pipe);

impl Drop for Shared {
    /// The library would hand a pipe with unread data to a thread that waits until the other side
    /// has read it. A client that never reads could collect any number of those.
    fn drop(&mut self) {
        self.0.assume_flushed();
    }
}

pub(super) struct Stream(Arc<Shared>);

impl Stream {
    fn new(pipe: Pipe) -> Self {
        Self(Arc::new(Shared(pipe)))
    }

    pub(super) fn peer_process(&self) -> io::Result<u32> {
        self.0.0.peer_process_id()
    }

    pub(super) fn split(self) -> (ReadHalf, WriteHalf) {
        (ReadHalf(Arc::clone(&self.0)), WriteHalf(self.0))
    }
}

pub(super) struct ReadHalf(Arc<Shared>);

impl AsyncRead for ReadHalf {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut &self.0.0).poll_read(context, buffer)
    }
}

pub(super) struct WriteHalf(Arc<Shared>);

impl AsyncWrite for WriteHalf {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut &self.0.0).poll_write(context, bytes)
    }

    /// Flushing a pipe means waiting until the other side has read everything, which nothing here
    /// needs. Written bytes are on their way without it.
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, process::Command, time::Duration};

    use tokio::io::AsyncWriteExt;

    use super::{FOLDER, Listener, connect};

    #[tokio::test]
    async fn an_existing_pipe_of_the_same_name_is_noticed() {
        let name = format!("rawbyte-{:032x}", std::process::id());
        let _planted = Listener::bind(Path::new(""), &name).unwrap();
        assert!(Listener::bind(Path::new(""), &name).is_err());
    }

    #[tokio::test]
    async fn the_access_list_names_only_the_owner() {
        let name = format!("rawbyte-{:032x}", u64::from(std::process::id()) + (1 << 40));
        let _listener = Listener::bind(Path::new(""), &name).unwrap();
        let script = format!(
            "$pipe = New-Object IO.Pipes.NamedPipeClientStream('.', '{name}', \
             [IO.Pipes.PipeAccessRights]'ReadWrite, ReadPermissions', 0, 'Identification', 'None'); \
             $pipe.Connect(5000); \
             $pipe.GetAccessControl().GetSecurityDescriptorSddlForm('Access')"
        );
        let output = tokio::task::spawn_blocking(move || {
            Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .output()
        })
        .await
        .unwrap()
        .unwrap();
        let list = String::from_utf8_lossy(&output.stdout);
        let errors = String::from_utf8_lossy(&output.stderr);
        // `FA` is what the general right in the request means for a pipe.
        assert_eq!(list.trim(), "D:P(A;;FA;;;OW)", "{errors}");
        assert!(FOLDER.starts_with(r"\\.\"));
    }
    /// A program that plants a pipe learns who connects and gets no rights from it.
    #[tokio::test]
    async fn a_planted_pipe_cannot_act_as_the_client() {
        let name = format!("rawbyte-{:032x}", u64::from(std::process::id()) + (2 << 40));
        let script = format!(
            "$pipe = New-Object IO.Pipes.NamedPipeServerStream('{name}'); \
             $pipe.WaitForConnection(); \
             $null = $pipe.ReadByte(); \
             $pipe.RunAsClient({{ $script:level = \
             [Security.Principal.WindowsIdentity]::GetCurrent().ImpersonationLevel }}); \
             $level"
        );
        let server = tokio::task::spawn_blocking(move || {
            Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .output()
        });
        let address = format!("{FOLDER}{name}");
        let client = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Ok(client) = connect(&address).await {
                    return client;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        let (_read, mut write) = client.await.unwrap().split();
        write.write_all(b"x").await.unwrap();
        let output = server.await.unwrap().unwrap();
        let level = String::from_utf8_lossy(&output.stdout);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(level.trim(), "Identification", "{errors}");
    }
}
