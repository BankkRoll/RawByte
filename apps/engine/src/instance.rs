//! One engine per user and data folder.

use std::{
    fs::{File, TryLockError},
    io,
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};

use crate::files;

const LOCK: &str = "engine.lock";
const ADDRESS: &str = "address";
const MAX_ADDRESS: u64 = 1024;

/// How long a second engine waits for the first one, which may be starting or closing.
const WAIT: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_millis(50);

/// The right to be the engine. The system releases it when the process ends in any way.
pub(crate) struct Instance {
    _lock: File,
    address: PathBuf,
}

pub(crate) enum Claim {
    /// This process is the engine.
    Ours(Instance),
    /// Another engine runs and listens here.
    Running(String),
}

impl Instance {
    /// Becomes the engine, or finds the one that runs. It may block for a while.
    pub(crate) fn claim(folder: &Path) -> io::Result<Claim> {
        Self::claim_within(folder, WAIT)
    }

    fn claim_within(folder: &Path, limit: Duration) -> io::Result<Claim> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(LOCK))?;
        let address = folder.join(ADDRESS);
        let start = Instant::now();
        loop {
            match lock.try_lock() {
                Ok(()) => {
                    // An address left by a crash leads nowhere.
                    files::remove(&address)?;
                    return Ok(Claim::Ours(Self {
                        _lock: lock,
                        address,
                    }));
                }
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(error)) => return Err(error),
            }
            // The file appears once the other engine accepts connections, and disappears when it
            // begins to close.
            if let Some(address) = Self::address(folder)? {
                return Ok(Claim::Running(address));
            }
            if start.elapsed() >= limit {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "another engine is starting or closing and does not finish",
                ));
            }
            sleep(PAUSE);
        }
    }

    /// Whether an engine holds the folder. Nothing is created, also when there is no folder.
    pub(crate) fn is_claimed(folder: &Path) -> io::Result<bool> {
        let lock = match File::options().write(true).open(folder.join(LOCK)) {
            Ok(lock) => lock,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        match lock.try_lock() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// Where the engine of this folder listens. `None` while it starts or closes.
    pub(crate) fn address(folder: &Path) -> io::Result<Option<String>> {
        let content = files::load(&folder.join(ADDRESS), MAX_ADDRESS)?;
        Ok(content
            .and_then(|content| String::from_utf8(content).ok())
            .filter(|address| !address.is_empty()))
    }

    /// Lets other processes find this engine. The address is not a secret.
    pub(crate) fn publish(&self, address: &str) -> io::Result<()> {
        files::save(&self.address, address.as_bytes())
    }

    /// Hides this engine before it closes.
    pub(crate) fn withdraw(&self) -> io::Result<()> {
        files::remove(&self.address)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Claim, Instance};

    #[test]
    fn only_one_claim_holds() {
        let folder = crate::testing::Folder::new();
        let soon = Duration::from_millis(200);
        let Claim::Ours(first) = Instance::claim(folder.path()).unwrap() else {
            panic!("nobody else runs");
        };
        assert!(Instance::is_claimed(folder.path()).unwrap());
        assert_eq!(Instance::address(folder.path()).unwrap(), None);
        assert!(Instance::claim_within(folder.path(), soon).is_err());
        first.publish("somewhere").unwrap();
        let second = Instance::claim_within(folder.path(), soon).unwrap();
        assert!(matches!(second, Claim::Running(address) if address == "somewhere"));
        drop(first);
        assert!(!Instance::is_claimed(folder.path()).unwrap());
        let missing = folder.path().join("missing");
        assert!(!Instance::is_claimed(&missing).unwrap());
        assert!(!missing.exists());
        // The old address does not count once nobody holds the lock.
        assert!(matches!(
            Instance::claim_within(folder.path(), soon).unwrap(),
            Claim::Ours(_)
        ));
    }
}
