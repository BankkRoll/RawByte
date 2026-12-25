//! Snapshots: the state of a project at one moment.
//!
//! A snapshot copies only the database. Bodies never change and are shared, and the cleanup of
//! body files keeps everything that a snapshot refers to.

use std::{fmt, path::PathBuf, str::FromStr};

use rawbyte_core::{Actor, Timestamp};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{
    activity,
    bodies::Bodies,
    database::{self, Access},
    disk::{self, Kind},
    error::{Result, StoreError},
    exchange::{RecordedActor, actor_text, check_text, read_actor},
    migrate,
    place::expect,
    project::{Project, Reader},
};

/// Largest description file that is read.
const MAX_INFO_BYTES: u64 = 256 * 1024;

/// How many activity entries are copied at once.
const ENTRIES_TOGETHER: u32 = 1000;

/// Names a snapshot within its project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotId(i64);

impl fmt::Display for SnapshotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for SnapshotId {
    type Err = StoreError;

    fn from_str(text: &str) -> Result<Self> {
        text.parse()
            .ok()
            .map(Self)
            .filter(|id| id.0 > 0 && id.to_string() == text)
            .ok_or_else(|| StoreError::NotFound("this snapshot".into()))
    }
}

/// A stored snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// Names it for [`Project::restore_snapshot`].
    pub id: SnapshotId,
    /// When it was made.
    pub created: Timestamp,
    /// Who made it. `None` when the description is lost.
    pub actor: Option<RecordedActor>,
    /// Why it was made.
    pub label: String,
}

#[derive(Serialize, Deserialize)]
struct Info {
    label: String,
    actor: String,
}

fn database_path(bodies: &Bodies, id: SnapshotId) -> PathBuf {
    bodies.layout().snapshots().join(format!("{id}.db"))
}

fn info_path(bodies: &Bodies, id: SnapshotId) -> PathBuf {
    bodies.layout().snapshots().join(format!("{id}.json"))
}

fn make(connection: &Connection, bodies: &Bodies, label: &str, actor: &Actor) -> Result<Snapshot> {
    check_text("the label", label)?;
    let actor = actor_text(actor)?;
    let disk = &**bodies.disk();
    // Bodies that only the snapshot will refer to must survive until it is complete.
    let _hold = bodies.hold();
    let mut id = SnapshotId(Timestamp::now().as_millis().max(1));
    while disk
        .kind(&database_path(bodies, id))
        .map_err(StoreError::io("inspect", database_path(bodies, id)))?
        .is_some()
    {
        id.0 = id.0.saturating_add(1);
    }
    let info = serde_json::to_vec(&Info {
        label: label.to_owned(),
        actor: actor.clone(),
    })
    .map_err(|error| StoreError::Damaged(format!("cannot describe the snapshot: {error}")))?;
    let info_file = info_path(bodies, id);
    let temporary = bodies.layout().temporary().join(format!("{id}.json"));
    disk::replace(disk, &temporary, &info_file, &info)?;
    if let Err(error) = migrate::copy(
        connection,
        bodies.layout(),
        disk,
        &database_path(bodies, id),
    ) {
        let _ = disk.remove_file(&info_file);
        return Err(error);
    }
    Ok(Snapshot {
        id,
        created: Timestamp::from_millis(id.0),
        actor: Some(read_actor(&actor)?),
        label: label.to_owned(),
    })
}

fn list(bodies: &Bodies) -> Result<Vec<Snapshot>> {
    let disk = &**bodies.disk();
    let folder = bodies.layout().snapshots();
    let mut found = Vec::new();
    for name in disk
        .list(&folder)
        .map_err(StoreError::io("list", &folder))?
    {
        let Some(id) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".db"))
            .and_then(|name| name.parse::<SnapshotId>().ok())
        else {
            continue;
        };
        expect(disk, &database_path(bodies, id), |kind| {
            matches!(kind, Kind::File { .. })
        })?;
        let info = read_info(bodies, id)?;
        found.push(Snapshot {
            id,
            created: Timestamp::from_millis(id.0),
            actor: info.as_ref().and_then(|info| read_actor(&info.actor).ok()),
            label: info.map_or_default(|info| info.label),
        });
    }
    found.sort_by_key(|snapshot| snapshot.id);
    Ok(found)
}

/// Reads the description. A lost or damaged one only costs the label.
fn read_info(bodies: &Bodies, id: SnapshotId) -> Result<Option<Info>> {
    let disk = &**bodies.disk();
    let path = info_path(bodies, id);
    if !expect(disk, &path, |kind| matches!(kind, Kind::File { .. }))? {
        return Ok(None);
    }
    let text = disk::read_small(disk, &path, "the snapshot description", MAX_INFO_BYTES)?;
    Ok(serde_json::from_slice(&text).ok())
}

impl Reader {
    /// Makes a snapshot. It can run on another thread while the project keeps capturing.
    pub fn snapshot(&self, label: &str, actor: &Actor) -> Result<Snapshot> {
        make(&self.connection, &self.bodies, label, actor)
    }

    /// Every snapshot, oldest first.
    pub fn snapshots(&self) -> Result<Vec<Snapshot>> {
        list(&self.bodies)
    }
}

impl Project {
    /// Makes a snapshot. See [`Reader::snapshot`] for doing so without blocking capture.
    pub fn snapshot(&self, label: &str, actor: &Actor) -> Result<Snapshot> {
        make(&self.connection, &self.bodies, label, actor)
    }

    /// Removes a snapshot. Bodies that only it used are freed by the next cleanup.
    pub fn remove_snapshot(&mut self, id: SnapshotId) -> Result<()> {
        let disk = &**self.bodies.disk();
        let path = database_path(&self.bodies, id);
        if !expect(disk, &path, |kind| matches!(kind, Kind::File { .. }))? {
            return Err(StoreError::NotFound(format!("snapshot {id}")));
        }
        disk.remove_file(&path)
            .map_err(StoreError::io("remove", &path))?;
        // Without its database the description means nothing, so a leftover does no harm.
        let _ = disk.remove_file(&info_path(&self.bodies, id));
        Ok(())
    }

    /// Puts the project back to a snapshot.
    ///
    /// The current state is kept as a new snapshot first. The activity record is never rolled
    /// back: entries made after the snapshot stay.
    ///
    /// Fails with [`StoreError::Busy`] while a [`Reader`], [`Bodies`] or message writer exists.
    /// After a failure the project is closed and unchanged, and can be opened again.
    pub fn restore_snapshot(self, id: SnapshotId, actor: &Actor) -> Result<Self> {
        if !self.bodies.is_only_user() {
            return Err(StoreError::Busy);
        }
        let source = database_path(&self.bodies, id);
        let disk = &**self.bodies.disk();
        if !expect(disk, &source, |kind| matches!(kind, Kind::File { .. }))? {
            return Err(StoreError::NotFound(format!("snapshot {id}")));
        }
        self.snapshot("Before a snapshot was restored", actor)?;
        let prepared = self.bodies.layout().temporary().join("snapshot.db");
        disk::copy_file(disk, &source, &prepared)?;
        let mut restored = database::open(&prepared, Access::Write)?;
        self.check_layout(&restored)?;
        if let Some(problem) = database::check_integrity(&restored)?.into_iter().next() {
            return Err(StoreError::Damaged(problem));
        }
        keep_activity(&self.connection, &mut restored)?;
        restored.close().map_err(|(_, error)| error)?;
        disk.flush(&prepared)
            .map_err(StoreError::io("flush", &prepared))?;
        self.swap_database(&prepared)
    }

    pub(crate) fn open_snapshots(&self) -> Result<Vec<Connection>> {
        list(&self.bodies)?
            .iter()
            .map(|snapshot| database::open(&database_path(&self.bodies, snapshot.id), Access::Read))
            .collect()
    }
}

/// Adds the activity entries that the snapshot does not have yet.
fn keep_activity(current: &Connection, restored: &mut Connection) -> Result<()> {
    let transaction = restored.transaction()?;
    for project in activity::projects(current)? {
        let mut last = 0;
        if let Some((sequence, hash)) = activity::head(&transaction, project)? {
            let known = activity::load(current, project, sequence.saturating_sub(1), 1)?;
            if known.first().map(|entry| entry.hash) != Some(hash) {
                return Err(StoreError::Damaged(
                    "the snapshot has another activity record than the project".into(),
                ));
            }
            last = sequence;
        }
        loop {
            let entries = activity::load(current, project, last, ENTRIES_TOGETHER)?;
            let Some(newest) = entries.last() else {
                break;
            };
            last = newest.sequence;
            for entry in &entries {
                activity::append(&transaction, entry)?;
            }
        }
    }
    transaction.commit()?;
    Ok(())
}
