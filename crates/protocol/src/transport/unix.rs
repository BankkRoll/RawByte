//! Unix sockets.
//!
//! The path of a socket may have at most 104 bytes on macOS and 108 on Linux, which the data folder
//! of a normal user already exceeds. The socket therefore lies in a private folder directly under
//! `/tmp`. The data folder keeps a link to it, so the next engine can delete what a crash left.

use std::{
    fs::{self, DirBuilder},
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt, symlink},
    path::{Path, PathBuf},
};

use tokio::net::{
    UnixListener, UnixStream,
    unix::{OwnedReadHalf, OwnedWriteHalf},
};

/// Link in the data folder.
const LINK: &str = "channel";
/// Every system has it, and only the owner of an entry can delete or rename it.
const SHORT: &str = "/tmp";
const SOCKET: &str = "rawbyte-engine";

pub(super) struct Listener {
    address: String,
    folder: PathBuf,
    link: PathBuf,
    /// The user who owns the folder, which is the one who runs the engine.
    owner: u32,
    socket: UnixListener,
}

impl Listener {
    pub(super) fn bind(parent: &Path, name: &str) -> io::Result<Self> {
        let folder = Path::new(SHORT).join(name);
        let link = parent.join(LINK);
        // SECURITY: the folder is what keeps other users out. Some systems ignore the mode of the
        // socket itself. This fails if the name exists, so a planted folder is never used.
        DirBuilder::new().mode(0o700).create(&folder)?;
        Self::open(&folder, &link).inspect_err(|_| {
            let _ = fs::remove_dir_all(&folder);
        })
    }

    fn open(folder: &Path, link: &Path) -> io::Result<Self> {
        let owner = fs::symlink_metadata(folder)?.uid();
        clear(link, owner)?;
        symlink(folder, link)?;
        let path = folder.join(SOCKET);
        let address = path
            .to_str()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "use a UTF-8 path"))?
            .to_owned();
        Ok(Self {
            socket: UnixListener::bind(&path)?,
            address,
            folder: folder.to_owned(),
            link: link.to_owned(),
            owner,
        })
    }

    pub(super) fn address(&self) -> &str {
        &self.address
    }

    pub(super) async fn accept(&self) -> io::Result<Stream> {
        loop {
            let (socket, _) = self.socket.accept().await?;
            match check_user(&socket, self.owner) {
                // COMPAT: macOS forgets who was there once the other side has left.
                Err(error) if error.kind() == io::ErrorKind::NotConnected => {}
                checked => return checked.map(|()| Stream(socket)),
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // The next engine clears what stays here.
        let _ = fs::remove_dir_all(&self.folder);
        if fs::read_link(&self.link).is_ok_and(|target| target == self.folder) {
            let _ = fs::remove_file(&self.link);
        }
    }
}

/// Deletes the link of an earlier engine, and its folder if it is one of ours.
fn clear(link: &Path, owner: u32) -> io::Result<()> {
    let facts = match fs::symlink_metadata(link) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    if !facts.is_symlink() {
        return if facts.is_dir() {
            fs::remove_dir_all(link)
        } else {
            fs::remove_file(link)
        };
    }
    let folder = fs::read_link(link)?;
    let is_ours = folder.parent() == Some(Path::new(SHORT))
        && folder
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(super::NAME))
        && fs::symlink_metadata(&folder).is_ok_and(|facts| facts.is_dir() && facts.uid() == owner);
    if is_ours {
        let _ = fs::remove_dir_all(&folder);
    }
    fs::remove_file(link)
}

/// SECURITY: the system reports who is on the other side. It cannot be faked.
fn check_user(socket: &UnixStream, owner: u32) -> io::Result<()> {
    if socket.peer_cred()?.uid() == owner {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

pub(super) async fn connect(address: &str) -> io::Result<Stream> {
    let path = PathBuf::from(address);
    let is_ours = path.is_absolute()
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(super::NAME));
    if !is_ours {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let socket = UnixStream::connect(&path).await?;
    // Another user could have planted the folder. This program's own user is the owner of its
    // own end of a socket pair.
    let own = UnixStream::pair()?.0.peer_cred()?.uid();
    check_user(&socket, own)?;
    Ok(Stream(socket))
}

pub(super) struct Stream(UnixStream);

impl Stream {
    pub(super) fn peer_process(&self) -> io::Result<u32> {
        self.0
            .peer_cred()?
            .pid()
            .and_then(|process| u32::try_from(process).ok())
            .ok_or_else(|| io::ErrorKind::Unsupported.into())
    }

    pub(super) fn split(self) -> (ReadHalf, WriteHalf) {
        self.0.into_split()
    }
}

pub(super) type ReadHalf = OwnedReadHalf;
pub(super) type WriteHalf = OwnedWriteHalf;

#[cfg(test)]
mod tests {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
    };

    use super::{LINK, Listener, SHORT};

    /// Names for one test, which other tests and engines do not use.
    fn name(which: &str) -> String {
        format!("rawbyte-test-{}-{which}", std::process::id())
    }

    #[tokio::test]
    async fn the_folder_is_private_and_leaves_nothing() {
        let parent = tempfile::tempdir().unwrap();
        let name = name("private");
        let folder = Path::new(SHORT).join(&name);
        let listener = Listener::bind(parent.path(), &name).unwrap();
        let mode = fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        // A folder that is already there is never trusted.
        assert!(Listener::bind(parent.path(), &name).is_err());
        drop(listener);
        assert!(!folder.exists());
        assert!(fs::symlink_metadata(parent.path().join(LINK)).is_err());
    }

    #[tokio::test]
    async fn a_long_data_folder_works() {
        let parent = tempfile::tempdir().unwrap();
        let long = parent.path().join("a".repeat(120));
        fs::create_dir(&long).unwrap();
        let listener = Listener::bind(&long, &name("long")).unwrap();
        assert!(listener.address().len() < 104);
    }

    #[tokio::test]
    async fn what_a_crash_left_is_deleted_and_nothing_else() {
        let parent = tempfile::tempdir().unwrap();
        let link = parent.path().join(LINK);
        let left = Path::new(SHORT).join(name("left"));
        fs::create_dir(&left).unwrap();
        symlink(&left, &link).unwrap();
        drop(Listener::bind(parent.path(), &name("next")).unwrap());
        assert!(!left.exists());

        let other = parent.path().join("rawbyte-other");
        fs::create_dir(&other).unwrap();
        symlink(&other, &link).unwrap();
        drop(Listener::bind(parent.path(), &name("last")).unwrap());
        assert!(other.exists());
    }
}
