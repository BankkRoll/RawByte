//! The activity record: who did what, when, with whose permission, and how it ended.
//!
//! Entries form one chain per project. Each entry's hash covers its number, its text and the hash
//! before it, so [`Verifier`] notices an entry that was edited, removed, moved or copied from
//! another project.
//!
//! IMPORTANT: a chain cannot show on its own that its last entries are missing, or that someone
//! who can write to the project file rebuilt all of it. Both need the newest [`Head`] from a place
//! that person cannot write, such as the system keychain. Pass it to [`Verifier::new`].
//!
//! For commands that send, reveal or destroy, a `started` entry is stored before the action and a
//! `finished` entry after it. A `started` entry without the second one means that the engine
//! stopped in between. Other commands have one `completed` entry, and refused ones a `refused`
//! entry.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
    time::Duration,
};

use blake3::Hasher;
use rawbyte_core::{
    Actor, ErrorCode, PermissionClass, Risk, SentState, Timestamp,
    id::{ActionId, ApprovalId, IdentityId, ProjectId, RunId},
};
use serde::Serialize;
use serde_json::Value;
use thiserror::Error;

use crate::{ObjectId, Redacted, lock, operation::OperationId};

const START: &str = "Rawbyte 2026 activity start v1";
const ENTRY: &str = "Rawbyte 2026 activity entry v1";

/// Which part of an action an entry describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// The action is about to happen.
    Started,
    /// An action with a `started` entry ended.
    Finished,
    /// A read or local change ended. It has no `started` entry.
    Completed,
    /// The action was not allowed and did not happen.
    Refused,
}

/// What allowed or refused the action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The decision table allowed it.
    Allowed,
    /// The approved plan for the run covered it.
    AllowedByPlan,
    /// A person allowed it once.
    ApprovedOnce,
    /// A person allowed this exact action for the run.
    ApprovedForRun,
    /// It was refused.
    Refused,
}

/// How an action ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Ending {
    /// It worked.
    Ok {
        /// The command's own summary.
        summary: Redacted,
        /// Objects that it created or changed.
        objects: Vec<ObjectId>,
    },
    /// It failed.
    Error {
        /// Stable error code.
        code: ErrorCode,
        /// Whether anything reached a target.
        sent: SentState,
        /// Plain reason.
        reason: Redacted,
    },
}

/// The content of an entry. Free text can only be [`Redacted`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Record {
    /// Which part of the action this describes.
    pub phase: Phase,
    /// The action. A `started` and `finished` entry share it.
    pub action: ActionId,
    /// When the entry was made.
    pub time: Timestamp,
    /// Who acted. Names of scripts and packs have secrets removed.
    pub actor: Actor,
    /// Project it happened in.
    pub project: ProjectId,
    /// Run it belongs to.
    pub run: Option<RunId>,
    /// Job that did it.
    pub job: RunId,
    /// Name the caller gave to the attempt.
    pub operation: Option<OperationId>,
    /// Command name.
    pub command: &'static str,
    /// What the command can affect.
    pub class: PermissionClass,
    /// Risk of the action.
    pub risk: Risk,
    /// What the action does. Missing when it was refused before the command described it.
    pub effect: Option<&'static str>,
    /// First targets of the action.
    pub targets: Vec<Redacted>,
    /// Number of all targets.
    pub target_count: usize,
    /// Identity whose session was used.
    pub identity: Option<IdentityId>,
    /// The command's own description of the action.
    pub summary: Redacted,
    /// What allowed or refused it.
    pub decision: Verdict,
    /// Approval that was used.
    pub approval: Option<ApprovalId>,
    /// How it ended.
    pub result: Option<Ending>,
}

/// A 32-byte hash that prints as hexadecimal.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntryHash([u8; 32]);

impl EntryHash {
    /// Restores a stored hash.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The bytes to store.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Display for EntryHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl std::fmt::Debug for EntryHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}

/// The end of a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Number of the last entry.
    pub sequence: u64,
    /// Hash of the last entry.
    pub hash: EntryHash,
}

impl Head {
    fn start(project: ProjectId) -> Self {
        let mut hasher = Hasher::new_derive_key(START);
        hasher.update(project.to_string().as_bytes());
        Self {
            sequence: 0,
            hash: EntryHash(*hasher.finalize().as_bytes()),
        }
    }
}

/// One stored entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Project the chain belongs to.
    pub project: ProjectId,
    /// Position in the chain. It starts at 1 and has no gaps.
    pub sequence: u64,
    /// Action, for searching. The same value is in the body.
    pub action: ActionId,
    /// Time, for searching. The same value is in the body.
    pub time: Timestamp,
    /// Command name, for searching. The same value is in the body.
    pub command: String,
    /// The [`Record`] as JSON. Store this exact text, because the hash covers its bytes.
    pub body: String,
    /// Hash of the entry before, or the project's start value for the first one.
    pub previous: EntryHash,
    /// Hash of this entry.
    pub hash: EntryHash,
}

impl Entry {
    fn compute_hash(
        project: ProjectId,
        sequence: u64,
        previous: &EntryHash,
        body: &str,
    ) -> EntryHash {
        let mut hasher = Hasher::new_derive_key(ENTRY);
        // The first three parts have a fixed length and only the last one varies, so no two entries
        // give the same input.
        hasher.update(project.to_string().as_bytes());
        hasher.update(&sequence.to_le_bytes());
        hasher.update(&previous.0);
        hasher.update(body.as_bytes());
        EntryHash(*hasher.finalize().as_bytes())
    }

    /// Reads the phase, or returns `None` when a search column differs from the body.
    fn checked_phase(&self) -> Option<Phase> {
        let body: Value = serde_json::from_str(&self.body).ok()?;
        let same = body.get("action")?.as_str()? == self.action.to_string()
            && body.get("time")?.as_i64()? == self.time.as_millis()
            && body.get("command")?.as_str()? == self.command;
        if !same {
            return None;
        }
        match body.get("phase")?.as_str()? {
            "started" => Some(Phase::Started),
            "finished" => Some(Phase::Finished),
            "completed" => Some(Phase::Completed),
            "refused" => Some(Phase::Refused),
            _ => None,
        }
    }
}

/// The store could not keep an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("the activity record could not be stored")]
pub struct SinkError;

/// Keeps entries. The store implements it.
pub trait ActivitySink: Send + Sync {
    /// The last stored entry of a project, or `None` when there is none.
    fn head(&self, project: ProjectId) -> Result<Option<Head>, SinkError>;

    /// Stores an entry so that it survives a crash, and only then returns.
    ///
    /// It runs on a thread that may block, one call at a time. It must refuse an entry whose
    /// sequence already exists.
    fn append(&self, entry: &Entry) -> Result<(), SinkError>;
}

/// Adds entries to the chains in order.
pub(crate) struct Recorder {
    chain: Arc<Chain>,
    limit: Duration,
}

struct Chain {
    sink: Arc<dyn ActivitySink>,
    heads: Mutex<HashMap<ProjectId, Head>>,
}

impl Recorder {
    pub(crate) fn new(sink: Arc<dyn ActivitySink>, limit: Duration) -> Self {
        Self {
            chain: Arc::new(Chain {
                sink,
                heads: Mutex::default(),
            }),
            limit,
        }
    }

    /// Stores a record and waits until it is durable.
    ///
    /// The write runs on its own thread, so dropping this future cannot leave the chain half
    /// updated. After the time limit it counts as failed even if it still succeeds later. The
    /// record then shows an action that did not happen, which is the safe direction.
    pub(crate) async fn write(&self, record: Record) -> Result<(), SinkError> {
        let chain = Arc::clone(&self.chain);
        let written = tokio::task::spawn_blocking(move || chain.append(&record));
        match tokio::time::timeout(self.limit, written).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) | Err(_) => Err(SinkError),
        }
    }
}

impl Chain {
    fn append(&self, record: &Record) -> Result<(), SinkError> {
        let body = serde_json::to_string(record).map_err(|_| SinkError)?;
        let project = record.project;
        // Held while storing on purpose: the next entry needs this one's hash.
        let mut heads = lock(&self.heads);
        // Taken out first, so after any failure or panic the next call asks the store what it has.
        let head = match heads.remove(&project) {
            Some(head) => head,
            None => self
                .sink
                .head(project)?
                .unwrap_or_else(|| Head::start(project)),
        };
        let sequence = head.sequence.checked_add(1).ok_or(SinkError)?;
        let hash = Entry::compute_hash(project, sequence, &head.hash, &body);
        self.sink.append(&Entry {
            project,
            sequence,
            action: record.action,
            time: record.time,
            command: record.command.to_owned(),
            body,
            previous: head.hash,
            hash,
        })?;
        heads.insert(project, Head { sequence, hash });
        Ok(())
    }
}

/// Damage found in a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ChainError {
    /// An entry is missing, repeated or out of order.
    #[error("expected entry {expected} but found {found}")]
    Gap {
        /// Number that should come next.
        expected: u64,
        /// Number that came.
        found: u64,
    },
    /// The text or search columns of an entry were changed.
    #[error("entry {sequence} was changed")]
    Altered {
        /// Position of the entry.
        sequence: u64,
    },
    /// An entry does not continue the one before it.
    #[error("entry {sequence} does not follow the entry before it")]
    Unlinked {
        /// Position of the entry.
        sequence: u64,
    },
    /// Entries at the end are missing, or the whole chain was replaced.
    #[error("the record does not contain entry {sequence} as it was last seen")]
    MissingHead {
        /// Position of the trusted entry.
        sequence: u64,
    },
}

/// What a complete chain contains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    /// End of the chain. Keep it in a trusted place for the next check.
    pub head: Head,
    /// Actions that started and have no result, because the engine stopped before they ended.
    pub unfinished: BTreeSet<ActionId>,
}

/// Checks a chain entry by entry, so a long record never has to fit in memory.
pub struct Verifier {
    project: ProjectId,
    head: Head,
    trusted: Option<Head>,
    unfinished: BTreeSet<ActionId>,
}

impl Verifier {
    /// Starts at the first entry of a project.
    ///
    /// `trusted` is the newest head that was kept outside the project. Without it, missing entries
    /// at the end go unnoticed.
    pub fn new(project: ProjectId, trusted: Option<Head>) -> Self {
        Self {
            project,
            head: Head::start(project),
            trusted,
            unfinished: BTreeSet::new(),
        }
    }

    /// Checks the next entry.
    pub fn push(&mut self, entry: &Entry) -> Result<(), ChainError> {
        let sequence = entry.sequence;
        let expected = self.head.sequence.saturating_add(1);
        if sequence != expected {
            return Err(ChainError::Gap {
                expected,
                found: sequence,
            });
        }
        if entry.previous != self.head.hash {
            return Err(ChainError::Unlinked { sequence });
        }
        let hash = Entry::compute_hash(self.project, sequence, &entry.previous, &entry.body);
        if hash != entry.hash || entry.project != self.project {
            return Err(ChainError::Altered { sequence });
        }
        if self
            .trusted
            .is_some_and(|trusted| trusted.sequence == sequence && trusted.hash != hash)
        {
            return Err(ChainError::MissingHead { sequence });
        }
        match entry.checked_phase() {
            Some(Phase::Started) => {
                self.unfinished.insert(entry.action);
            }
            Some(Phase::Finished) => {
                self.unfinished.remove(&entry.action);
            }
            Some(Phase::Completed | Phase::Refused) => {}
            None => return Err(ChainError::Altered { sequence }),
        }
        self.head = Head { sequence, hash };
        Ok(())
    }

    /// Ends the check after the last entry.
    pub fn finish(self) -> Result<Verified, ChainError> {
        match self.trusted {
            Some(trusted) if trusted.sequence > self.head.sequence => {
                Err(ChainError::MissingHead {
                    sequence: trusted.sequence,
                })
            }
            _ => Ok(Verified {
                head: self.head,
                unfinished: self.unfinished,
            }),
        }
    }
}

#[cfg(test)]
mod tests;
