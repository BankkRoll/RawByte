//! Retention: choosing what to remove, showing it, and removing exactly that.

use rawbyte_core::{Actor, Timestamp, id::ExchangeId};
use rawbyte_query::Query;
use rusqlite::{Transaction, params};

use crate::{
    bodies::{BodyHash, Removal},
    error::{Result, StoreError},
    exchange::{actor_text, check_text, to_i64, to_u64},
    index,
    project::Project,
    search::{MAX_PAGE, SearchOptions},
};

/// How many exchanges are removed in one transaction, so capture can continue in between.
const TOGETHER: usize = 500;

/// Which exchanges a cleanup may remove. Pinned evidence is always kept.
#[derive(Clone, Debug)]
pub enum CleanupRule {
    /// Exchanges that a query finds, such as `host:cdn.example type:image`.
    Matching(Box<Query>),
    /// Exchanges sent before a moment.
    OlderThan(Timestamp),
    /// The oldest exchanges beyond this number.
    KeepNewest(u64),
    /// The oldest exchanges beyond this many bytes of messages, counted without deduplication.
    KeepBytes(u64),
}

/// What a cleanup would remove. Nothing has changed yet.
#[derive(Debug)]
pub struct CleanupPreview {
    chosen: Vec<(ExchangeId, Timestamp)>,
    /// Exchanges that fit the rule but stay, because they are pinned as evidence.
    pub kept_as_evidence: u64,
    /// Disk space of the bodies that only the chosen exchanges use. A snapshot can keep some of
    /// them.
    pub body_bytes: u64,
    /// Time of the oldest chosen exchange.
    pub oldest: Option<Timestamp>,
    /// Time of the newest chosen exchange.
    pub newest: Option<Timestamp>,
    /// Chosen exchanges per host, largest first, at most 100 hosts.
    pub hosts: Vec<(String, u64)>,
}

impl CleanupPreview {
    /// How many exchanges would be removed.
    pub fn exchanges(&self) -> u64 {
        u64::try_from(self.chosen.len()).unwrap_or(u64::MAX)
    }

    /// The exchanges that would be removed.
    pub fn ids(&self) -> impl Iterator<Item = ExchangeId> {
        self.chosen.iter().map(|(id, _)| *id)
    }
}

/// What a cleanup did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CleanupResult {
    /// Removed exchanges.
    pub removed: u64,
    /// Exchanges from the preview that stayed, because they were pinned or changed since.
    pub skipped: u64,
    /// Body files that were freed.
    pub bodies: Removal,
}

impl Project {
    /// Finds what a cleanup would remove, without removing anything.
    pub fn preview_cleanup(&mut self, rule: &CleanupRule) -> Result<CleanupPreview> {
        self.connection.execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS chosen (seq INTEGER PRIMARY KEY) STRICT;
             DELETE FROM temp.chosen;",
        )?;
        let result = self.choose(rule).and_then(|()| self.describe_choice());
        self.connection.execute_batch("DELETE FROM temp.chosen")?;
        result
    }

    fn choose(&mut self, rule: &CleanupRule) -> Result<()> {
        match rule {
            CleanupRule::Matching(query) => self.choose_matching(query)?,
            CleanupRule::OlderThan(moment) => {
                self.connection.execute(
                    "INSERT INTO temp.chosen SELECT seq FROM main.exchanges WHERE started < ?1",
                    [moment.as_millis()],
                )?;
            }
            CleanupRule::KeepNewest(count) => {
                self.connection.execute(
                    "INSERT INTO temp.chosen SELECT seq FROM main.exchanges
                     ORDER BY started DESC, seq DESC LIMIT -1 OFFSET ?1",
                    [to_i64(*count)],
                )?;
            }
            CleanupRule::KeepBytes(bytes) => {
                self.connection.execute(
                    "INSERT INTO temp.chosen SELECT seq FROM (
                        SELECT seq, sum(request_size + coalesce(response_size, 0))
                            OVER (ORDER BY started DESC, seq DESC) AS total
                        FROM main.exchanges
                     ) WHERE total > ?1",
                    [to_i64(*bytes)],
                )?;
            }
        }
        Ok(())
    }

    fn choose_matching(&mut self, query: &Query) -> Result<()> {
        let reader = self.reader()?;
        let mut options = SearchOptions {
            page_size: MAX_PAGE,
            ..SearchOptions::default()
        };
        loop {
            let page = reader.search(query, &options)?;
            let transaction = self.connection.transaction()?;
            {
                let mut insert = transaction.prepare(
                    "INSERT OR IGNORE INTO temp.chosen
                     SELECT seq FROM main.exchanges WHERE id = ?1",
                )?;
                for exchange in &page.exchanges {
                    insert.execute([exchange.id.to_string()])?;
                }
            }
            transaction.commit()?;
            if page.next.is_none() {
                return Ok(());
            }
            options.cursor = page.next;
        }
    }

    fn describe_choice(&self) -> Result<CleanupPreview> {
        let pinned = self.connection.execute(
            "DELETE FROM temp.chosen WHERE seq IN (SELECT exchange FROM evidence)",
            [],
        )?;
        let mut chosen = Vec::new();
        let mut statement = self.connection.prepare(
            "SELECT e.id, e.changed FROM temp.chosen c JOIN exchanges e USING (seq) ORDER BY seq",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let id = id
                .parse()
                .map_err(|_| StoreError::Damaged("an exchange has a wrong identifier".into()))?;
            chosen.push((id, Timestamp::from_millis(row.get(1)?)));
        }
        let (oldest, newest) = self.connection.query_row(
            "SELECT min(started), max(started) FROM temp.chosen JOIN exchanges USING (seq)",
            [],
            |row| Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, Option<i64>>(1)?)),
        )?;
        let hosts = self
            .connection
            .prepare(
                "SELECT coalesce(lower(host), ''), count(*) FROM temp.chosen
                 JOIN exchanges USING (seq) GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 100",
            )?
            .query_map([], |row| Ok((row.get(0)?, to_u64(row.get(1)?))))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(CleanupPreview {
            chosen,
            kept_as_evidence: u64::try_from(pinned).unwrap_or(u64::MAX),
            body_bytes: self.freed_bytes()?,
            oldest: oldest.map(Timestamp::from_millis),
            newest: newest.map(Timestamp::from_millis),
            hosts,
        })
    }

    /// Disk space of bodies that would have no reference left.
    fn freed_bytes(&self) -> Result<u64> {
        let mut statement = self.connection.prepare(
            "SELECT hash FROM bodies b
             WHERE NOT EXISTS (
                SELECT 1 FROM messages m WHERE m.body = b.hash
                    AND m.exchange NOT IN (SELECT seq FROM temp.chosen))
               AND NOT EXISTS (
                SELECT 1 FROM stream_messages m JOIN streams s ON s.seq = m.stream
                WHERE m.body = b.hash AND (s.exchange IS NULL
                    OR s.exchange NOT IN (SELECT seq FROM temp.chosen)))",
        )?;
        let mut rows = statement.query([])?;
        let mut total = 0_u64;
        while let Some(row) = rows.next()? {
            let hash = BodyHash::from_bytes(row.get(0)?);
            total = total.saturating_add(self.bodies.stored_size(&hash)?.unwrap_or(0));
        }
        Ok(total)
    }

    /// Removes what a preview showed, and nothing else.
    ///
    /// An exchange that was pinned, labeled or answered since the preview stays. Removed exchanges
    /// leave a note with the reason, so links to them can explain what happened. Body files stay
    /// for a later [`Project::remove_unused_bodies`] when a snapshot is being made.
    pub fn run_cleanup(
        &mut self,
        preview: &CleanupPreview,
        reason: &str,
        actor: &Actor,
    ) -> Result<CleanupResult> {
        check_text("the reason", reason)?;
        let actor = actor_text(actor)?;
        let mut result = CleanupResult::default();
        for part in preview.chosen.chunks(TOGETHER) {
            let removed = self.change(|transaction| {
                let mut removed = 0_u64;
                for (id, changed) in part {
                    if remove(transaction, *id, *changed, reason, &actor)? {
                        removed = removed.saturating_add(1);
                    }
                }
                Ok(removed)
            })?;
            result.removed = result.removed.saturating_add(removed);
        }
        result.skipped = preview.exchanges().saturating_sub(result.removed);
        result.bodies = match self.remove_unused_bodies() {
            Err(StoreError::Busy) => Removal::default(),
            other => other?,
        };
        Ok(result)
    }
}

fn remove(
    transaction: &Transaction<'_>,
    id: ExchangeId,
    changed: Timestamp,
    reason: &str,
    actor: &str,
) -> Result<bool> {
    let id = id.to_string();
    let mut statement = transaction.prepare_cached(
        "SELECT seq FROM exchanges e WHERE id = ?1 AND changed = ?2
         AND NOT EXISTS (SELECT 1 FROM evidence WHERE exchange = e.seq)",
    )?;
    let mut rows = statement.query(params![id, changed.as_millis()])?;
    let Some(row) = rows.next()? else {
        return Ok(false);
    };
    let seq: i64 = row.get(0)?;
    index::forget(transaction, seq)?;
    transaction
        .prepare_cached("DELETE FROM exchanges WHERE seq = ?1")?
        .execute([seq])?;
    transaction
        .prepare_cached(
            "INSERT INTO removed (id, created, changed, actor, reason)
             VALUES (?1, ?2, ?2, ?3, ?4)",
        )?
        .execute(params![id, Timestamp::now().as_millis(), actor, reason])?;
    Ok(true)
}
