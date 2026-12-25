//! Keeping the stopped state across a restart.

use std::io;

/// Stores whether target traffic is stopped, once for the whole installation.
///
/// Both calls block, so they must be quick. [`StopStore::save`] returns only when the value would
/// survive a crash.
pub trait StopStore: Send + Sync {
    /// Reads the saved state. `None` means that nothing was ever saved. A damaged or unreadable
    /// value must be an error, and the gate then starts stopped.
    fn load(&self) -> io::Result<Option<bool>>;

    /// Saves the state.
    fn save(&self, stopped: bool) -> io::Result<()>;
}

/// What the gate found when it started.
#[derive(Debug)]
pub enum StartState {
    /// Traffic is allowed.
    Running,
    /// A person stopped traffic before the last exit, and it is still stopped.
    Stopped,
    /// The saved state could not be read, so traffic is stopped.
    Unreadable(io::Error),
}

impl StartState {
    pub(crate) fn read(store: &dyn StopStore) -> Self {
        match store.load() {
            Ok(Some(true)) => Self::Stopped,
            Ok(Some(false) | None) => Self::Running,
            Err(error) => Self::Unreadable(error),
        }
    }

    /// Whether traffic is allowed.
    pub const fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }
}

/// The result of pressing stop.
#[derive(Debug)]
#[must_use = "a stop that was not saved ends when the engine restarts"]
pub struct Stopped {
    /// How many connections were closed.
    pub closed: usize,
    /// Whether the state was saved. Traffic is stopped even if this failed.
    pub saved: io::Result<()>,
}
