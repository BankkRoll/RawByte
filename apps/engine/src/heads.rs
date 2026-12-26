//! The newest entry of each activity record, kept outside the project.
//!
//! The entries of a record are linked, so a changed or removed one is noticed. Entries removed at
//! the end leave no gap, and only this file can tell that they existed.
//!
//! A program with the rights of the same user can write here too. The file finds a project that
//! was replaced, restored from an old copy or edited in its own folder, not a careful attacker
//! who already controls the account.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use blake3::Hash;
use rawbyte_commands::activity::{EntryHash, Head};
use rawbyte_core::Timestamp;
use serde::{Deserialize, Serialize};

use crate::files;

const MAX_FILE: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Alteration {
    /// Entry that was changed or is missing.
    pub(crate) sequence: u64,
    /// When the engine noticed it.
    pub(crate) noticed: Timestamp,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    sequence: u64,
    hash: String,
    /// Stays forever. The record goes on after the damage, and the next head would hide it.
    #[serde(default)]
    altered: Option<Alteration>,
}

#[derive(Clone, Copy, Default)]
struct State {
    head: Option<Head>,
    altered: Option<Alteration>,
}

/// The kept head of one project.
pub(crate) struct KeptHead {
    path: PathBuf,
    state: Mutex<State>,
}

impl KeptHead {
    /// Reads what was kept. A damaged file counts as nothing, because a power cut can cause it,
    /// and the error says so.
    pub(crate) fn load(path: &Path) -> (Self, io::Result<()>) {
        let (state, result) = match read(path) {
            Ok(state) => (state, Ok(())),
            Err(error) => (State::default(), Err(error)),
        };
        let kept = Self {
            path: path.to_owned(),
            state: Mutex::new(state),
        };
        (kept, result)
    }

    fn change(&self, change: impl FnOnce(&mut State)) -> io::Result<()> {
        // Held while writing, so an older head never replaces a newer one.
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut state);
        let Some(head) = state.head else {
            return Ok(());
        };
        let saved = Saved {
            sequence: head.sequence,
            hash: head.hash.to_string(),
            altered: state.altered,
        };
        files::save_quickly(&self.path, &serde_json::to_vec(&saved)?)
    }

    pub(crate) fn head(&self) -> Option<Head> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .head
    }

    pub(crate) fn altered(&self) -> Option<Alteration> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .altered
    }

    /// Keeps a new head. The memory is current even when the file could not be written.
    pub(crate) fn keep(&self, head: Head) -> io::Result<()> {
        self.change(|state| state.head = Some(head))
    }

    /// Notes damage. The first one stays, because it explains the later ones.
    pub(crate) fn mark_altered(&self, sequence: u64) -> io::Result<()> {
        self.change(|state| {
            state.altered.get_or_insert_with(|| Alteration {
                sequence,
                noticed: Timestamp::now(),
            });
        })
    }
}

fn read(path: &Path) -> io::Result<State> {
    let Some(content) = files::load(path, MAX_FILE)? else {
        return Ok(State::default());
    };
    let saved: Saved = serde_json::from_slice(&content)?;
    let hash = Hash::from_hex(saved.hash).map_err(io::Error::other)?;
    Ok(State {
        head: Some(Head {
            sequence: saved.sequence,
            hash: EntryHash::from_bytes(*hash.as_bytes()),
        }),
        altered: saved.altered,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rawbyte_commands::activity::{EntryHash, Head};

    use super::KeptHead;

    #[test]
    fn the_newest_head_and_the_first_damage_stay() {
        let folder = crate::testing::Folder::new();
        let path = folder.path().join("head");
        let (kept, result) = KeptHead::load(&path);
        result.unwrap();
        assert_eq!(kept.head(), None);
        let head = |sequence| Head {
            sequence,
            hash: EntryHash::from_bytes([7; 32]),
        };
        kept.keep(head(4)).unwrap();
        kept.mark_altered(3).unwrap();
        kept.mark_altered(2).unwrap();
        kept.keep(head(5)).unwrap();
        let (again, result) = KeptHead::load(&path);
        result.unwrap();
        assert_eq!(again.head(), Some(head(5)));
        assert_eq!(again.altered().unwrap().sequence, 3);
    }

    #[test]
    fn a_damaged_file_is_reported() {
        let folder = crate::testing::Folder::new();
        let path = folder.path().join("head");
        fs::write(&path, "").unwrap();
        let (kept, result) = KeptHead::load(&path);
        assert!(result.is_err());
        assert_eq!(kept.head(), None);
    }
}
