//! Unix sockets.

use std::{
    fs::{self, DirBuilder},
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

use tokio::net::{
    UnixListener, UnixStream,
    unix::{OwnedReadHalf, OwnedWriteHalf},
};

const FOLDER: &str = "channel";

pub(super) struct Listener {
    address: String,
    /// The user who owns the folder, which is the one who runs the engine.
    owner: u32,
    socket: UnixListener,
}

impl Listener {
    pub(super) fn bind(parent: &Path, name: &str) -> io::Result<Self> {
        let folder = parent.join(FOLDER);
        // SECURITY: the folder is what keeps other users out. Some systems ignore the mode of the
        // socket itself. A folder left by an earlier engine is removed, never trusted.
        match fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        DirBuilder::new().mode(0o700).create(&folder)?;
        let owner = fs::symlink_metadata(&folder)?.uid();
        let path = folder.join(name);
        let address = path
            .to_str()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "use a UTF-8 path"))?
            .to_owned();
        Ok(Self {
            socket: UnixListener::bind(&path)?,
            address,
            owner,
        })
    }

    pub(super) fn address(&self) -> &str {
        &self.address
    }

    pub(super) async fn accept(&self) -> io::Result<Stream> {
        let (socket, _) = self.socket.accept().await?;
        check_user(&socket, self.owner)?;
        Ok(Stream(socket))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // The next engine clears the folder, so a failure here leaves nothing dangerous.
        let _ = fs::remove_file(&self.address);
    }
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
    use std::{fs, os::unix::fs::PermissionsExt};

    use super::{FOLDER, Listener};

    #[tokio::test]
    async fn the_folder_is_private_and_replaced() {
        let parent = tempfile::tempdir().unwrap();
        let folder = parent.path().join(FOLDER);
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();
        fs::write(folder.join("planted"), "x").unwrap();

        let listener = Listener::bind(parent.path(), "rawbyte-1").unwrap();
        let mode = fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        assert!(!folder.join("planted").exists());
        drop(listener);
        assert!(!folder.join("rawbyte-1").exists());
    }
}
