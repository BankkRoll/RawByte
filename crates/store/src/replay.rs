//! The requests of Replay: their list, their drafts, and every send as a version.
//!
//! A draft and a result are texts whose content this crate does not know. Whoever reads them checks
//! them. A version refers to exchanges only inside its result, so a cleanup may remove those.

use rawbyte_core::{
    Actor, Timestamp,
    id::{ReplayBranchId, ReplayGroupId, ReplayTabId, ReplayVersionId},
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::{
    error::{Result, StoreError},
    exchange::{actor_text, check_text, to_u64},
    project::{Project, Reader},
};

/// Largest draft or result, in bytes.
const MAX_CONTENT_BYTES: usize = 8 * 1024 * 1024;

/// Most requests in a project, and most groups. Opening the screen reads the whole list.
const MAX_TABS: i64 = 10_000;
const MAX_GROUPS: i64 = 1_000;

/// Longest part of the start line that is kept for the list, in bytes. The draft holds all of it.
const MAX_START_BYTES: usize = 1024;

/// The start of a request, for the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartLine {
    /// Method.
    pub method: String,
    /// Host.
    pub host: String,
    /// Path with the query.
    pub path: String,
}

/// One request in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayTab {
    /// Stable identifier.
    pub id: ReplayTabId,
    /// Group that it belongs to.
    pub group: Option<ReplayGroupId>,
    /// Name that a person gave.
    pub name: Option<String>,
    /// Color mark.
    pub color: Option<String>,
    /// Start of the stored draft.
    pub start: StartLine,
    /// What a comparison leaves out, as one text.
    pub ignored: String,
    /// Whether it was taken out of the list.
    pub is_closed: bool,
    /// Number of its versions.
    pub versions: u64,
}

/// Requests that belong together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayGroup {
    /// Stable identifier.
    pub id: ReplayGroupId,
    /// Name.
    pub name: String,
    /// Color mark.
    pub color: Option<String>,
}

/// Every group and every open request, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplayList {
    /// Groups in the order in which they were made.
    pub groups: Vec<ReplayGroup>,
    /// Open requests in order.
    pub tabs: Vec<ReplayTab>,
    /// The request that a person looked at last.
    pub active: Option<ReplayTabId>,
}

/// A new request.
#[derive(Clone, Debug)]
pub struct NewReplayTab {
    /// Group that it belongs to.
    pub group: Option<ReplayGroupId>,
    /// Name.
    pub name: Option<String>,
    /// Color mark.
    pub color: Option<String>,
    /// What a comparison leaves out, as one text.
    pub ignored: String,
    /// Start of the draft.
    pub start: StartLine,
    /// The draft.
    pub draft: String,
}

/// Changes of a request in the list. `None` leaves a field as it is.
#[derive(Clone, Debug, Default)]
pub struct ReplayChange {
    /// New name, or `Some(None)` for none.
    pub name: Option<Option<String>>,
    /// New color, or `Some(None)` for none.
    pub color: Option<Option<String>>,
    /// What a comparison leaves out.
    pub ignored: Option<String>,
}

/// A stored draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayDraft {
    /// The draft.
    pub draft: String,
    /// Grows with every save.
    pub revision: u64,
    /// The version that it continues.
    pub base: Option<ReplayVersionId>,
}

/// A send to store.
#[derive(Clone, Debug)]
pub struct NewReplayVersion {
    /// Request that was sent.
    pub tab: ReplayTabId,
    /// Version that it follows.
    pub parent: Option<ReplayVersionId>,
    /// What was written, with variables as variables.
    pub draft: String,
    /// What became of it.
    pub result: String,
}

/// One send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayVersion {
    /// Stable identifier.
    pub id: ReplayVersionId,
    /// Request that it belongs to.
    pub tab: ReplayTabId,
    /// Place in the order of sending within the request, counted from one.
    pub number: u64,
    /// Line of versions that it belongs to.
    pub branch: ReplayBranchId,
    /// Version that it follows.
    pub parent: Option<ReplayVersionId>,
    /// Name that a person gave.
    pub name: Option<String>,
    /// When it was stored.
    pub created: Timestamp,
    /// What became of it.
    pub result: String,
}

/// A line of versions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayBranch {
    /// Stable identifier.
    pub id: ReplayBranchId,
    /// Name.
    pub name: String,
}

const TAB: &str = "SELECT t.id, g.id, t.name, t.color, t.method, t.host, t.path, t.ignored,
    t.is_closed,
    -- The numbers have no gaps, and the index finds the last one at once.
    (SELECT coalesce(max(v.number), 0) FROM replay_versions v WHERE v.tab = t.seq)
    FROM replay_tabs t LEFT JOIN replay_groups g ON g.seq = t.in_group";

const VERSION: &str = "SELECT v.id, t.id, v.number, b.id, p.id, v.name, v.created, v.result
    FROM replay_versions v
    JOIN replay_tabs t ON t.seq = v.tab
    JOIN replay_branches b ON b.seq = v.branch
    LEFT JOIN replay_versions p ON p.seq = v.parent";

fn parsed<T: std::str::FromStr>(text: &str) -> Result<T> {
    text.parse()
        .map_err(|_| StoreError::Damaged("a request of Replay has no valid identifier".into()))
}

fn read_tab(row: &Row<'_>) -> Result<ReplayTab> {
    Ok(ReplayTab {
        id: parsed(&row.get::<_, String>(0)?)?,
        group: row
            .get::<_, Option<String>>(1)?
            .map(|id| parsed(&id))
            .transpose()?,
        name: row.get(2)?,
        color: row.get(3)?,
        start: StartLine {
            method: row.get(4)?,
            host: row.get(5)?,
            path: row.get(6)?,
        },
        ignored: row.get(7)?,
        is_closed: row.get(8)?,
        versions: to_u64(row.get(9)?),
    })
}

fn read_version(row: &Row<'_>) -> Result<ReplayVersion> {
    Ok(ReplayVersion {
        id: parsed(&row.get::<_, String>(0)?)?,
        tab: parsed(&row.get::<_, String>(1)?)?,
        number: to_u64(row.get(2)?),
        branch: parsed(&row.get::<_, String>(3)?)?,
        parent: row
            .get::<_, Option<String>>(4)?
            .map(|id| parsed(&id))
            .transpose()?,
        name: row.get(5)?,
        created: Timestamp::from_millis(row.get(6)?),
        result: row.get(7)?,
    })
}

/// The row number of an object. `table` is always fixed text from this file.
fn seq_of(connection: &Connection, table: &str, id: &impl ToString) -> Result<i64> {
    let id = id.to_string();
    connection
        .prepare_cached(&format!("SELECT seq FROM {table} WHERE id = ?1"))?
        .query_row([&id], |row| row.get(0))
        .optional()?
        .ok_or(StoreError::NotFound(id))
}

fn check_content(what: &'static str, text: &str) -> Result<()> {
    if text.len() > MAX_CONTENT_BYTES {
        return Err(StoreError::TooLarge {
            what,
            limit: MAX_CONTENT_BYTES as u64,
        });
    }
    Ok(())
}

fn check_marks(name: Option<&str>, color: Option<&str>) -> Result<()> {
    check_text("the name", name.unwrap_or_default())?;
    check_text("the color", color.unwrap_or_default())
}

fn check_count(connection: &Connection, table: &str, most: i64) -> Result<()> {
    let count: i64 = connection.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
        row.get(0)
    })?;
    if count >= most {
        return Err(StoreError::TooLarge {
            what: "the list of requests",
            limit: to_u64(most),
        });
    }
    Ok(())
}

impl StartLine {
    /// The same line with every part cut to the length that a list needs.
    fn cut(&self) -> Self {
        let cut = |text: &str| {
            text.get(..text.floor_char_boundary(MAX_START_BYTES))
                .unwrap_or_default()
                .to_owned()
        };
        Self {
            method: cut(&self.method),
            host: cut(&self.host),
            path: cut(&self.path),
        }
    }
}

/// Puts a request before another one or at the end, and numbers all of them again.
fn place(transaction: &Transaction<'_>, seq: i64, before: Option<i64>) -> Result<()> {
    let mut order: Vec<(i64, i64)> = transaction
        .prepare_cached("SELECT seq, position FROM replay_tabs ORDER BY position, seq")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let Some(from) = order.iter().position(|(other, _)| *other == seq) else {
        return Ok(());
    };
    let own = order.remove(from);
    let to = before
        .and_then(|before| order.iter().position(|(other, _)| *other == before))
        .unwrap_or(order.len());
    order.insert(to, own);
    let mut update =
        transaction.prepare_cached("UPDATE replay_tabs SET position = ?2 WHERE seq = ?1")?;
    for (position, (seq, old)) in (0_i64..).zip(order) {
        if old != position {
            update.execute([seq, position])?;
        }
    }
    Ok(())
}

impl Project {
    /// Adds a request, after another one or at the end.
    pub fn add_replay_tab(
        &mut self,
        tab: &NewReplayTab,
        after: Option<ReplayTabId>,
        actor: &Actor,
    ) -> Result<ReplayTabId> {
        check_marks(tab.name.as_deref(), tab.color.as_deref())?;
        check_text("the ignored fields", &tab.ignored)?;
        check_content("the request", &tab.draft)?;
        let actor = actor_text(actor)?;
        let start = tab.start.cut();
        self.change(|transaction| {
            check_count(transaction, "replay_tabs", MAX_TABS)?;
            let group = tab
                .group
                .map(|group| seq_of(transaction, "replay_groups", &group))
                .transpose()?;
            let id = ReplayTabId::new();
            transaction.execute(
                "INSERT INTO replay_tabs
                 (id, created, changed, actor, in_group, position, is_closed, is_active, name,
                  color, ignored, method, host, path, draft, revision)
                 VALUES (?1, ?2, ?2, ?3, ?4,
                         (SELECT coalesce(max(position), -1) + 1 FROM replay_tabs),
                         0, 0, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1)",
                params![
                    id.to_string(),
                    Timestamp::now().as_millis(),
                    actor,
                    group,
                    tab.name,
                    tab.color,
                    tab.ignored,
                    start.method,
                    start.host,
                    start.path,
                    tab.draft,
                ],
            )?;
            let seq = transaction.last_insert_rowid();
            if let Some(after) = after {
                let after = seq_of(transaction, "replay_tabs", &after)?;
                let next = transaction
                    .query_row(
                        "SELECT n.seq FROM replay_tabs n JOIN replay_tabs t ON t.seq = ?1
                         WHERE (n.position, n.seq) > (t.position, t.seq)
                         ORDER BY n.position, n.seq LIMIT 1",
                        [after],
                        |row| row.get(0),
                    )
                    .optional()?;
                place(transaction, seq, next)?;
            }
            Ok(id)
        })
    }

    /// Changes the name, color or ignored fields of a request.
    pub fn change_replay_tab(
        &mut self,
        id: ReplayTabId,
        change: &ReplayChange,
        actor: &Actor,
    ) -> Result<()> {
        check_marks(
            change.name.as_ref().and_then(Option::as_deref),
            change.color.as_ref().and_then(Option::as_deref),
        )?;
        check_text(
            "the ignored fields",
            change.ignored.as_deref().unwrap_or_default(),
        )?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = seq_of(transaction, "replay_tabs", &id)?;
            transaction.execute(
                "UPDATE replay_tabs SET
                     name = CASE WHEN ?2 THEN ?3 ELSE name END,
                     color = CASE WHEN ?4 THEN ?5 ELSE color END,
                     ignored = coalesce(?6, ignored),
                     changed = max(changed + 1, ?7), actor = ?8
                 WHERE seq = ?1",
                params![
                    seq,
                    change.name.is_some(),
                    change.name.as_ref().and_then(Option::as_deref),
                    change.color.is_some(),
                    change.color.as_ref().and_then(Option::as_deref),
                    change.ignored,
                    Timestamp::now().as_millis(),
                    actor
                ],
            )?;
            Ok(())
        })
    }

    /// Puts a request into a group or none, before another one or at the end.
    pub fn move_replay_tab(
        &mut self,
        id: ReplayTabId,
        group: Option<ReplayGroupId>,
        before: Option<ReplayTabId>,
        actor: &Actor,
    ) -> Result<()> {
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = seq_of(transaction, "replay_tabs", &id)?;
            let group = group
                .map(|group| seq_of(transaction, "replay_groups", &group))
                .transpose()?;
            let before = before
                .map(|before| seq_of(transaction, "replay_tabs", &before))
                .transpose()?;
            transaction.execute(
                "UPDATE replay_tabs SET in_group = ?2, changed = max(changed + 1, ?3), actor = ?4
                 WHERE seq = ?1",
                params![seq, group, Timestamp::now().as_millis(), actor],
            )?;
            // A request that should stand before itself keeps its place.
            if before == Some(seq) {
                return Ok(());
            }
            place(transaction, seq, before)
        })
    }

    /// Takes a request out of the list or brings it back to its place. Nothing is deleted.
    pub fn close_replay_tab(
        &mut self,
        id: ReplayTabId,
        is_closed: bool,
        actor: &Actor,
    ) -> Result<()> {
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = seq_of(transaction, "replay_tabs", &id)?;
            transaction.execute(
                "UPDATE replay_tabs SET is_closed = ?2, is_active = is_active AND NOT ?2,
                     changed = max(changed + 1, ?3), actor = ?4 WHERE seq = ?1",
                params![seq, is_closed, Timestamp::now().as_millis(), actor],
            )?;
            Ok(())
        })
    }

    /// Remembers which request a person looks at.
    pub fn activate_replay_tab(&mut self, id: Option<ReplayTabId>) -> Result<()> {
        self.change(|transaction| {
            let seq = id
                .map(|id| seq_of(transaction, "replay_tabs", &id))
                .transpose()?;
            transaction.execute(
                "UPDATE replay_tabs SET is_active = (seq IS ?1) WHERE is_active != (seq IS ?1)",
                [seq],
            )?;
            Ok(())
        })
    }

    /// Adds a group.
    pub fn add_replay_group(
        &mut self,
        name: &str,
        color: Option<&str>,
        actor: &Actor,
    ) -> Result<ReplayGroup> {
        check_marks(Some(name), color)?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            check_count(transaction, "replay_groups", MAX_GROUPS)?;
            let group = ReplayGroup {
                id: ReplayGroupId::new(),
                name: name.to_owned(),
                color: color.map(str::to_owned),
            };
            transaction.execute(
                "INSERT INTO replay_groups (id, created, changed, actor, name, color)
                 VALUES (?1, ?2, ?2, ?3, ?4, ?5)",
                params![
                    group.id.to_string(),
                    Timestamp::now().as_millis(),
                    actor,
                    name,
                    color
                ],
            )?;
            Ok(group)
        })
    }

    /// Changes the name or color of a group. `None` leaves a field as it is.
    pub fn change_replay_group(
        &mut self,
        id: ReplayGroupId,
        name: Option<&str>,
        color: Option<Option<&str>>,
        actor: &Actor,
    ) -> Result<ReplayGroup> {
        check_marks(name, color.flatten())?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = seq_of(transaction, "replay_groups", &id)?;
            transaction.execute(
                "UPDATE replay_groups SET name = coalesce(?2, name),
                     color = CASE WHEN ?3 THEN ?4 ELSE color END,
                     changed = max(changed + 1, ?5), actor = ?6 WHERE seq = ?1",
                params![
                    seq,
                    name,
                    color.is_some(),
                    color.flatten(),
                    Timestamp::now().as_millis(),
                    actor
                ],
            )?;
            Ok(transaction.query_row(
                "SELECT name, color FROM replay_groups WHERE seq = ?1",
                [seq],
                |row| {
                    Ok(ReplayGroup {
                        id,
                        name: row.get(0)?,
                        color: row.get(1)?,
                    })
                },
            )?)
        })
    }

    /// Removes a group. Its requests stay and belong to none.
    pub fn remove_replay_group(&mut self, id: ReplayGroupId) -> Result<()> {
        self.change(|transaction| {
            let seq = seq_of(transaction, "replay_groups", &id)?;
            transaction.execute("DELETE FROM replay_groups WHERE seq = ?1", [seq])?;
            Ok(())
        })
    }

    /// Stores a draft and returns its revision.
    ///
    /// `after` is the revision that it follows. Fails with [`StoreError::OutOfDate`] when it is
    /// not the stored one, so that a second window never overwrites the first.
    pub fn save_replay_draft(
        &mut self,
        id: ReplayTabId,
        draft: &str,
        start: &StartLine,
        base: Option<ReplayVersionId>,
        after: u64,
        actor: &Actor,
    ) -> Result<u64> {
        check_content("the request", draft)?;
        let actor = actor_text(actor)?;
        let start = start.cut();
        self.change(|transaction| {
            let seq = seq_of(transaction, "replay_tabs", &id)?;
            let base = base
                .map(|base| version_of(transaction, seq, base))
                .transpose()?;
            let revision = after.saturating_add(1);
            let changed = transaction.execute(
                "UPDATE replay_tabs SET draft = ?2, method = ?3, host = ?4, path = ?5, base = ?6,
                     revision = ?7, changed = max(changed + 1, ?8), actor = ?9
                 WHERE seq = ?1 AND revision = ?10",
                params![
                    seq,
                    draft,
                    start.method,
                    start.host,
                    start.path,
                    base,
                    i64::try_from(revision).unwrap_or(i64::MAX),
                    Timestamp::now().as_millis(),
                    actor,
                    i64::try_from(after).unwrap_or(i64::MAX),
                ],
            )?;
            if changed == 0 {
                return Err(StoreError::OutOfDate("this request"));
            }
            Ok(revision)
        })
    }

    /// Stores a send as a version of its request.
    ///
    /// - It continues the branch of its parent, or begins a new one when the parent has a successor
    ///   already or there is none.
    /// - A stored draft that continues the parent continues the new version from now on. Its
    ///   revision stays, because its text did not change.
    pub fn add_replay_version(
        &mut self,
        version: &NewReplayVersion,
        actor: &Actor,
    ) -> Result<ReplayVersionId> {
        check_content("the request", &version.draft)?;
        check_content("the result", &version.result)?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let tab = seq_of(transaction, "replay_tabs", &version.tab)?;
            let parent = version
                .parent
                .map(|parent| version_of(transaction, tab, parent))
                .transpose()?;
            let now = Timestamp::now().as_millis();
            let branch = match parent {
                Some(parent) => transaction
                    .query_row(
                        "SELECT branch FROM replay_versions v WHERE seq = ?1
                         AND NOT EXISTS (SELECT 1 FROM replay_versions WHERE parent = v.seq)",
                        [parent],
                        |row| row.get(0),
                    )
                    .optional()?,
                None => None,
            };
            let branch = match branch {
                Some(branch) => branch,
                None => add_branch(transaction, tab, now, &actor)?,
            };
            let id = ReplayVersionId::new();
            transaction.execute(
                "INSERT INTO replay_versions
                 (id, created, changed, actor, tab, number, branch, parent, draft, result)
                 VALUES (?1, ?2, ?2, ?3, ?4,
                         (SELECT coalesce(max(number), 0) + 1 FROM replay_versions WHERE tab = ?4),
                         ?5, ?6, ?7, ?8)",
                params![
                    id.to_string(),
                    now,
                    actor,
                    tab,
                    branch,
                    parent,
                    version.draft,
                    version.result
                ],
            )?;
            let seq = transaction.last_insert_rowid();
            transaction.execute(
                "UPDATE replay_tabs SET base = ?2 WHERE seq = ?1 AND base IS ?3",
                params![tab, seq, parent],
            )?;
            Ok(id)
        })
    }

    /// Names a version, or takes its name away.
    pub fn name_replay_version(
        &mut self,
        id: ReplayVersionId,
        name: Option<&str>,
        actor: &Actor,
    ) -> Result<()> {
        check_marks(name, None)?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = seq_of(transaction, "replay_versions", &id)?;
            transaction.execute(
                "UPDATE replay_versions SET name = ?2, changed = max(changed + 1, ?3), actor = ?4
                 WHERE seq = ?1",
                params![seq, name, Timestamp::now().as_millis(), actor],
            )?;
            Ok(())
        })
    }

    /// Names a branch. Two branches of one request never have the same name.
    pub fn name_replay_branch(
        &mut self,
        id: ReplayBranchId,
        name: &str,
        actor: &Actor,
    ) -> Result<()> {
        check_marks(Some(name), None)?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = seq_of(transaction, "replay_branches", &id)?;
            let is_taken = transaction
                .prepare_cached(
                    "SELECT 1 FROM replay_branches b JOIN replay_branches o ON o.tab = b.tab
                     WHERE b.seq = ?1 AND o.seq != b.seq AND o.name = ?2",
                )?
                .exists(params![seq, name])?;
            if is_taken {
                return Err(StoreError::InvalidName("another branch has this name"));
            }
            transaction.execute(
                "UPDATE replay_branches SET name = ?2, changed = max(changed + 1, ?3), actor = ?4
                 WHERE seq = ?1",
                params![seq, name, Timestamp::now().as_millis(), actor],
            )?;
            Ok(())
        })
    }
}

/// The row number of a version that must belong to this request.
fn version_of(transaction: &Transaction<'_>, tab: i64, id: ReplayVersionId) -> Result<i64> {
    transaction
        .query_row(
            "SELECT seq FROM replay_versions WHERE id = ?1 AND tab = ?2",
            params![id.to_string(), tab],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(id.to_string()))
}

/// Begins a branch with the first free name.
fn add_branch(transaction: &Transaction<'_>, tab: i64, now: i64, actor: &str) -> Result<i64> {
    let mut number: i64 = transaction.query_row(
        "SELECT count(*) + 1 FROM replay_branches WHERE tab = ?1",
        [tab],
        |row| row.get(0),
    )?;
    let mut is_taken =
        transaction.prepare_cached("SELECT 1 FROM replay_branches WHERE tab = ?1 AND name = ?2")?;
    while is_taken.exists(params![tab, format!("Branch {number}")])? {
        number = number.saturating_add(1);
    }
    transaction.execute(
        "INSERT INTO replay_branches (id, created, changed, actor, tab, name)
         VALUES (?1, ?2, ?2, ?3, ?4, ?5)",
        params![
            ReplayBranchId::new().to_string(),
            now,
            actor,
            tab,
            format!("Branch {number}")
        ],
    )?;
    Ok(transaction.last_insert_rowid())
}

impl Reader {
    /// Every group and every open request, in order.
    pub fn replay_list(&self) -> Result<ReplayList> {
        let mut list = ReplayList::default();
        let mut statement = self
            .connection
            .prepare_cached("SELECT id, name, color FROM replay_groups ORDER BY seq")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            list.groups.push(ReplayGroup {
                id: parsed(&row.get::<_, String>(0)?)?,
                name: row.get(1)?,
                color: row.get(2)?,
            });
        }
        let mut statement = self.connection.prepare_cached(&format!(
            "{TAB} WHERE t.is_closed = 0 ORDER BY t.position, t.seq"
        ))?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            list.tabs.push(read_tab(row)?);
        }
        list.active = self
            .connection
            .query_row(
                "SELECT id FROM replay_tabs WHERE is_active = 1 AND is_closed = 0",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|id| parsed(&id))
            .transpose()?;
        Ok(list)
    }

    /// One request, also a closed one.
    pub fn replay_tab(&self, id: ReplayTabId) -> Result<ReplayTab> {
        let mut statement = self
            .connection
            .prepare_cached(&format!("{TAB} WHERE t.id = ?1"))?;
        let mut rows = statement.query([id.to_string()])?;
        match rows.next()? {
            Some(row) => read_tab(row),
            None => Err(StoreError::NotFound(id.to_string())),
        }
    }

    /// The stored draft of a request.
    pub fn replay_draft(&self, id: ReplayTabId) -> Result<ReplayDraft> {
        let found = self
            .connection
            .query_row(
                "SELECT t.draft, t.revision, v.id FROM replay_tabs t
                 LEFT JOIN replay_versions v ON v.seq = t.base WHERE t.id = ?1",
                [id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, Option<String>>(2)?)),
            )
            .optional()?;
        let (draft, revision, base) = found.ok_or_else(|| StoreError::NotFound(id.to_string()))?;
        Ok(ReplayDraft {
            draft,
            revision: to_u64(revision),
            base: base.map(|id| parsed(&id)).transpose()?,
        })
    }

    /// Up to `limit` versions of a request after a number, in the order of sending. Start with 0.
    pub fn replay_versions(
        &self,
        tab: ReplayTabId,
        after: u64,
        limit: u32,
    ) -> Result<Vec<ReplayVersion>> {
        let seq = seq_of(&self.connection, "replay_tabs", &tab)?;
        let mut statement = self.connection.prepare_cached(&format!(
            "{VERSION} WHERE v.tab = ?1 AND v.number > ?2 ORDER BY v.number LIMIT ?3"
        ))?;
        let after = i64::try_from(after).unwrap_or(i64::MAX);
        let mut rows = statement.query(params![seq, after, limit])?;
        let mut versions = Vec::new();
        while let Some(row) = rows.next()? {
            versions.push(read_version(row)?);
        }
        Ok(versions)
    }

    /// One version.
    pub fn replay_version(&self, id: ReplayVersionId) -> Result<ReplayVersion> {
        let mut statement = self
            .connection
            .prepare_cached(&format!("{VERSION} WHERE v.id = ?1"))?;
        let mut rows = statement.query([id.to_string()])?;
        match rows.next()? {
            Some(row) => read_version(row),
            None => Err(StoreError::NotFound(id.to_string())),
        }
    }

    /// What was written for a version.
    pub fn replay_version_draft(&self, id: ReplayVersionId) -> Result<String> {
        self.connection
            .query_row(
                "SELECT draft FROM replay_versions WHERE id = ?1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(id.to_string()))
    }

    /// Every branch of a request, in the order in which they began.
    pub fn replay_branches(&self, tab: ReplayTabId) -> Result<Vec<ReplayBranch>> {
        let seq = seq_of(&self.connection, "replay_tabs", &tab)?;
        let mut statement = self
            .connection
            .prepare_cached("SELECT id, name FROM replay_branches WHERE tab = ?1 ORDER BY seq")?;
        let mut rows = statement.query([seq])?;
        let mut branches = Vec::new();
        while let Some(row) = rows.next()? {
            branches.push(ReplayBranch {
                id: parsed(&row.get::<_, String>(0)?)?,
                name: row.get(1)?,
            });
        }
        Ok(branches)
    }

    /// One branch.
    pub fn replay_branch(&self, id: ReplayBranchId) -> Result<ReplayBranch> {
        self.connection
            .query_row(
                "SELECT name FROM replay_branches WHERE id = ?1",
                [id.to_string()],
                |row| {
                    Ok(ReplayBranch {
                        id,
                        name: row.get(0)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(id.to_string()))
    }
}
