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
//!
//! Taking a permission back never waits for the record, so it has a `completed` entry too. An entry
//! that cannot be stored is kept in memory and stored before the next one of its project.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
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
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Instant, sleep_until, timeout_at},
};

use crate::{ObjectId, Redacted, grant::deadline, lock, operation::OperationId};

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
    /// A person allowed all actions of this kind, starting with this one.
    ApprovedKind,
    /// A rule covered it that a person gave earlier.
    AllowedByRule,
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
    /// Approval that was used. For an action that a rule covered, it is the one that made the rule.
    pub approval: Option<ApprovalId>,
    /// The rule that the person gave with this approval, in the words that were shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// How it ended.
    pub result: Option<Ending>,
    /// Further entries that this one stands for, because there were too many of them.
    #[serde(skip_serializing_if = "is_zero")]
    pub not_listed: u64,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference to this function"
)]
const fn is_zero(count: &u64) -> bool {
    *count == 0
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
    /// The state before the first entry of a project.
    pub fn start(project: ProjectId) -> Self {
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
    turns: Turns,
    refusals: Refusals,
}

struct Chain {
    sink: Arc<dyn ActivitySink>,
    heads: Mutex<HashMap<ProjectId, Head>>,
    /// Entries that could not be stored. They come first as soon as the store works again.
    missed: Mutex<HashMap<ProjectId, VecDeque<Record>>>,
}

impl Recorder {
    pub(crate) fn new(sink: Arc<dyn ActivitySink>, limit: Duration) -> Self {
        Self {
            chain: Arc::new(Chain {
                sink,
                heads: Mutex::default(),
                missed: Mutex::default(),
            }),
            limit,
            turns: Turns::default(),
            refusals: Refusals::default(),
        }
    }

    /// Stores a record and waits until it is durable.
    ///
    /// The write runs on its own thread, so dropping this future cannot leave the chain half
    /// updated. After the time limit it counts as failed even if it still succeeds later. For a
    /// `started` entry, the record then shows an action that did not happen, which is the safe
    /// direction. Any other entry that fails is kept and stored later.
    pub(crate) async fn write(&self, record: Record) -> Result<(), SinkError> {
        let ends = deadline(self.limit);
        let chain = Arc::clone(&self.chain);
        let turn = if record.actor.is_person() {
            None
        } else {
            let Ok(turn) = timeout_at(ends, self.turns.next(&record)).await else {
                chain.keep(record);
                return Err(SinkError);
            };
            turn
        };
        let written = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            chain.append(record)
        });
        match timeout_at(ends, written).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) | Err(_) => Err(SinkError),
        }
    }

    /// Stores a refusal, or counts it when this caller has too many.
    pub(crate) async fn refuse(self: &Arc<Self>, record: Record) {
        let key = (record.project, record.actor.clone());
        match self.refusals.admit(record) {
            Admitted::Write(record) => {
                // Nothing happened, so the caller has nothing to learn from a failed write.
                let _ = self.write(*record).await;
            }
            Admitted::Counted => {}
            Admitted::FirstCounted(ends) => {
                let recorder = Arc::clone(self);
                tokio::spawn(async move {
                    sleep_until(ends).await;
                    for record in recorder.refusals.take(&key) {
                        let _ = recorder.write(record).await;
                    }
                });
            }
        }
    }

    /// Stores everything that is still missing. Returns whether that worked.
    pub(crate) async fn flush(&self) -> bool {
        for record in self.refusals.take_all() {
            let _ = self.write(record).await;
        }
        let chain = Arc::clone(&self.chain);
        tokio::task::spawn_blocking(move || chain.store_all_missed())
            .await
            .is_ok_and(|result| result.is_ok())
    }
}

/// Lets one entry of all callers that are not a person wait at the store at a time, and one per
/// caller wait for that. So a person waits for one entry at most, and a busy caller holds up only
/// itself.
struct Turns {
    callers: Mutex<HashMap<(ProjectId, Actor), Arc<Semaphore>>>,
    all: Arc<Semaphore>,
}

impl Default for Turns {
    fn default() -> Self {
        Self {
            callers: Mutex::default(),
            all: Arc::new(Semaphore::new(1)),
        }
    }
}

type Turn = (OwnedSemaphorePermit, OwnedSemaphorePermit);

impl Turns {
    async fn next(&self, record: &Record) -> Option<Turn> {
        let own = {
            let mut callers = lock(&self.callers);
            callers.retain(|_, turns| Arc::strong_count(turns) > 1);
            let turns = callers
                .entry((record.project, record.actor.clone()))
                .or_insert_with(|| Arc::new(Semaphore::new(1)));
            Arc::clone(turns)
        };
        let own = own.acquire_owned().await.ok()?;
        let all = Arc::clone(&self.all).acquire_owned().await.ok()?;
        Some((own, all))
    }
}

/// Refusals that one caller gets entries for within [`REFUSAL_WINDOW`].
const MAX_REFUSALS: usize = 30;

const REFUSAL_WINDOW: Duration = Duration::from_mins(1);

/// Entries of one project that wait for the store, for the person and for everybody else.
const MAX_MISSED: usize = 1000;

/// Counts refusals, so that a caller cannot fill the disk with them.
///
/// The first of equal refusals gets an entry at once. The others are counted, and the last one gets
/// an entry with their number when the time is over. A caller with too many different ones gets one
/// such entry for all the rest.
#[derive(Default)]
struct Refusals(Mutex<HashMap<(ProjectId, Actor), Recent>>);

struct Recent {
    ends: Instant,
    /// Refusals with an entry, by content, and the last equal one after it.
    listed: HashMap<blake3::Hash, Option<Record>>,
    rest: Option<Record>,
}

enum Admitted {
    Write(Box<Record>),
    Counted,
    /// Counted, and somebody has to store the count at this time.
    FirstCounted(Instant),
}

impl Recent {
    fn is_waiting(&self) -> bool {
        self.rest.is_some() || self.listed.values().any(Option::is_some)
    }

    fn into_records(self) -> impl Iterator<Item = Record> {
        self.listed.into_values().chain([self.rest]).flatten()
    }
}

impl Refusals {
    fn admit(&self, record: Record) -> Admitted {
        if record.actor.is_person() {
            return Admitted::Write(Box::new(record));
        }
        let mut callers = lock(&self.0);
        let now = Instant::now();
        // One with a count stays until its count is stored.
        callers.retain(|_, recent| recent.ends > now || recent.is_waiting());
        let recent = callers
            .entry((record.project, record.actor.clone()))
            .or_insert_with(|| Recent {
                ends: deadline(REFUSAL_WINDOW),
                listed: HashMap::new(),
                rest: None,
            });
        let was_waiting = recent.is_waiting();
        let content = (
            record.command,
            record.effect,
            &record.targets,
            record.target_count,
            &record.result,
        );
        let content = blake3::hash(&serde_json::to_vec(&content).unwrap_or_default());
        let is_full = recent.listed.len() >= MAX_REFUSALS;
        let last = match recent.listed.get_mut(&content) {
            Some(last) => last,
            None if is_full => &mut recent.rest,
            None => {
                recent.listed.insert(content, None);
                return Admitted::Write(Box::new(record));
            }
        };
        let not_listed = last
            .as_ref()
            .map_or(0, |last| last.not_listed.saturating_add(1));
        *last = Some(Record {
            not_listed,
            ..record
        });
        if was_waiting {
            Admitted::Counted
        } else {
            Admitted::FirstCounted(recent.ends)
        }
    }

    fn take(&self, key: &(ProjectId, Actor)) -> Vec<Record> {
        let recent = lock(&self.0).remove(key);
        recent.into_iter().flat_map(Recent::into_records).collect()
    }

    fn take_all(&self) -> Vec<Record> {
        let all = std::mem::take(&mut *lock(&self.0));
        all.into_values().flat_map(Recent::into_records).collect()
    }
}

impl Chain {
    /// Stores what was missed, then the record.
    fn append(&self, record: Record) -> Result<(), SinkError> {
        // Held while storing on purpose: the next entry needs this one's hash.
        let mut heads = lock(&self.heads);
        let stored = self
            .store_missed(&mut heads, record.project)
            .and_then(|()| self.store(&mut heads, &record));
        if stored.is_err() {
            self.keep(record);
        }
        stored
    }

    /// Keeps an entry for later. A `started` one is dropped, because its action does not happen.
    fn keep(&self, record: Record) {
        if record.phase == Phase::Started {
            return;
        }
        let mut missed = lock(&self.missed);
        let waiting = missed.entry(record.project).or_default();
        let by_person = record.actor.is_person();
        let mut same_kind = waiting
            .iter_mut()
            .filter(|other| other.actor.is_person() == by_person);
        if let Some(last) = same_kind.nth(MAX_MISSED.saturating_sub(1)) {
            let more = record.not_listed.saturating_add(1);
            last.not_listed = last.not_listed.saturating_add(more);
        } else {
            waiting.push_back(record);
        }
    }

    fn store_missed(
        &self,
        heads: &mut HashMap<ProjectId, Head>,
        project: ProjectId,
    ) -> Result<(), SinkError> {
        loop {
            let next = lock(&self.missed)
                .get_mut(&project)
                .and_then(VecDeque::pop_front);
            let Some(record) = next else {
                lock(&self.missed).retain(|_, waiting| !waiting.is_empty());
                return Ok(());
            };
            if let Err(error) = self.store(heads, &record) {
                lock(&self.missed)
                    .entry(project)
                    .or_default()
                    .push_front(record);
                return Err(error);
            }
        }
    }

    fn store_all_missed(&self) -> Result<(), SinkError> {
        let projects: Vec<_> = lock(&self.missed).keys().copied().collect();
        let mut heads = lock(&self.heads);
        projects
            .into_iter()
            .try_for_each(|project| self.store_missed(&mut heads, project))
    }

    fn store(
        &self,
        heads: &mut HashMap<ProjectId, Head>,
        record: &Record,
    ) -> Result<(), SinkError> {
        let body = serde_json::to_string(record).map_err(|_| SinkError)?;
        let project = record.project;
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
