//! The search index: a queue that capture fills and a full-text table that lags behind it.
//!
//! The table only narrows a search down. It stores folded text in pieces of three characters, and
//! every hit is checked against the exchange itself. An exchange that still waits in the queue is
//! always checked, so a search is complete even when the index is far behind.

use std::{borrow::Cow, io::Read};

use rusqlite::{Connection, Transaction, params};

use crate::{
    bodies::Bodies,
    decode::{Decoded, decode},
    error::{Result, StoreError},
    exchange::{self, GRAPHQL},
    message::Message,
    record::{MAX_SEARCHED_BYTES, StoredRecord},
    stream::{MESSAGE_COLUMNS, beginning, message_from_row},
};

/// How many exchanges are written to the index in one transaction.
const TOGETHER: u32 = 200;

/// How far indexing has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexStatus {
    /// Exchanges in the project.
    pub total: u64,
    /// Exchanges that are new or changed since they were indexed.
    pub waiting: u64,
    /// Stream messages that are not indexed yet.
    pub waiting_messages: u64,
}

impl IndexStatus {
    /// Whether the index holds everything.
    pub const fn is_current(&self) -> bool {
        self.waiting == 0 && self.waiting_messages == 0
    }
}

pub(crate) fn status(connection: &Connection) -> Result<IndexStatus> {
    let count = |sql: &str| -> Result<u64> {
        let count: i64 = connection
            .prepare_cached(sql)?
            .query_row([], |row| row.get(0))?;
        Ok(exchange::to_u64(count))
    };
    Ok(IndexStatus {
        total: count("SELECT count(*) FROM exchanges")?,
        waiting: count("SELECT count(*) FROM index_queue")?,
        waiting_messages: count("SELECT count(*) FROM stream_queue")?,
    })
}

pub(crate) fn is_waiting(connection: &Connection, seq: i64) -> Result<bool> {
    Ok(connection
        .prepare_cached("SELECT 1 FROM index_queue WHERE exchange = ?1")?
        .exists([seq])?)
}

/// Empties the index and queues everything again.
pub(crate) fn clear(transaction: &Transaction<'_>) -> Result<()> {
    transaction.execute_batch(
        "INSERT INTO search (search) VALUES ('delete-all');
         DELETE FROM index_queue;
         INSERT INTO index_queue (exchange) SELECT seq FROM exchanges;
         INSERT INTO stream_search (stream_search) VALUES ('delete-all');
         DELETE FROM stream_queue;
         INSERT INTO stream_queue (message) SELECT id FROM stream_messages;",
    )?;
    Ok(())
}

struct Entry {
    seq: i64,
    title: Option<String>,
    operations: Vec<String>,
    columns: [String; 6],
}

/// Indexes up to `limit` waiting exchanges, and then stream messages, oldest first.
pub(crate) fn run(connection: &mut Connection, bodies: &Bodies, limit: u32) -> Result<()> {
    let mut left = limit;
    while left > 0 {
        let part = left.min(TOGETHER);
        let waiting: Vec<i64> = connection
            .prepare_cached("SELECT exchange FROM index_queue ORDER BY exchange LIMIT ?1")?
            .query_map([part], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if waiting.is_empty() {
            break;
        }
        // Reading and decoding happens before the transaction, so the database is busy only for
        // the short write at the end.
        let entries = waiting
            .iter()
            .map(|&seq| read(connection, bodies, seq))
            .collect::<Result<Vec<_>>>()?;
        let transaction = connection.transaction()?;
        for entry in &entries {
            write(&transaction, entry)?;
        }
        transaction.commit()?;
        left = left.saturating_sub(count(entries.len()));
    }
    while left > 0 {
        let done = run_messages(connection, bodies, left.min(TOGETHER))?;
        if done == 0 {
            break;
        }
        left = left.saturating_sub(done);
    }
    Ok(())
}

fn run_messages(connection: &mut Connection, bodies: &Bodies, limit: u32) -> Result<u32> {
    let mut texts = Vec::new();
    {
        let mut statement = connection.prepare_cached(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM stream_queue q JOIN stream_messages m ON m.id = q.message
             ORDER BY q.message LIMIT ?1"
        ))?;
        let mut rows = statement.query([limit])?;
        while let Some(row) = rows.next()? {
            let (id, message) = message_from_row(row)?;
            let text = match beginning(connection, bodies, &message.content, MAX_SEARCHED_BYTES) {
                Ok(text) => searchable(&text),
                // As above, a lost body must not stop everything behind it.
                Err(StoreError::BodyMissing(_) | StoreError::BodyCorrupted(_)) => String::new(),
                Err(error) => return Err(error),
            };
            texts.push((id, text));
        }
    }
    let transaction = connection.transaction()?;
    for (id, text) in &texts {
        transaction
            .prepare_cached("INSERT INTO stream_search (rowid, content) VALUES (?1, ?2)")?
            .execute(params![id, text])?;
        transaction
            .prepare_cached("DELETE FROM stream_queue WHERE message = ?1")?
            .execute([id])?;
    }
    transaction.commit()?;
    Ok(count(texts.len()))
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

fn read(connection: &Connection, bodies: &Bodies, seq: i64) -> Result<Entry> {
    let exchange = exchange::load(connection, seq)?;
    let record = StoredRecord::new(connection, bodies, seq, &exchange);
    let mut pairs = Vec::new();
    for (name, value) in record.pairs() {
        pairs.extend_from_slice(&name);
        pairs.push(b'=');
        pairs.extend_from_slice(&value);
        pairs.push(b'\n');
    }
    let columns = [
        &record.request_head()[..],
        record.request_body(),
        &record.response_head(),
        record.response_body(),
        &pairs,
        &record.notes().join(&b'\n'),
    ]
    .map(searchable);
    let entry = Entry {
        seq,
        title: record.title(),
        operations: record.operations(),
        columns,
    };
    match record.take_failure() {
        // A lost body must not stop everything behind it. The rest of the exchange is indexed,
        // and a check of the project reports the body.
        None | Some(StoreError::BodyMissing(_) | StoreError::BodyCorrupted(_)) => Ok(entry),
        Some(error) => Err(error),
    }
}

/// Text as the index stores it. The tokenizer stops at a zero character, so it is replaced.
fn searchable(text: &[u8]) -> String {
    let folded = rawbyte_query::matching::fold(text);
    match String::from_utf8_lossy(&folded) {
        Cow::Borrowed(text) if !text.contains('\0') => text.to_owned(),
        text => text.replace('\0', " "),
    }
}

fn write(transaction: &Transaction<'_>, entry: &Entry) -> Result<()> {
    let seq = entry.seq;
    let [
        request_head,
        request_body,
        response_head,
        response_body,
        parameters,
        notes,
    ] = &entry.columns;
    transaction
        .prepare_cached("DELETE FROM search WHERE rowid = ?1")?
        .execute([seq])?;
    transaction
        .prepare_cached(
            "INSERT INTO search (rowid, request_head, request_body, response_head, response_body,
                parameters, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?
        .execute(params![
            seq,
            request_head,
            request_body,
            response_head,
            response_body,
            parameters,
            notes
        ])?;
    transaction
        .prepare_cached("UPDATE exchanges SET title = ?2 WHERE seq = ?1 AND title IS NOT ?2")?
        .execute(params![seq, entry.title])?;
    transaction
        .prepare_cached("DELETE FROM labels WHERE exchange = ?1 AND field = ?2")?
        .execute(params![seq, GRAPHQL])?;
    for operation in &entry.operations {
        transaction
            .prepare_cached(
                "INSERT INTO labels (exchange, field, value, created, changed, actor)
                 SELECT seq, ?2, ?3, created, created, actor FROM exchanges WHERE seq = ?1",
            )?
            .execute(params![seq, GRAPHQL, operation])?;
    }
    transaction
        .prepare_cached("DELETE FROM index_queue WHERE exchange = ?1")?
        .execute([seq])?;
    Ok(())
}

/// Removes an exchange from the index before it is deleted.
pub(crate) fn forget(transaction: &Transaction<'_>, seq: i64) -> Result<()> {
    transaction
        .prepare_cached("DELETE FROM search WHERE rowid = ?1")?
        .execute([seq])?;
    transaction
        .prepare_cached(
            "DELETE FROM stream_search WHERE rowid IN (
                SELECT m.id FROM streams s JOIN stream_messages m ON m.stream = s.seq
                WHERE s.exchange = ?1)",
        )?
        .execute([seq])?;
    Ok(())
}

/// Removes the messages of a stream from the index before it is deleted.
pub(crate) fn forget_stream(transaction: &Transaction<'_>, stream: i64) -> Result<()> {
    transaction
        .prepare_cached(
            "DELETE FROM stream_search
             WHERE rowid IN (SELECT id FROM stream_messages WHERE stream = ?1)",
        )?
        .execute([stream])?;
    Ok(())
}

/// Decodes the body of a message.
pub(crate) fn decoded(
    connection: &Connection,
    bodies: &Bodies,
    message: &Message,
    limit: u64,
) -> Result<Decoded> {
    let Some(body) = message.body else {
        return Ok(Decoded {
            bytes: Vec::new(),
            is_whole: true,
        });
    };
    // Decoding reads only as far as it needs, which would miss damage further on.
    if body.size <= limit {
        bodies.check(connection, body)?;
    }
    decode(
        message.parsed(),
        &|| Ok(Box::new(bodies.open_with(connection, body)?) as Box<dyn Read>),
        limit,
    )
}
