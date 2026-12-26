//! The folder with the public certificate.
//!
//! | File | Content |
//! | --- | --- |
//! | `authority.der` | The certificate |
//! | `authority.new.der` | The certificate of an authority whose creation has not finished |
//! | `authority.lock` | Empty. One process at a time holds a lock on it |

use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use crate::OpenError;

const CURRENT: &str = "authority.der";
const UNFINISHED: &str = "authority.new.der";
const LOCK: &str = "authority.lock";
/// Certificates of this crate need less than one kilobyte.
const MAX_BYTES: u64 = 16 * 1024;
const RETRY: Duration = Duration::from_millis(20);

/// The folder, for as long as this process has it for itself. The system releases the lock when
/// the process ends, however that happens.
pub(crate) struct Folder {
    path: PathBuf,
    _lock: File,
}

impl Folder {
    /// Creates the folder if needed and waits until no other process or thread uses it.
    pub(crate) fn lock(path: &Path, patience: Duration) -> Result<Self, OpenError> {
        fs::create_dir_all(path)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.join(LOCK))?;
        let start = Instant::now();
        loop {
            match lock.try_lock() {
                Ok(()) => {
                    return Ok(Self {
                        path: path.to_owned(),
                        _lock: lock,
                    });
                }
                Err(TryLockError::WouldBlock) if start.elapsed() < patience => {
                    thread::sleep(RETRY);
                }
                Err(TryLockError::WouldBlock) => return Err(OpenError::Busy),
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
    }

    pub(crate) fn current(&self) -> io::Result<Option<Vec<u8>>> {
        current(&self.path)
    }

    pub(crate) fn unfinished(&self) -> io::Result<Option<Vec<u8>>> {
        read(&self.path.join(UNFINISHED))
    }

    /// Writes a certificate that does not count until [`Folder::finish`].
    pub(crate) fn begin(&self, certificate: &[u8]) -> io::Result<()> {
        self.discard_unfinished()?;
        // `create_new` does not follow a link that someone put here in the meantime.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.path.join(UNFINISHED))?;
        file.write_all(certificate)?;
        file.sync_all()
    }

    /// Makes the unfinished certificate the current one, in one step.
    pub(crate) fn finish(&self) -> io::Result<()> {
        fs::rename(self.path.join(UNFINISHED), self.path.join(CURRENT))?;
        #[cfg(unix)]
        File::open(&self.path)?.sync_all()?;
        Ok(())
    }

    pub(crate) fn discard_unfinished(&self) -> io::Result<()> {
        remove(&self.path.join(UNFINISHED))
    }

    pub(crate) fn remove_current(&self) -> io::Result<()> {
        remove(&self.path.join(CURRENT))
    }
}

/// The current certificate, read without the lock. It is only ever replaced in one step.
pub(crate) fn current(folder: &Path) -> io::Result<Option<Vec<u8>>> {
    read(&folder.join(CURRENT))
}

/// Reads a file, or its start if it is far too large, which then fails as a certificate.
fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
