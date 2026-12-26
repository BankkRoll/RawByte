//! An open project together with its activity record.

use std::{
    path::Path,
    sync::{Arc, Mutex, PoisonError, RwLock},
};

use blake3::Hasher;
use rawbyte_commands::activity::{
    ActivitySink, ChainError, Entry, EntryHash, Head, SinkError, Verifier,
};
use rawbyte_core::id::ProjectId;
use rawbyte_store::{ActivityEntry, Project, StoreError};
use tokio_util::sync::CancellationToken;

use crate::{
    heads::{Alteration, KeptHead},
    log::Log,
    storage::{Storage, StorageError},
};

/// Entries checked at a time.
const PAGE: u32 = 500;

/// What is known about the activity record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordState {
    /// The full check still runs.
    Checking,
    /// Every entry is there and unchanged.
    Intact,
    /// Entries were changed or removed, now or at an earlier start.
    Altered(Alteration),
    /// The record could not be read to its end.
    Unreadable,
}

/// A project that is open in this engine.
pub(crate) struct OpenProject {
    pub(crate) storage: Storage,
    name: Mutex<String>,
    kept: KeptHead,
    /// Last stored entry. The command layer asks for it before the first entry and after a
    /// failure.
    last: Mutex<Option<Head>>,
    checked: Mutex<RecordState>,
    /// The part of a file to import that has arrived. Only memory holds it, so it cannot outlast
    /// the open project.
    pub(crate) to_import: Mutex<Vec<u8>>,
    /// Cancelled when the project closes. New calls are refused from then on.
    pub(crate) closing: CancellationToken,
}

impl OpenProject {
    /// Opens a project and compares its record with the head that was kept outside it. It blocks.
    pub(crate) fn open(
        open: impl FnOnce() -> Result<Project, StoreError> + Send + 'static,
        heads: &Path,
        log: &Arc<Log>,
    ) -> Result<Self, StorageError> {
        let storage = Storage::start(open, Arc::clone(log))?;
        let id = storage.id();
        let (kept, loaded) = KeptHead::load(&heads.join(id.to_string()));
        if let Err(error) = loaded {
            log.write("a kept activity head cannot be read", &error);
        }
        let expected = kept.head();
        let (name, last, found) = storage.write_blocking(move |project, reader| {
            let last = reader.activity_head(id)?;
            // Loading the one entry finds a shortened or replaced record at once, whatever its
            // length.
            let found = match expected {
                Some(head) => reader
                    .activity(id, head.sequence.saturating_sub(1), 1)?
                    .pop(),
                None => None,
            };
            Ok((project.name().to_owned(), last, found))
        })?;
        if let Some(head) = expected {
            let is_there = found.is_some_and(|entry| {
                entry.sequence == head.sequence && entry.hash == *head.hash.as_bytes()
            });
            if !is_there {
                note(log, kept.mark_altered(head.sequence));
            }
        }
        Ok(Self {
            storage,
            name: Mutex::new(name),
            kept,
            last: Mutex::new(last.map(|(sequence, hash)| Head {
                sequence,
                hash: EntryHash::from_bytes(hash),
            })),
            checked: Mutex::new(RecordState::Checking),
            to_import: Mutex::default(),
            closing: CancellationToken::new(),
        })
    }

    pub(crate) const fn id(&self) -> ProjectId {
        self.storage.id()
    }

    pub(crate) fn name(&self) -> String {
        self.name
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn set_name(&self, name: &str) {
        name.clone_into(&mut self.name.lock().unwrap_or_else(PoisonError::into_inner));
    }

    pub(crate) fn state(&self) -> RecordState {
        match self.kept.altered() {
            Some(altered) => RecordState::Altered(altered),
            None => *self.checked.lock().unwrap_or_else(PoisonError::into_inner),
        }
    }

    fn append(&self, entry: &Entry, log: &Log) -> Result<(), StorageError> {
        let stored = to_stored(entry);
        let written = self
            .storage
            .write_blocking(move |project, _| project.append_activity(&stored));
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = written {
            // It may be in the file after all, so the next entry must start from what is there.
            let id = self.id();
            if let Ok(head) = self
                .storage
                .write_blocking(move |_, reader| reader.activity_head(id))
            {
                *last = head.map(|(sequence, hash)| Head {
                    sequence,
                    hash: EntryHash::from_bytes(hash),
                });
            }
            return Err(error);
        }
        let head = Head {
            sequence: entry.sequence,
            hash: entry.hash,
        };
        *last = Some(head);
        drop(last);
        // The entry is safe. An older kept head still finds everything before it.
        note(log, self.kept.keep(head));
        Ok(())
    }

    /// Checks every entry in the background. It gives way to other readers after each page.
    pub(crate) async fn verify(self: Arc<Self>, log: Arc<Log>) {
        let id = self.id();
        let mut verifier = Verifier::new(id, self.kept.head());
        let mut after = 0;
        let state = loop {
            if self.closing.is_cancelled() {
                return;
            }
            let page = match self
                .storage
                .read(move |reader| reader.activity(id, after, PAGE))
                .await
            {
                Ok(page) => page,
                Err(error) => {
                    log.write("the activity record cannot be read", &error);
                    break RecordState::Unreadable;
                }
            };
            let Some(last) = page.last() else {
                break match verifier.finish() {
                    Ok(_) => RecordState::Intact,
                    Err(error) => self.damaged(error, &log),
                };
            };
            after = last.sequence;
            if let Err(error) = page
                .iter()
                .try_for_each(|entry| verifier.push(&from_stored(entry)))
            {
                break self.damaged(error, &log);
            }
        };
        *self.checked.lock().unwrap_or_else(PoisonError::into_inner) = state;
    }

    fn damaged(&self, error: ChainError, log: &Log) -> RecordState {
        log.write("the activity record was altered", &error);
        let sequence = match error {
            ChainError::Gap { expected, .. } => expected,
            ChainError::Altered { sequence }
            | ChainError::Unlinked { sequence }
            | ChainError::MissingHead { sequence } => sequence,
        };
        if self.kept.head().is_none() {
            // Nothing was kept yet, so there is no file to write the note into. Keep both.
            let last = *self.last.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(last) = last {
                note(log, self.kept.keep(last));
            }
        }
        note(log, self.kept.mark_altered(sequence));
        self.state()
    }
}

fn note(log: &Log, kept: std::io::Result<()>) {
    if let Err(error) = kept {
        log.write("the activity head cannot be kept", &error);
    }
}

/// The value that the first entry of a chain continues.
///
/// The command layer links the first entry to a value that names its project, and the store
/// expects zeros there. The store's file therefore holds zeros, and reading puts the value back,
/// so the check still covers it.
fn start(project: ProjectId) -> EntryHash {
    let mut hasher = Hasher::new_derive_key("Rawbyte 2026 activity start v1");
    hasher.update(project.to_string().as_bytes());
    EntryHash::from_bytes(*hasher.finalize().as_bytes())
}

fn to_stored(entry: &Entry) -> ActivityEntry {
    let is_first = entry.sequence == 1 && entry.previous == start(entry.project);
    ActivityEntry {
        project: entry.project,
        sequence: entry.sequence,
        action: entry.action,
        time: entry.time,
        command: entry.command.clone(),
        body: entry.body.clone(),
        previous: if is_first {
            [0; 32]
        } else {
            *entry.previous.as_bytes()
        },
        hash: *entry.hash.as_bytes(),
    }
}

fn from_stored(entry: &ActivityEntry) -> Entry {
    let previous = if entry.sequence == 1 && entry.previous == [0; 32] {
        start(entry.project)
    } else {
        EntryHash::from_bytes(entry.previous)
    };
    Entry {
        project: entry.project,
        sequence: entry.sequence,
        action: entry.action,
        time: entry.time,
        command: entry.command.clone(),
        body: entry.body.clone(),
        previous,
        hash: EntryHash::from_bytes(entry.hash),
    }
}

/// The project that is open, if any.
pub(crate) type Slot = Arc<RwLock<Option<Arc<OpenProject>>>>;

/// Sends each entry to the record of its project. Actions on the engine itself and on the list of
/// projects go to the record of the installation.
pub(crate) struct ActivityFiles {
    pub(crate) installation: Arc<OpenProject>,
    pub(crate) open: Slot,
    pub(crate) log: Arc<Log>,
}

impl ActivityFiles {
    fn find(&self, project: ProjectId) -> Result<Arc<OpenProject>, SinkError> {
        if project == self.installation.id() {
            return Ok(Arc::clone(&self.installation));
        }
        self.open
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|open| open.id() == project)
            .cloned()
            .ok_or(SinkError)
    }
}

impl ActivitySink for ActivityFiles {
    fn head(&self, project: ProjectId) -> Result<Option<Head>, SinkError> {
        let open = self.find(project)?;
        let last = *open.last.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(last)
    }

    fn append(&self, entry: &Entry) -> Result<(), SinkError> {
        self.find(entry.project)?
            .append(entry, &self.log)
            .map_err(|error| {
                self.log.write("an activity entry was not stored", &error);
                SinkError
            })
    }
}
