//! One engine per user and data folder.

use std::{
    fs::{File, TryLockError},
    io,
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};

use crate::files;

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
            .open(folder.join("engine.lock"))?;
        let address = folder.join("address");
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
            if let Some(content) = files::load(&address, MAX_ADDRESS)?
                && let Ok(address) = String::from_utf8(content)
                && !address.is_empty()
            {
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
        let folder = tempfile::tempdir().unwrap();
        let soon = Duration::from_millis(200);
        let Claim::Ours(first) = Instance::claim(folder.path()).unwrap() else {
            panic!("nobody else runs");
        };
        assert!(Instance::claim_within(folder.path(), soon).is_err());
        first.publish("somewhere").unwrap();
        let second = Instance::claim_within(folder.path(), soon).unwrap();
        assert!(matches!(second, Claim::Running(address) if address == "somewhere"));
        drop(first);
        // The old address does not count once nobody holds the lock.
        assert!(matches!(
            Instance::claim_within(folder.path(), soon).unwrap(),
            Claim::Ours(_)
        ));
    }
}
