//! The local channel between the engine and its clients.
//!
//! | | Windows | Other systems |
//! | --- | --- | --- |
//! | Channel | Named pipe with a random name | Unix socket in a private folder |
//! | Other users | The access list has one entry, for the pipe's owner | The folder has mode 0700 |
//! | Sandboxed programs of the same user | Label that refuses reading and writing from below | Whatever hides the folder |
//! | Other machines | Remote clients are rejected | Not possible |
//! | A channel planted first | Random name, and creation fails when the name exists | Same |
//! | Who is there | Process ID from the system | User and process ID from the system |
//!
//! A web page cannot open either kind of channel.

use std::{
    io,
    path::{Path, PathBuf},
    pin::Pin,
    task::{Context, Poll},
};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

/// Start of every channel name.
const NAME: &str = "rawbyte-";

/// Accepts connections from programs of this user.
pub struct Listener(system::Listener);

impl Listener {
    /// Opens a channel with a new random name.
    ///
    /// `folder` is a private folder of the engine. Only systems with Unix sockets put something
    /// there, a link to the folder of the socket. It must be called inside a Tokio runtime.
    pub fn bind(folder: &Path) -> io::Result<Self> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| io::Error::other("no random values"))?;
        let name = random
            .iter()
            .fold(NAME.to_owned(), |name, byte| format!("{name}{byte:02x}"));
        system::Listener::bind(folder, &name).map(Self)
    }

    /// Where clients connect. It is not a secret.
    pub fn address(&self) -> &str {
        self.0.address()
    }

    /// Waits for the next connection.
    pub async fn accept(&self) -> io::Result<Stream> {
        self.0.accept().await.map(Stream)
    }
}

/// Connects to a channel, waiting while every instance is busy. Give it a time limit.
pub async fn connect(address: &str) -> io::Result<Stream> {
    system::connect(address).await.map(Stream)
}

/// One open connection.
pub struct Stream(system::Stream);

impl Stream {
    /// Process on the other side, as the system knows it.
    pub fn peer(&self) -> io::Result<Peer> {
        Peer::find(self.0.peer_process()?)
    }

    /// Splits it for reading and writing at the same time. The connection closes when both parts
    /// are dropped.
    pub fn split(self) -> (ReadHalf, WriteHalf) {
        let (read, write) = self.0.split();
        (ReadHalf(read), WriteHalf(write))
    }
}

/// The receiving part of a connection.
pub struct ReadHalf(system::ReadHalf);

impl AsyncRead for ReadHalf {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(context, buffer)
    }
}

/// The sending part of a connection.
pub struct WriteHalf(system::WriteHalf);

impl AsyncWrite for WriteHalf {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(context, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(context)
    }
}

/// The program on the other side of a connection.
///
/// SECURITY: this stops another program from posing as Rawbyte by simply connecting. It cannot
/// stop a program that runs code inside a Rawbyte process or replaces the installed files, which
/// a program of the same user can do on most systems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    /// Process ID.
    pub process: u32,
    /// Program file that the process runs.
    pub program: PathBuf,
}

impl Peer {
    fn find(process: u32) -> io::Result<Self> {
        let id = Pid::from_u32(process);
        let mut system = System::new().map_err(io::Error::other)?;
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[id]),
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
        );
        let program = system
            .process(id)
            .and_then(sysinfo::Process::exe)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the process is unknown"))?;
        Ok(Self {
            process,
            program: program.canonicalize()?,
        })
    }

    /// Whether the same process still runs.
    pub fn is_running(&self) -> bool {
        Self::find(self.process).is_ok_and(|now| now == *self)
    }

    /// Whether the process runs this program file.
    pub fn runs(&self, program: &Path) -> bool {
        program
            .canonicalize()
            .is_ok_and(|program| program == self.program)
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, time::Duration};

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        time::timeout,
    };

    use super::{Listener, connect};

    const SOON: Duration = Duration::from_secs(10);

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[tokio::test]
    async fn both_sides_know_the_other_process() {
        let folder = folder();
        let listener = Listener::bind(folder.path()).unwrap();
        let (client, server) = tokio::join!(connect(listener.address()), listener.accept());
        let program = std::env::current_exe().unwrap();
        // Both stay open, because macOS names nobody on a closed side.
        for stream in &[client.unwrap(), server.unwrap()] {
            let peer = stream.peer().unwrap();
            assert_eq!(peer.process, std::process::id());
            assert!(peer.runs(&program));
            assert!(!peer.runs(Path::new("missing")));
        }
    }

    #[tokio::test]
    async fn bytes_travel_both_ways_at_once() {
        let folder = folder();
        let listener = Listener::bind(folder.path()).unwrap();
        let (client, server) = tokio::join!(connect(listener.address()), listener.accept());
        let large = vec![7; 1024 * 1024];
        let run = |stream: super::Stream| {
            let large = large.clone();
            async move {
                let (mut read, mut write) = stream.split();
                let mut received = vec![0; large.len()];
                let (sent, got) =
                    tokio::join!(write.write_all(&large), read.read_exact(&mut received));
                sent.unwrap();
                got.unwrap();
                assert_eq!(received, large);
                // Both keep their end open until the other has read everything.
                (read, write)
            }
        };
        let both = async { tokio::join!(run(client.unwrap()), run(server.unwrap())) };
        timeout(SOON, both).await.unwrap();
    }

    #[tokio::test]
    async fn a_closed_side_is_noticed() {
        let folder = folder();
        let listener = Listener::bind(folder.path()).unwrap();
        let (client, server) = tokio::join!(connect(listener.address()), listener.accept());
        drop(client.unwrap());
        let (mut read, _write) = server.unwrap().split();
        let mut buffer = [0; 1];
        let end = timeout(SOON, read.read(&mut buffer)).await.unwrap();
        assert!(matches!(end, Ok(0) | Err(_)));
    }

    #[tokio::test]
    async fn clients_that_leave_at_once_do_not_block_the_next_one() {
        let folder = folder();
        let listener = Listener::bind(folder.path()).unwrap();
        let address = listener.address().to_owned();
        let accept = tokio::spawn(async move {
            loop {
                if let Ok(stream) = listener.accept().await {
                    let (mut read, _write) = stream.split();
                    let mut byte = [0];
                    if matches!(read.read(&mut byte).await, Ok(1)) {
                        return byte[0];
                    }
                }
            }
        });
        for _ in 0..200 {
            drop(timeout(SOON, connect(&address)).await.unwrap());
        }
        let last = timeout(SOON, connect(&address)).await.unwrap().unwrap();
        let (_read, mut write) = last.split();
        write.write_all(&[42]).await.unwrap();
        assert_eq!(timeout(SOON, accept).await.unwrap().unwrap(), 42);
    }

    #[tokio::test]
    async fn only_addresses_of_this_kind_are_tried() {
        for address in [
            "",
            "rawbyte",
            "\\\\server\\pipe\\rawbyte-1",
            "\\\\.\\pipe\\other",
        ] {
            // Any other error would mean that the address was opened.
            let error = timeout(SOON, connect(address)).await.unwrap().err();
            let kind = error.map(|error| error.kind());
            assert_eq!(kind, Some(std::io::ErrorKind::InvalidInput), "{address}");
        }
    }
    /// Set for the copy of this test program that [`a_program_below_the_normal_level_is_refused`]
    /// starts. It holds the address that the copy tries to open.
    #[cfg(windows)]
    const TRY: &str = "RAWBYTE_TEST_ADDRESS";

    /// Does nothing in a normal run.
    #[cfg(windows)]
    #[tokio::test]
    async fn opens_the_given_address() {
        if let Ok(address) = std::env::var(TRY) {
            let opened = timeout(SOON, connect(&address)).await.unwrap();
            std::process::exit(if opened.is_ok() { 40 } else { 41 });
        }
    }

    /// The sandboxed part of a browser runs like this. The label of a program file gives its
    /// process a low level.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_program_below_the_normal_level_is_refused() {
        use std::process::Command;

        let folder = folder();
        let listener = Listener::bind(folder.path()).unwrap();
        let address = listener.address().to_owned();
        let accepting = tokio::spawn(async move {
            loop {
                drop(listener.accept().await);
            }
        });
        let copy = folder.path().join("copy.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
        let run = || {
            let mut command = Command::new(&copy);
            command
                .args(["--exact", "transport::tests::opens_the_given_address"])
                .env(TRY, &address);
            command.output().unwrap().status.code()
        };
        assert_eq!(run(), Some(40), "the copy cannot connect at all");
        // Setting the label needs a right that a folder outside the profile may not give.
        for change in [["/grant", "*S-1-3-4:F"], ["/setintegritylevel", "low"]] {
            let output = Command::new("icacls")
                .arg(&copy)
                .args(change)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        }
        assert_eq!(run(), Some(41), "a low program opened the pipe");
        accepting.abort();
    }
}
