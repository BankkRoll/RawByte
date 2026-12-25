//! The append-only activity record.
//!
//! The command layer builds each entry and links it to the one before. This module only stores the
//! entries exactly as given. Database triggers refuse every change and removal.

use rawbyte_core::{
    Timestamp,
    id::{ActionId, ProjectId},
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{
    error::{Result, StoreError},
    exchange::{to_i64, to_u64},
};

/// One entry. The hash covers `body` as it is written here, so it must never be reformatted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityEntry {
    /// Project in which it happened.
    pub project: ProjectId,
    /// Place in the project's record, starting at 1 without gaps.
    pub sequence: u64,
    /// Action that the entry describes. One action can have several entries.
    pub action: ActionId,
    /// When it happened.
    pub time: Timestamp,
    /// Name of the command.
    pub command: String,
    /// The full entry as text.
    pub body: String,
    /// Hash of the entry before this one, or zeros for the first.
    pub previous: [u8; 32],
    /// Hash of this entry.
    pub hash: [u8; 32],
}

/// Adds an entry after the last one.
pub(crate) fn append(connection: &Connection, entry: &ActivityEntry) -> Result<()> {
    let last = head(connection, entry.project)?;
    let (sequence, previous) = last.map_or((1, [0; 32]), |(sequence, hash)| {
        (sequence.saturating_add(1), hash)
    });
    if entry.sequence != sequence || entry.previous != previous {
        return Err(StoreError::Damaged(format!(
            "activity entry {} does not follow the last one",
            entry.sequence
        )));
    }
    connection
        .prepare_cached(
            "INSERT INTO activity (project, sequence, action, time, command, body, previous, hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            entry.project.to_string(),
            to_i64(entry.sequence),
            entry.action.to_string(),
            entry.time.as_millis(),
            entry.command,
            entry.body,
            entry.previous,
            entry.hash
        ])?;
    Ok(())
}

/// Sequence number and hash of the last entry of a project.
pub(crate) fn head(connection: &Connection, project: ProjectId) -> Result<Option<(u64, [u8; 32])>> {
    Ok(connection
        .prepare_cached(
            "SELECT sequence, hash FROM activity WHERE project = ?1 ORDER BY sequence DESC LIMIT 1",
        )?
        .query_row([project.to_string()], |row| {
            Ok((to_u64(row.get(0)?), row.get(1)?))
        })
        .optional()?)
}

/// Entries after a sequence number, oldest first.
pub(crate) fn load(
    connection: &Connection,
    project: ProjectId,
    after: u64,
    limit: u32,
) -> Result<Vec<ActivityEntry>> {
    let mut statement = connection.prepare_cached(
        "SELECT sequence, project, action, time, command, body, previous, hash FROM activity
         WHERE project = ?1 AND sequence > ?2 ORDER BY sequence LIMIT ?3",
    )?;
    let mut rows = statement.query(params![project.to_string(), to_i64(after), limit])?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        entries.push(from_row(row)?);
    }
    Ok(entries)
}

/// Every project that has entries. There is more than one after a project was duplicated.
pub(crate) fn projects(connection: &Connection) -> Result<Vec<ProjectId>> {
    let mut statement = connection.prepare("SELECT DISTINCT project FROM activity ORDER BY 1")?;
    let projects = statement.query_map([], |row| row.get::<_, String>(0))?;
    projects
        .map(|project| {
            project?
                .parse()
                .map_err(|_| StoreError::Damaged("an activity entry cannot be read".into()))
        })
        .collect()
}

fn from_row(row: &Row<'_>) -> Result<ActivityEntry> {
    let damaged = || StoreError::Damaged("an activity entry cannot be read".into());
    Ok(ActivityEntry {
        sequence: to_u64(row.get(0)?),
        project: row.get::<_, String>(1)?.parse().map_err(|_| damaged())?,
        action: row.get::<_, String>(2)?.parse().map_err(|_| damaged())?,
        time: Timestamp::from_millis(row.get(3)?),
        command: row.get(4)?,
        body: row.get(5)?,
        previous: row.get(6)?,
        hash: row.get(7)?,
    })
}
