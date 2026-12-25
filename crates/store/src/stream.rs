//! Streams: ordered messages from one connection, such as a WebSocket.

use rawbyte_core::{
    Timestamp,
    id::{ExchangeId, StreamId},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{
    bodies::BodyRef,
    error::{Result, StoreError},
    exchange::{body_ref, check_text, find, insert_body, to_i64, to_u64, touch},
    message::Completeness,
};

/// Messages up to this size are stored in the database, because most are a few bytes long.
/// Longer ones become body files.
pub const MAX_INLINE_BYTES: usize = 16 * 1024;

/// Which way a stream message went, seen from the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// To the target.
    Sent,
    /// From the target.
    Received,
}

/// A stream to be stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewStream {
    /// Exchange that opened it.
    pub exchange: Option<ExchangeId>,
    /// Identity that was used.
    pub identity: Option<String>,
    /// Protocol, such as `websocket` or `sse`.
    pub protocol: String,
}

/// A stored stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    /// Stable identifier.
    pub id: StreamId,
    /// Exchange that opened it.
    pub exchange: Option<ExchangeId>,
    /// Identity that was used.
    pub identity: Option<String>,
    /// Protocol.
    pub protocol: String,
    /// When it was opened.
    pub created: Timestamp,
    /// When it was closed. `None` while it is open, or when the engine stopped before it closed.
    pub closed: Option<Timestamp>,
}

/// Content of a stream message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamContent {
    /// The exact bytes.
    Inline(Vec<u8>),
    /// A body file with the exact bytes.
    Body(BodyRef),
}

/// A message to be added to a stream.
#[derive(Clone, Copy, Debug)]
pub struct NewStreamMessage<'a> {
    /// When it was seen.
    pub time: Timestamp,
    /// Which way it went.
    pub direction: Direction,
    /// Kind, such as `text`, `binary`, `ping` or the name of a server-sent event.
    pub kind: &'a str,
    /// The exact bytes.
    pub bytes: &'a [u8],
    /// Most bytes to keep. A longer message is cut and marked.
    pub limit: Option<u64>,
}

/// A stored stream message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamMessage {
    /// Place in the stream, starting at 1 without gaps.
    pub position: u64,
    /// When it was seen.
    pub time: Timestamp,
    /// Which way it went.
    pub direction: Direction,
    /// Kind, such as `text`, `binary`, `ping` or the name of a server-sent event.
    pub kind: String,
    /// The exact bytes.
    pub content: StreamContent,
    /// Size as it was seen, including bytes that were not stored.
    pub wire_size: u64,
    /// Whether every byte was stored.
    pub completeness: Completeness,
}

pub(crate) fn insert(
    transaction: &Transaction<'_>,
    stream: &NewStream,
    actor: &str,
) -> Result<StreamId> {
    check_text("the protocol", &stream.protocol)?;
    check_text("the identity", stream.identity.as_deref().unwrap_or(""))?;
    let id = StreamId::new();
    let exchange = stream
        .exchange
        .map(|exchange| find(transaction, exchange))
        .transpose()?;
    let now = Timestamp::now().as_millis();
    transaction.execute(
        "INSERT INTO streams (id, created, changed, actor, exchange, identity, protocol)
         VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6)",
        params![
            id.to_string(),
            now,
            actor,
            exchange,
            stream.identity,
            stream.protocol
        ],
    )?;
    if let Some(exchange) = exchange {
        touch(transaction, exchange, now, actor)?;
    }
    Ok(id)
}

fn find_stream(connection: &Connection, id: StreamId) -> Result<i64> {
    connection
        .prepare_cached("SELECT seq FROM streams WHERE id = ?1")?
        .query_row([id.to_string()], |row| row.get(0))
        .optional()?
        .ok_or_else(|| StoreError::NotFound(id.to_string()))
}

/// Adds a message of which `kept` was stored, either here or in `body`.
pub(crate) fn insert_message(
    transaction: &Transaction<'_>,
    id: StreamId,
    message: &NewStreamMessage<'_>,
    kept: &[u8],
    body: Option<BodyRef>,
    actor: &str,
) -> Result<u64> {
    let size = |bytes: &[u8]| i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    check_text("the kind", message.kind)?;
    let stream = find_stream(transaction, id)?;
    let now = Timestamp::now().as_millis();
    let completeness = if kept.len() < message.bytes.len() {
        Completeness::SizeLimit
    } else {
        Completeness::Complete
    };
    insert_body(transaction, body, now, actor)?;
    let position: i64 = transaction
        .prepare_cached(
            "INSERT INTO stream_messages (stream, position, created, changed, actor, time,
                direction, kind, content, body, size, wire_size, completeness)
             VALUES (?1, (SELECT coalesce(max(position), 0) + 1 FROM stream_messages
                WHERE stream = ?1), ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             RETURNING position",
        )?
        .query_row(
            params![
                stream,
                now,
                actor,
                message.time.as_millis(),
                message.direction == Direction::Received,
                message.kind,
                body.is_none().then_some(kept),
                body.map(|body| *body.hash.as_bytes()),
                size(kept),
                size(message.bytes),
                completeness.code()
            ],
            |row| row.get(0),
        )?;
    let opener: Option<i64> = transaction
        .prepare_cached("SELECT exchange FROM streams WHERE seq = ?1")?
        .query_row([stream], |row| row.get(0))?;
    if let Some(exchange) = opener {
        touch(transaction, exchange, now, actor)?;
    }
    Ok(to_u64(position))
}

pub(crate) fn close(transaction: &Transaction<'_>, id: StreamId, actor: &str) -> Result<()> {
    let stream = find_stream(transaction, id)?;
    transaction.execute(
        "UPDATE streams SET closed = ?2, changed = ?2, actor = ?3 WHERE seq = ?1 AND closed IS NULL",
        params![stream, Timestamp::now().as_millis(), actor],
    )?;
    Ok(())
}

pub(crate) fn load(connection: &Connection, id: StreamId) -> Result<Stream> {
    let row = connection
        .prepare_cached(
            "SELECT e.id, s.identity, s.protocol, s.created, s.closed
             FROM streams s LEFT JOIN exchanges e ON e.seq = s.exchange WHERE s.id = ?1",
        )?
        .query_row([id.to_string()], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                Stream {
                    id,
                    exchange: None,
                    identity: row.get(1)?,
                    protocol: row.get(2)?,
                    created: Timestamp::from_millis(row.get(3)?),
                    closed: row.get::<_, Option<i64>>(4)?.map(Timestamp::from_millis),
                },
            ))
        })
        .optional()?;
    let (exchange, mut stream) = row.ok_or_else(|| StoreError::NotFound(id.to_string()))?;
    stream.exchange = exchange
        .map(|exchange| {
            exchange
                .parse()
                .map_err(|_| StoreError::Damaged("a stream has a wrong exchange".into()))
        })
        .transpose()?;
    Ok(stream)
}

/// Streams that an exchange opened.
pub(crate) fn of_exchange(connection: &Connection, seq: i64) -> Result<Vec<StreamId>> {
    let mut statement =
        connection.prepare_cached("SELECT id FROM streams WHERE exchange = ?1 ORDER BY seq")?;
    let ids = statement.query_map([seq], |row| row.get::<_, String>(0))?;
    ids.map(|id| {
        id?.parse()
            .map_err(|_| StoreError::Damaged("a stream has a wrong identifier".into()))
    })
    .collect()
}

pub(crate) fn load_messages(
    connection: &Connection,
    id: StreamId,
    after: u64,
    limit: u32,
) -> Result<Vec<StreamMessage>> {
    let stream = find_stream(connection, id)?;
    let mut statement = connection.prepare_cached(
        "SELECT position, time, direction, kind, content, body, size, wire_size, completeness
         FROM stream_messages WHERE stream = ?1 AND position > ?2 ORDER BY position LIMIT ?3",
    )?;
    let mut rows = statement.query(params![stream, to_i64(after), limit])?;
    let mut messages = Vec::new();
    while let Some(row) = rows.next()? {
        let content = match body_ref(row.get(5)?, row.get(6)?) {
            Some(body) => StreamContent::Body(body),
            None => StreamContent::Inline(row.get::<_, Option<_>>(4)?.unwrap_or_default()),
        };
        messages.push(StreamMessage {
            position: to_u64(row.get(0)?),
            time: Timestamp::from_millis(row.get(1)?),
            direction: if row.get(2)? {
                Direction::Received
            } else {
                Direction::Sent
            },
            kind: row.get(3)?,
            content,
            wire_size: to_u64(row.get(7)?),
            completeness: Completeness::from_code(row.get(8)?)
                .ok_or_else(|| StoreError::Damaged("a message has an unknown state".into()))?,
        });
    }
    Ok(messages)
}
