//! Saved transform chains. A version is written once and never changes.
//!
//! This crate does not know what a step means: the steps are one text, and whoever reads them
//! checks them.

use rawbyte_core::{Actor, Timestamp, id::ChainId};
use rusqlite::{OptionalExtension, params};

use crate::{
    error::{Result, StoreError},
    exchange::{actor_text, check_text, to_u64},
    project::{Project, Reader},
};

/// Largest stored form of the steps, in bytes.
const MAX_STEPS_BYTES: usize = 1024 * 1024;

/// The latest version of a chain, in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedChain {
    /// Stable identifier.
    pub id: ChainId,
    /// Name of the latest version.
    pub name: String,
    /// The latest version.
    pub latest: ChainSummary,
}

/// One version without its steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainSummary {
    /// Number, counted from one.
    pub version: u64,
    /// When it was saved.
    pub saved: Timestamp,
    /// Number of steps.
    pub steps: u64,
}

/// One version with its steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainVersion {
    /// Name that was given with this version.
    pub name: String,
    /// The steps as they were saved.
    pub steps: String,
}

impl Project {
    /// Stores a new version of a chain, or a new chain when `id` is `None`.
    ///
    /// `after` is the version that the change is based on. Fails with [`StoreError::OutOfDate`]
    /// when it is not the latest, so that two windows cannot overwrite each other.
    pub fn save_chain(
        &mut self,
        id: Option<ChainId>,
        after: Option<u64>,
        name: &str,
        steps: &str,
        step_count: u64,
        actor: &Actor,
    ) -> Result<(ChainId, u64)> {
        check_text("the name", name)?;
        if steps.len() > MAX_STEPS_BYTES {
            return Err(StoreError::TooLarge {
                what: "the chain",
                limit: u64::try_from(MAX_STEPS_BYTES).unwrap_or(u64::MAX),
            });
        }
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let now = Timestamp::now().as_millis();
            let (id, seq, latest) = if let Some(id) = id {
                let found = transaction
                    .query_row(
                        "SELECT c.seq, max(v.version) FROM chains c
                         JOIN chain_versions v ON v.chain = c.seq
                         WHERE c.id = ?1 GROUP BY c.seq",
                        [id.to_string()],
                        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                    )
                    .optional()?;
                let (seq, latest) = found.ok_or_else(|| StoreError::NotFound(id.to_string()))?;
                (id, seq, Some(to_u64(latest)))
            } else {
                let id = ChainId::new();
                transaction.execute(
                    "INSERT INTO chains (id, created, changed, actor) VALUES (?1, ?2, ?2, ?3)",
                    params![id.to_string(), now, actor],
                )?;
                (id, transaction.last_insert_rowid(), None)
            };
            if latest != after {
                return Err(StoreError::OutOfDate("the chain"));
            }
            let version = latest.unwrap_or_default().saturating_add(1);
            transaction.execute(
                "INSERT INTO chain_versions
                 (chain, version, created, changed, actor, name, step_count, steps)
                 VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7)",
                params![
                    seq,
                    i64::try_from(version).unwrap_or(i64::MAX),
                    now,
                    actor,
                    name,
                    i64::try_from(step_count).unwrap_or(i64::MAX),
                    steps
                ],
            )?;
            transaction.execute(
                "UPDATE chains SET changed = max(changed + 1, ?2), actor = ?3 WHERE seq = ?1",
                params![seq, now, actor],
            )?;
            Ok((id, version))
        })
    }
}

impl Reader {
    /// Every chain with its latest version. The one that was saved last comes first.
    pub fn chains(&self) -> Result<Vec<SavedChain>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT c.id, v.name, v.version, v.created, v.step_count FROM chains c
             JOIN chain_versions v ON v.chain = c.seq
             WHERE v.version = (SELECT max(version) FROM chain_versions WHERE chain = c.seq)
             ORDER BY c.changed DESC, c.seq DESC",
        )?;
        let mut rows = statement.query([])?;
        let mut chains = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            chains.push(SavedChain {
                id: id
                    .parse()
                    .map_err(|_| StoreError::Damaged("a chain has no valid identifier".into()))?,
                name: row.get(1)?,
                latest: ChainSummary {
                    version: to_u64(row.get(2)?),
                    saved: Timestamp::from_millis(row.get(3)?),
                    steps: to_u64(row.get(4)?),
                },
            });
        }
        Ok(chains)
    }

    /// Every version of a chain, the latest first.
    pub fn chain_versions(&self, id: ChainId) -> Result<Vec<ChainSummary>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT v.version, v.created, v.step_count FROM chain_versions v
             JOIN chains c ON c.seq = v.chain WHERE c.id = ?1 ORDER BY v.version DESC",
        )?;
        let versions: Vec<_> = statement
            .query_map([id.to_string()], |row| {
                Ok(ChainSummary {
                    version: to_u64(row.get(0)?),
                    saved: Timestamp::from_millis(row.get(1)?),
                    steps: to_u64(row.get(2)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        if versions.is_empty() {
            return Err(StoreError::NotFound(id.to_string()));
        }
        Ok(versions)
    }

    /// One version of a chain.
    pub fn chain_version(&self, id: ChainId, version: u64) -> Result<ChainVersion> {
        self.connection
            .query_row(
                "SELECT v.name, v.steps FROM chain_versions v
                 JOIN chains c ON c.seq = v.chain WHERE c.id = ?1 AND v.version = ?2",
                params![id.to_string(), i64::try_from(version).unwrap_or(i64::MAX)],
                |row| {
                    Ok(ChainVersion {
                        name: row.get(0)?,
                        steps: row.get(1)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("version {version} of {id}")))
    }
}
