//! Pinned evidence: a reference that protects an exchange, with a hash of its exact content.

use rawbyte_core::{Timestamp, id::EvidenceId};
use rusqlite::{Connection, Transaction, params};

use crate::{
    error::{Result, StoreError},
    exchange::{RecordedActor, Side, load_message, read_actor},
    message::Message,
};

/// A pinned item of proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// Stable identifier.
    pub id: EvidenceId,
    /// When it was pinned.
    pub created: Timestamp,
    /// Who pinned it.
    pub actor: RecordedActor,
    /// Hash over its messages at the time of pinning.
    pub content_hash: [u8; 32],
    /// Why it matters.
    pub note: String,
}

pub(crate) fn insert(
    transaction: &Transaction<'_>,
    seq: i64,
    note: &str,
    actor: &str,
) -> Result<EvidenceId> {
    let id = EvidenceId::new();
    transaction.execute(
        "INSERT INTO evidence (id, exchange, created, changed, actor, content_hash, note)
         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6)",
        params![
            id.to_string(),
            seq,
            Timestamp::now().as_millis(),
            actor,
            content_hash(transaction, seq)?,
            note
        ],
    )?;
    Ok(id)
}

pub(crate) fn remove(transaction: &Transaction<'_>, id: EvidenceId) -> Result<()> {
    match transaction.execute("DELETE FROM evidence WHERE id = ?1", [id.to_string()])? {
        0 => Err(StoreError::NotFound(id.to_string())),
        _ => Ok(()),
    }
}

pub(crate) fn load(connection: &Connection, seq: i64) -> Result<Vec<Evidence>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, created, actor, content_hash, note FROM evidence
         WHERE exchange = ?1 ORDER BY created, id",
    )?;
    let mut rows = statement.query([seq])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        found.push(Evidence {
            id: row
                .get::<_, String>(0)?
                .parse()
                .map_err(|_| StoreError::Damaged("evidence has a wrong identifier".into()))?,
            created: Timestamp::from_millis(row.get(1)?),
            actor: read_actor(&row.get::<_, String>(2)?)?,
            content_hash: row.get(3)?,
            note: row.get(4)?,
        });
    }
    Ok(found)
}

/// Hash over all its messages. Bodies count by their own hash, so nothing has to be read from disk.
///
/// Each part is preceded by its length, so bytes cannot move between parts without a new hash.
fn content_hash(connection: &Connection, seq: i64) -> Result<[u8; 32]> {
    Ok(hash_of(&load_all(connection, seq)?))
}

fn load_all(connection: &Connection, seq: i64) -> Result<[Option<Message>; 4]> {
    Ok([
        load_message(connection, seq, Side::Request)?,
        load_message(connection, seq, Side::Response)?,
        load_message(connection, seq, Side::Sent)?,
        load_message(connection, seq, Side::Delivered)?,
    ])
}

/// Whether an exchange still holds what was pinned.
///
/// A request can be pinned before its response arrives, or even before its body did. What comes
/// later is then an addition and not a change, so the hash without it also counts.
pub(crate) fn is_unchanged(connection: &Connection, seq: i64, pinned: [u8; 32]) -> Result<bool> {
    let messages = load_all(connection, seq)?;
    if hash_of(&messages) == pinned {
        return Ok(true);
    }
    let [request, ..] = messages;
    let head = request.clone().map(|request| Message {
        body: None,
        wire_size: u64::try_from(request.head.len()).unwrap_or(u64::MAX),
        ..request
    });
    Ok(hash_of(&[request, None, None, None]) == pinned
        || hash_of(&[head, None, None, None]) == pinned)
}

fn hash_of(messages: &[Option<Message>; 4]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    let [.., sent, delivered] = messages;
    // Most exchanges were not changed on their way. Their hash covers two messages only.
    let count = if sent.is_none() && delivered.is_none() {
        2
    } else {
        messages.len()
    };
    for message in messages.iter().take(count) {
        let Some(message) = message else {
            hasher.update(b"\0");
            continue;
        };
        hasher.update(b"\x01");
        let length = u64::try_from(message.head.len()).unwrap_or(u64::MAX);
        hasher.update(&length.to_le_bytes());
        hasher.update(&message.head);
        if let Some(body) = message.body {
            hasher.update(b"\x01");
            hasher.update(body.hash.as_bytes());
        } else {
            hasher.update(b"\0");
        }
        hasher.update(&message.wire_size.to_le_bytes());
    }
    *hasher.finalize().as_bytes()
}
