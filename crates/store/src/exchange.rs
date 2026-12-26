//! Exchanges: one request with its response, their context and their labels.

use std::{net::IpAddr, time::Duration};

use rawbyte_core::{
    Actor, Timestamp,
    id::{ExchangeId, RunId},
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::Deserialize;

use crate::{
    bodies::{BodyHash, BodyRef, StoredBody},
    connection::ConnectionDetails,
    derive::{RequestFields, ResponseFields, request_fields, response_fields},
    error::{Result, StoreError},
    message::{Completeness, Head, Message, StoredMessage},
};

/// Longest context value, label or note in bytes.
pub const MAX_TEXT_BYTES: usize = 16 * 1024;

/// What the engine knows about an exchange beyond its bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// `http`, `https`, `ws` or `wss`.
    pub scheme: Option<String>,
    /// Name or address that the connection was opened to. A `Host` header may say otherwise.
    pub host: Option<String>,
    /// Port that the connection was opened to.
    pub port: Option<u16>,
    /// Protocol, such as `http/1.1` or `http/2`.
    pub protocol: Option<String>,
    /// TLS version, such as `1.3`. Missing on a plain connection.
    pub tls: Option<String>,
    /// Address of the target.
    pub ip: Option<IpAddr>,
    /// Program that sent the request.
    pub process: Option<String>,
    /// Device that sent the request.
    pub device: Option<String>,
    /// Who caused it, such as `browser`, `user` or `agent`.
    pub source: Option<String>,
    /// Identity that was used.
    pub identity: Option<String>,
    /// Role of the identity.
    pub role: Option<String>,
    /// Tenant of the identity.
    pub tenant: Option<String>,
    /// Run that produced the exchange.
    pub run: Option<RunId>,
    /// Whether the target was in scope.
    pub in_scope: Option<bool>,
    /// Exchange whose response redirected here. It may have been removed since.
    pub redirected_from: Option<ExchangeId>,
}

/// An exchange to be stored.
#[derive(Debug)]
pub struct NewExchange {
    /// When the request was sent.
    pub started: Timestamp,
    /// Time from sending the request to the end of the response.
    pub duration: Option<Duration>,
    /// What the engine knows about it.
    pub context: Context,
    /// How it was carried, when that is known. See
    /// [`Project::set_connection`](crate::Project::set_connection).
    pub connection: Option<ConnectionDetails>,
    /// The request.
    pub request: StoredMessage,
    /// The response, when it is already known. See
    /// [`Project::set_response`](crate::Project::set_response).
    pub response: Option<StoredMessage>,
}

/// Who acted, as recorded in the project.
///
/// SECURITY: this is a separate type because an [`Actor`] can only be created by the engine for a
/// live connection. A name read from a file proves nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedActor {
    /// `user`, `script`, `pack`, `agent` or `mcp_client`.
    pub kind: String,
    /// Name or identifier, when the kind has one.
    pub name: Option<String>,
}

/// A stored exchange with everything the traffic table shows. Its messages are read separately.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exchange {
    /// Stable identifier.
    pub id: ExchangeId,
    /// Its place in the order of capture. Later ones have a higher number. It is no count: a number
    /// is never used twice, and a cleanup leaves gaps.
    pub number: u64,
    /// When it was stored.
    pub created: Timestamp,
    /// When its response, streams, color or labels last changed.
    pub changed: Timestamp,
    /// Who made the last change.
    pub actor: RecordedActor,
    /// When the request was sent.
    pub started: Timestamp,
    /// Time to the end of the response.
    pub duration: Option<Duration>,
    /// What the engine knew.
    pub context: Context,
    /// Color mark.
    pub color: Option<String>,
    /// Request method. Bytes that are not text appear as `U+FFFD` here and in the fields below.
    pub method: String,
    /// Path without the query string.
    pub path: String,
    /// Query string without the question mark.
    pub query: Option<String>,
    /// Content type of the request, with its parameters.
    pub request_type: Option<String>,
    /// Size of the request body as it was sent.
    pub request_size: u64,
    /// Whether the request carries credentials.
    pub has_credentials: bool,
    /// gRPC method, as `package.Service/Method`.
    pub grpc_method: Option<String>,
    /// Response status.
    pub status: Option<u16>,
    /// Content type of the response, with its parameters.
    pub response_type: Option<String>,
    /// Size of the response body as it was received.
    pub response_size: Option<u64>,
    /// Where the response redirects to.
    pub redirect: Option<String>,
    /// Title of an HTML response. It appears once the exchange is indexed.
    pub title: Option<String>,
}

/// What a label says. An exchange can carry any number of each kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LabelKind {
    /// A tag.
    Tag,
    /// A comment.
    Comment,
    /// A collection that holds the exchange.
    Collection,
    /// A traffic rule that changed the exchange.
    Rule,
    /// A pack check, such as `WEB-C01`.
    Check,
    /// State of a linked finding.
    Finding,
    /// Coverage state.
    Coverage,
    /// What an imported file says about the exchange. Unlike a comment, no person wrote it.
    Imported,
}

/// Label that the index fills in from the request body.
pub(crate) const GRAPHQL: &str = "graphql.operation";

impl LabelKind {
    /// Name in the database and in queries.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Tag => "tag",
            Self::Comment => "comment",
            Self::Collection => "collection",
            Self::Rule => "rule",
            Self::Check => "check",
            Self::Finding => "finding",
            Self::Coverage => "coverage",
            Self::Imported => "imported",
        }
    }
}

/// One side of an exchange.
///
/// Traffic can be changed on its way through the proxy. The first two sides are then what each end
/// wrote, and the other two are what the opposite end got. They are stored only when they differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// The request as its author wrote it.
    Request,
    /// The response as the target sent it.
    Response,
    /// The request as it was sent, when that is not [`Side::Request`].
    Sent,
    /// The response as the client got it, when that is not [`Side::Response`].
    Delivered,
}

impl Side {
    const fn code(self) -> i64 {
        match self {
            Self::Request => 0,
            Self::Response => 1,
            Self::Sent => 2,
            Self::Delivered => 3,
        }
    }
}

/// What became known after an exchange was stored. See
/// [`Project::complete_exchange`](crate::Project::complete_exchange).
#[derive(Debug, Default)]
pub struct Completion {
    /// Time from sending the request to the end of the response.
    pub duration: Option<Duration>,
    /// TLS version. `None` keeps what was stored.
    pub tls: Option<String>,
    /// Address of the target. `None` keeps what was stored.
    pub ip: Option<IpAddr>,
    /// How it was carried.
    pub connection: Option<ConnectionDetails>,
    /// The request with its body, when only its head was stored because the body still arrived
    /// ([`MessageWriter::unfinished`](crate::MessageWriter::unfinished)).
    pub request: Option<StoredMessage>,
    /// The response of the target.
    pub response: Option<StoredMessage>,
    /// The request as it was sent, when that is not what was stored.
    pub sent: Option<StoredMessage>,
    /// The response that the client got, when that is not the one of the target.
    pub delivered: Option<StoredMessage>,
}

pub(crate) fn actor_text(actor: &Actor) -> Result<String> {
    serde_json::to_string(actor)
        .map_err(|error| StoreError::Damaged(format!("cannot record the actor: {error}")))
}

pub(crate) fn read_actor(text: &str) -> Result<RecordedActor> {
    #[derive(Deserialize)]
    struct Stored {
        kind: String,
        #[serde(alias = "run", alias = "client")]
        name: Option<String>,
    }
    let stored: Stored = serde_json::from_str(text)
        .map_err(|_| StoreError::Damaged("an actor cannot be read".into()))?;
    Ok(RecordedActor {
        kind: stored.kind,
        name: stored.name,
    })
}

pub(crate) fn check_text(what: &'static str, text: &str) -> Result<()> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(StoreError::TooLarge {
            what,
            limit: MAX_TEXT_BYTES as u64,
        });
    }
    Ok(())
}

impl Context {
    fn check(&self) -> Result<()> {
        [
            &self.scheme,
            &self.host,
            &self.protocol,
            &self.tls,
            &self.process,
            &self.device,
            &self.source,
            &self.identity,
            &self.role,
            &self.tenant,
        ]
        .into_iter()
        .flatten()
        .try_for_each(|text| check_text("a context value", text))
    }
}

pub(crate) fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn to_u64(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn to_millis(duration: Option<Duration>) -> Option<i64> {
    duration.map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

/// Size of the body on the wire, including bytes that were not stored.
fn body_wire_size(message: &StoredMessage) -> i64 {
    let head = u64::try_from(message.head.len()).unwrap_or(u64::MAX);
    to_i64(message.wire_size.saturating_sub(head))
}

/// The form of a text that sorts and compares as the query language defines.
fn key(text: &str) -> String {
    String::from_utf8_lossy(&rawbyte_query::matching::fold(text.as_bytes())).into_owned()
}

/// Adds an exchange and queues it for indexing. Returns its position.
pub(crate) fn insert(
    transaction: &Transaction<'_>,
    id: ExchangeId,
    exchange: &NewExchange,
    actor: &str,
) -> Result<i64> {
    let context = &exchange.context;
    context.check()?;
    let connection = exchange
        .connection
        .as_ref()
        .map(ConnectionDetails::stored)
        .transpose()?;
    let now = Timestamp::now().as_millis();
    let request = request_fields(Head::new(&exchange.request.head));
    transaction
        .prepare_cached(
            "INSERT INTO exchanges (
                id, created, changed, actor, started, duration_ms, scheme, host, port, protocol,
                tls, ip, process, device, source, identity, role, tenant, run, in_scope,
                method, path, query, request_type, request_size, auth, grpc_method, path_key,
                redirected_from, connection, host_key, method_key
             ) VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31)",
        )?
        .execute(params![
            id.to_string(),
            now,
            actor,
            exchange.started.as_millis(),
            to_millis(exchange.duration),
            context.scheme,
            context.host,
            context.port,
            context.protocol,
            context.tls,
            context.ip.map(|ip| ip.to_canonical().to_string()),
            context.process,
            context.device,
            context.source,
            context.identity,
            context.role,
            context.tenant,
            context.run.map(|run| run.to_string()),
            context.in_scope,
            request.method,
            request.path,
            request.query,
            request.content_type,
            body_wire_size(&exchange.request),
            request.has_credentials,
            request.grpc_method,
            key(&request.path),
            context.redirected_from.map(|id| id.to_string()),
            connection,
            context.host.as_deref().map(key),
            key(&request.method),
        ])?;
    let seq = transaction.last_insert_rowid();
    insert_message(
        transaction,
        seq,
        Side::Request,
        &exchange.request,
        now,
        actor,
    )?;
    if let Some(response) = &exchange.response {
        add_response(transaction, seq, response, now, actor)?;
    }
    queue(transaction, seq)?;
    Ok(seq)
}

/// Adds the response to an exchange that has none.
pub(crate) fn insert_response(
    transaction: &Transaction<'_>,
    seq: i64,
    response: &StoredMessage,
    duration: Option<Duration>,
    actor: &str,
) -> Result<()> {
    let is_stored = transaction
        .prepare_cached("SELECT 1 FROM messages WHERE exchange = ?1 AND side = 1")?
        .exists([seq])?;
    if is_stored {
        return Err(StoreError::AlreadyStored("the response"));
    }
    let now = Timestamp::now().as_millis();
    add_response(transaction, seq, response, now, actor)?;
    transaction
        .prepare_cached(
            "UPDATE exchanges SET duration_ms = coalesce(?2, duration_ms) WHERE seq = ?1",
        )?
        .execute(params![seq, to_millis(duration)])?;
    touch(transaction, seq, now, actor)?;
    queue(transaction, seq)
}

/// Adds everything that was missing, in one step.
pub(crate) fn complete(
    transaction: &Transaction<'_>,
    seq: i64,
    completion: &Completion,
    actor: &str,
) -> Result<()> {
    check_text("the TLS version", completion.tls.as_deref().unwrap_or(""))?;
    let connection = completion
        .connection
        .as_ref()
        .map(ConnectionDetails::stored)
        .transpose()?;
    let now = Timestamp::now().as_millis();
    if let Some(request) = &completion.request {
        add_request_body(transaction, seq, request, now, actor)?;
    }
    for (side, what, message) in [
        (Side::Response, "the response", &completion.response),
        (Side::Sent, "the sent request", &completion.sent),
        (
            Side::Delivered,
            "the delivered response",
            &completion.delivered,
        ),
    ] {
        let Some(message) = message else { continue };
        let is_stored = transaction
            .prepare_cached("SELECT 1 FROM messages WHERE exchange = ?1 AND side = ?2")?
            .exists(params![seq, side.code()])?;
        if is_stored {
            return Err(StoreError::AlreadyStored(what));
        }
        if side == Side::Response {
            add_response(transaction, seq, message, now, actor)?;
        } else {
            insert_message(transaction, seq, side, message, now, actor)?;
        }
    }
    transaction
        .prepare_cached(
            "UPDATE exchanges SET duration_ms = coalesce(?2, duration_ms), tls = coalesce(?3, tls),
                ip = coalesce(?4, ip), connection = coalesce(?5, connection) WHERE seq = ?1",
        )?
        .execute(params![
            seq,
            to_millis(completion.duration),
            completion.tls,
            completion.ip.map(|ip| ip.to_canonical().to_string()),
            connection,
        ])?;
    touch(transaction, seq, now, actor)?;
    queue(transaction, seq)
}

/// Puts a request with its body in the place of its head.
///
/// SECURITY: a stored message never changes. So this works only while there is nothing but the head,
/// marked as not whole, and only for exactly the same head.
fn add_request_body(
    transaction: &Transaction<'_>,
    seq: i64,
    request: &StoredMessage,
    now: i64,
    actor: &str,
) -> Result<()> {
    let removed = transaction
        .prepare_cached(
            "DELETE FROM messages WHERE exchange = ?1 AND side = ?2 AND completeness = ?3
                AND body IS NULL AND wire_size = length(head) AND head = ?4",
        )?
        .execute(params![
            seq,
            Side::Request.code(),
            Completeness::Interrupted.code(),
            request.head,
        ])?;
    if removed == 0 {
        return Err(StoreError::AlreadyStored("the request"));
    }
    insert_message(transaction, seq, Side::Request, request, now, actor)?;
    transaction
        .prepare_cached("UPDATE exchanges SET request_size = ?2 WHERE seq = ?1")?
        .execute(params![seq, body_wire_size(request)])?;
    Ok(())
}

fn add_response(
    transaction: &Transaction<'_>,
    seq: i64,
    response: &StoredMessage,
    now: i64,
    actor: &str,
) -> Result<()> {
    insert_message(transaction, seq, Side::Response, response, now, actor)?;
    let fields = response_fields(Head::new(&response.head));
    transaction
        .prepare_cached(
            "UPDATE exchanges SET status = ?2, response_type = ?3, response_size = ?4,
                redirect = ?5, response_type_key = ?6 WHERE seq = ?1",
        )?
        .execute(params![
            seq,
            fields.status,
            fields.content_type,
            body_wire_size(response),
            fields.redirect,
            fields.content_type.as_deref().map(key),
        ])?;
    Ok(())
}

fn insert_message(
    transaction: &Transaction<'_>,
    seq: i64,
    side: Side,
    message: &StoredMessage,
    now: i64,
    actor: &str,
) -> Result<()> {
    let body = message.body();
    insert_body(transaction, message.body.as_ref(), now, actor)?;
    transaction
        .prepare_cached(
            "INSERT INTO messages (exchange, side, created, changed, actor, head, body, body_size,
                wire_size, completeness) VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?
        .execute(params![
            seq,
            side.code(),
            now,
            actor,
            message.head,
            body.map(|body| *body.hash.as_bytes()),
            body.map_or(0, |body| to_i64(body.size)),
            to_i64(message.wire_size),
            message.completeness.code(),
        ])?;
    Ok(())
}

/// Records that the project refers to a body, along with its content when it is small.
pub(crate) fn insert_body(
    transaction: &Transaction<'_>,
    stored: Option<&StoredBody>,
    now: i64,
    actor: &str,
) -> Result<()> {
    let Some(stored) = stored else {
        return Ok(());
    };
    let small = stored.small();
    let added = transaction
        .prepare_cached(
            "INSERT INTO bodies (hash, size, created, changed, actor, is_compressed, content)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6) ON CONFLICT (hash) DO NOTHING",
        )?
        .execute(params![
            stored.body.hash.as_bytes(),
            to_i64(stored.body.size),
            now,
            actor,
            small.is_none_or(|small| small.is_compressed),
            small.map(|small| &small.content),
        ])?;
    if added == 0 {
        stored.repair(transaction)?;
    }
    Ok(())
}

/// Records a change. The time always grows, even within one millisecond, because a cleanup compares
/// it to notice changes since its preview.
pub(crate) fn touch(transaction: &Transaction<'_>, seq: i64, now: i64, actor: &str) -> Result<()> {
    transaction
        .prepare_cached(
            "UPDATE exchanges SET changed = max(?2, changed + 1), actor = ?3 WHERE seq = ?1",
        )?
        .execute(params![seq, now, actor])?;
    Ok(())
}

/// Marks an exchange as newer than its index entry.
pub(crate) fn queue(transaction: &Transaction<'_>, seq: i64) -> Result<()> {
    transaction
        .prepare_cached(
            "INSERT INTO index_queue (exchange) VALUES (?1) ON CONFLICT (exchange) DO NOTHING",
        )?
        .execute([seq])?;
    Ok(())
}

/// Position of an exchange, or the reason why it is not there.
pub(crate) fn find(connection: &Connection, id: ExchangeId) -> Result<i64> {
    let text = id.to_string();
    let found = connection
        .prepare_cached("SELECT seq FROM exchanges WHERE id = ?1")?
        .query_row([&text], |row| row.get(0))
        .optional()?;
    match found {
        Some(seq) => Ok(seq),
        None => Err(missing(connection, text)?),
    }
}

/// Why an object is not there: it was cleaned up, or it never existed.
pub(crate) fn missing(connection: &Connection, id: String) -> Result<StoreError> {
    let removed: Option<(i64, String)> = connection
        .prepare_cached("SELECT created, reason FROM removed WHERE id = ?1")?
        .query_row([&id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    Ok(match removed {
        Some((when, reason)) => StoreError::Removed {
            id,
            when: Timestamp::from_millis(when),
            reason,
        },
        None => StoreError::NotFound(id),
    })
}

/// Columns read by [`from_row`], in its order.
pub(crate) const COLUMNS: &str = "e.seq, e.id, e.created, e.changed, e.actor, e.started, \
    e.duration_ms, e.scheme, e.host, e.port, e.protocol, e.tls, e.ip, e.process, e.device, \
    e.source, e.identity, e.role, e.tenant, e.run, e.in_scope, e.color, e.method, e.path, \
    e.query, e.request_type, e.request_size, e.auth, e.grpc_method, e.status, e.response_type, \
    e.response_size, e.redirect, e.title, e.redirected_from";

pub(crate) fn from_row(row: &Row<'_>) -> Result<(i64, Exchange)> {
    let damaged = |what: &str| StoreError::Damaged(format!("{what} of an exchange cannot be read"));
    let id: String = row.get(1)?;
    let ip: Option<String> = row.get(12)?;
    let run: Option<String> = row.get(19)?;
    let redirected_from: Option<String> = row.get(34)?;
    let exchange = Exchange {
        id: id.parse().map_err(|_| damaged("the identifier"))?,
        number: to_u64(row.get(0)?),
        created: Timestamp::from_millis(row.get(2)?),
        changed: Timestamp::from_millis(row.get(3)?),
        actor: read_actor(&row.get::<_, String>(4)?)?,
        started: Timestamp::from_millis(row.get(5)?),
        duration: row
            .get::<_, Option<i64>>(6)?
            .map(|millis| Duration::from_millis(to_u64(millis))),
        context: Context {
            scheme: row.get(7)?,
            host: row.get(8)?,
            port: row.get(9)?,
            protocol: row.get(10)?,
            tls: row.get(11)?,
            ip: ip
                .map(|ip| ip.parse().map_err(|_| damaged("the address")))
                .transpose()?,
            process: row.get(13)?,
            device: row.get(14)?,
            source: row.get(15)?,
            identity: row.get(16)?,
            role: row.get(17)?,
            tenant: row.get(18)?,
            run: run
                .map(|run| run.parse().map_err(|_| damaged("the run")))
                .transpose()?,
            in_scope: row.get(20)?,
            redirected_from: redirected_from
                .map(|id| id.parse().map_err(|_| damaged("the redirect")))
                .transpose()?,
        },
        color: row.get(21)?,
        method: row.get(22)?,
        path: row.get(23)?,
        query: row.get(24)?,
        request_type: row.get(25)?,
        request_size: to_u64(row.get(26)?),
        has_credentials: row.get(27)?,
        grpc_method: row.get(28)?,
        status: row.get(29)?,
        response_type: row.get(30)?,
        response_size: row.get::<_, Option<i64>>(31)?.map(to_u64),
        redirect: row.get(32)?,
        title: row.get(33)?,
    };
    Ok((row.get(0)?, exchange))
}

pub(crate) fn load(connection: &Connection, seq: i64) -> Result<Exchange> {
    let sql = format!("SELECT {COLUMNS} FROM exchanges e WHERE e.seq = ?1");
    let mut statement = connection.prepare_cached(&sql)?;
    let mut rows = statement.query([seq])?;
    match rows.next()? {
        Some(row) => Ok(from_row(row)?.1),
        None => Err(StoreError::NotFound(format!("exchange {seq}"))),
    }
}

pub(crate) fn load_message(
    connection: &Connection,
    seq: i64,
    side: Side,
) -> Result<Option<Message>> {
    let mut statement = connection.prepare_cached(
        "SELECT head, body, body_size, wire_size, completeness, created FROM messages
         WHERE exchange = ?1 AND side = ?2",
    )?;
    let mut rows = statement.query(params![seq, side.code()])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    Ok(Some(Message {
        head: row.get(0)?,
        body: body_ref(row.get(1)?, row.get(2)?),
        wire_size: to_u64(row.get(3)?),
        completeness: Completeness::from_code(row.get(4)?)
            .ok_or_else(|| StoreError::Damaged("a message has an unknown state".into()))?,
        created: Timestamp::from_millis(row.get(5)?),
    }))
}

pub(crate) fn body_ref(hash: Option<[u8; 32]>, size: i64) -> Option<BodyRef> {
    hash.map(|hash| BodyRef {
        hash: BodyHash::from_bytes(hash),
        size: to_u64(size),
    })
}

/// Labels of an exchange as field and value, in the order they were added.
pub(crate) fn load_labels(connection: &Connection, seq: i64) -> Result<Vec<(String, String)>> {
    let mut statement = connection
        .prepare_cached("SELECT field, value FROM labels WHERE exchange = ?1 ORDER BY id")?;
    let rows = statement.query_map([seq], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Compares the parsed columns of an exchange with its exact bytes.
pub(crate) fn check_derived(connection: &Connection, seq: i64) -> Result<Option<&'static str>> {
    let exchange = load(connection, seq)?;
    let Some(request) = load_message(connection, seq, Side::Request)? else {
        return Ok(Some("has no request"));
    };
    let has_right_keys = connection
        .prepare_cached(
            "SELECT 1 FROM exchanges WHERE seq = ?1 AND path_key = ?2 AND method_key = ?3
                AND host_key IS ?4 AND response_type_key IS ?5",
        )?
        .exists(params![
            seq,
            key(&exchange.path),
            key(&exchange.method),
            exchange.context.host.as_deref().map(key),
            exchange.response_type.as_deref().map(key),
        ])?;
    let response = load_message(connection, seq, Side::Response)?;
    let body_size = |message: &Message| {
        let head = u64::try_from(message.head.len()).unwrap_or(u64::MAX);
        message.wire_size.saturating_sub(head)
    };
    let sizes = (body_size(&request), response.as_ref().map(body_size));
    let answered = response.map_or_default(|response| response_fields(response.parsed()));
    let stored_sizes = (exchange.request_size, exchange.response_size);
    let stored_request = RequestFields {
        method: exchange.method,
        path: exchange.path,
        query: exchange.query,
        content_type: exchange.request_type,
        has_credentials: exchange.has_credentials,
        grpc_method: exchange.grpc_method,
    };
    let stored_response = ResponseFields {
        status: exchange.status,
        content_type: exchange.response_type,
        redirect: exchange.redirect,
    };
    let is_same = request_fields(request.parsed()) == stored_request
        && answered == stored_response
        && sizes == stored_sizes
        && has_right_keys;
    Ok((!is_same).then_some("has parsed fields that differ from its exact bytes"))
}
