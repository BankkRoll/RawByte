//! Looks closer at stored exchanges: how they were carried, single headers and text in a message.

use std::{io::Read, time::Duration};

use rawbyte_core::{Timestamp, Untrusted, id::ExchangeId};
use rawbyte_store::{
    Cancel, Exchange, LabelKind, Message, Reader, RedirectStep, Side, StoreError, TlsFacts,
};

use super::{
    prelude::*,
    shapes::labels_of,
    traffic::{CancelOnDrop, MAX_DECODED, SideInput},
};
use crate::find::{Finder, Reading, Stop};

// Details

/// Input of reading how an exchange was carried.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DetailsInput {
    /// The exchange.
    id: ExchangeId,
}

/// How an exchange was carried. A null value was not recorded, unless its text says otherwise.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct DetailsOutput {
    /// Whether the connection was protected.
    is_encrypted: Option<bool>,
    /// Whether an earlier request had already used the connection.
    is_reused: Option<bool>,
    /// When each step was done.
    timings: Option<TimingsOutput>,
    /// How it ended: `complete`, `interrupted`, `dropped` or `failed`. Null while it runs, or when
    /// the engine stopped before its end.
    outcome: Option<String>,
    /// The parts that a target or another program wrote.
    traffic: Untrusted<DetailsText>,
}

/// Milliseconds from the start of the exchange to each step.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct TimingsOutput {
    connected: Option<u64>,
    secured: Option<u64>,
    first_sent: Option<u64>,
    last_sent: Option<u64>,
    first_received: Option<u64>,
    finished: Option<u64>,
}

/// Details that somebody else could have chosen.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct DetailsText {
    /// Protocol, such as `http/2`.
    protocol: Option<String>,
    /// Address of the target.
    ip: Option<String>,
    /// Program that sent the request.
    process: Option<String>,
    /// Device that sent the request.
    device: Option<String>,
    /// The `Referer` header of the request.
    referrer: Option<String>,
    /// What an imported file says about the exchange.
    imported: Vec<String>,
    /// The protected connection.
    tls: Option<TlsOutput>,
    /// The recorded chain in order, with this exchange in it. Empty without redirects.
    redirects: Vec<RedirectOutput>,
    /// Why it did not complete.
    failure: Option<String>,
    /// Status codes of the responses before the final one, such as 103.
    interim: Vec<u16>,
    /// Fields after the body of the response, at most 8.
    trailers: Vec<FieldOutput>,
    /// Set when it was outside the scope, so that nothing else of it was read.
    outside: Option<OutsideOutput>,
}

/// One field after a body.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct FieldOutput {
    name: String,
    value: String,
}

/// What is known about browsing outside the scope.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct OutsideOutput {
    /// Why it was not read.
    reason: String,
    /// Method, if it was not encrypted.
    method: Option<String>,
    /// Status, if it was not encrypted.
    status: Option<u16>,
}

/// What the handshake agreed on.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct TlsOutput {
    version: Option<String>,
    cipher: Option<String>,
    key_exchange: Option<String>,
    /// Protocol that the server agreed to, such as `h2`.
    protocol: Option<String>,
    /// Whether the handshake carried the server name.
    sent_name: Option<bool>,
    /// Name that the certificate was issued to.
    subject: Option<String>,
    /// Hosts and addresses that the certificate is for, at most 16.
    names: Option<Vec<String>>,
    issuer: Option<String>,
    valid_from: Option<Timestamp>,
    valid_until: Option<Timestamp>,
    /// Problems of the certificate. Empty after a check without a problem, null without a check.
    problems: Option<Vec<String>>,
    /// Whether the connection went on despite the problems, because the person accepts any
    /// certificate of this host.
    accepted_by_choice: Option<bool>,
}

/// One step of a chain of redirects.
#[derive(Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct RedirectOutput {
    /// Null when no such exchange is stored.
    id: Option<ExchangeId>,
    status: Option<u16>,
    /// Address of the exchange, or the target of a redirect as the response wrote it. Null when
    /// the exchange was removed.
    url: Option<String>,
}

pub(crate) struct Details(pub(crate) Arc<Engine>);

impl Command for Details {
    type Input = DetailsInput;
    type Work = ExchangeId;
    type Output = DetailsOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.details",
            "Read timing, TLS, redirects and origin of one exchange.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("traffic_details")
    }

    async fn prepare(
        &self,
        input: &DetailsInput,
        _: &Caller,
    ) -> Result<(Action, ExchangeId), CommandError> {
        let action = reading("Read how one exchange was carried.").body(input.id.to_string());
        Ok((action, input.id))
    }

    async fn run(
        &self,
        id: ExchangeId,
        context: Context,
    ) -> Result<Outcome<DetailsOutput>, CommandError> {
        let project = self.0.project(context.caller())?;
        let output = project
            .storage
            .read(move |reader| read_details(reader, id))
            .await
            .map_err(|error| self.0.failed("the details cannot be read", &error))?;
        Ok(Outcome::new(output, "Read the details of the exchange.").object(id))
    }
}

/// Longest header value and address in an answer, in bytes.
const MAX_VALUE: usize = 8 * 1024;

fn read_details(reader: &Reader, id: ExchangeId) -> Result<DetailsOutput, StoreError> {
    let exchange = reader.exchange(id)?;
    let connection = reader.connection(id)?.unwrap_or_default();
    let referrer = reader
        .message(id, Side::Request)?
        .and_then(|request| header_value(&request, "referer", MAX_VALUE));
    let redirects = redirects_of(reader.redirects(id)?);
    let imported = labels_of(&reader.labels(id)?, LabelKind::Imported.name());
    let context = exchange.context;
    let is_encrypted = match context.scheme.as_deref() {
        Some("https" | "wss") => Some(true),
        Some("http" | "ws") => Some(false),
        _ => context.tls.is_some().then_some(true),
    };
    let tls = (context.tls.is_some() || connection.tls.is_some()).then(|| {
        let TlsFacts {
            cipher,
            key_exchange,
            protocol,
            sent_name,
            certificate,
        } = connection.tls.unwrap_or_default();
        let certificate = certificate.unwrap_or_default();
        TlsOutput {
            version: context.tls,
            cipher,
            key_exchange,
            protocol,
            sent_name,
            subject: certificate.subject,
            names: certificate.names,
            issuer: certificate.issuer,
            valid_from: certificate.valid_from,
            valid_until: certificate.valid_until,
            problems: certificate.problems,
            accepted_by_choice: certificate.accepted_by_choice,
        }
    });
    Ok(DetailsOutput {
        is_encrypted,
        is_reused: connection.is_reused,
        outcome: connection.outcome,
        timings: connection.timings.map(|timings| TimingsOutput {
            connected: timings.connected,
            secured: timings.secured,
            first_sent: timings.first_sent,
            last_sent: timings.last_sent,
            first_received: timings.first_received,
            finished: timings.finished,
        }),
        traffic: Untrusted::new(DetailsText {
            protocol: context.protocol,
            ip: context.ip.map(|ip| ip.to_string()),
            process: context.process,
            device: context.device,
            referrer,
            imported,
            tls,
            redirects,
            failure: connection.failure,
            interim: connection.interim,
            trailers: connection
                .trailers
                .into_iter()
                .map(|(name, value)| FieldOutput { name, value })
                .collect(),
            outside: connection.outside.map(|facts| OutsideOutput {
                reason: facts.reason,
                method: facts.method,
                status: facts.status,
            }),
        }),
    })
}

fn redirects_of(chain: Vec<RedirectStep>) -> Vec<RedirectOutput> {
    let mut steps: Vec<_> = Vec::new();
    let mut target = None;
    for step in chain {
        steps.push(match step {
            RedirectStep::Stored(exchange) => {
                target = exchange
                    .redirect
                    .as_ref()
                    .filter(|_| exchange.status.is_some_and(|status| status / 100 == 3))
                    .map(|target| shown(target.as_bytes(), MAX_VALUE));
                RedirectOutput {
                    id: Some(exchange.id),
                    status: exchange.status,
                    url: Some(shown(address(&exchange).as_bytes(), MAX_VALUE)),
                }
            }
            RedirectStep::Removed(_) => RedirectOutput {
                id: None,
                status: None,
                url: None,
            },
        });
    }
    // The last response redirects as well, but no stored exchange followed it.
    if let Some(url) = target {
        steps.push(RedirectOutput {
            id: None,
            status: None,
            url: Some(url),
        });
    }
    if steps.len() > 1 { steps } else { Vec::new() }
}

fn address(exchange: &Exchange) -> String {
    let context = &exchange.context;
    let mut address = String::new();
    if let Some(scheme) = &context.scheme {
        address.push_str(scheme);
        address.push_str("://");
    }
    if let Some(host) = &context.host {
        // An address with colons would otherwise run into the port.
        if host.contains(':') && !host.starts_with('[') {
            address.push('[');
            address.push_str(host);
            address.push(']');
        } else {
            address.push_str(host);
        }
    }
    let usual = match context.scheme.as_deref() {
        Some("https" | "wss") => Some(443),
        Some("http" | "ws") => Some(80),
        _ => None,
    };
    if let Some(port) = context.port.filter(|port| Some(*port) != usual) {
        address.push(':');
        address.push_str(&port.to_string());
    }
    address.push_str(&exchange.path);
    if let Some(query) = &exchange.query {
        address.push('?');
        address.push_str(query);
    }
    address
}

// Headers

const MAX_ROWS: usize = 500;
const MAX_COLUMNS: usize = 8;
const MAX_NAME: usize = 256;
/// Longest value of a cell. Together with the limits above an answer stays below 4 MiB.
const MAX_CELL: usize = 256;

/// Input of reading header values for a table.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeadersInput {
    /// The exchanges, at most 500.
    exchanges: Vec<ExchangeId>,
    /// The headers, at most 8.
    columns: Vec<ColumnInput>,
}

/// Names one header.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ColumnInput {
    /// Which message.
    side: SideInput,
    /// Header name, compared without case.
    name: String,
}

/// Header values.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct HeadersOutput {
    /// One list per exchange in the order of the input, with one value per column. A repeated
    /// header is joined with commas. Values are cut after 256 bytes and then end with `…`.
    /// Control characters are replaced. A missing header or exchange gives null.
    values: Untrusted<Vec<Vec<Option<String>>>>,
}

pub(crate) struct Headers(pub(crate) Arc<Engine>);

impl Command for Headers {
    type Input = HeadersInput;
    type Work = (Vec<ExchangeId>, Vec<ColumnInput>);
    type Output = HeadersOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.headers",
            "Read single headers of many exchanges, shortened for a table.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &HeadersInput,
        _: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        if input.exchanges.len() > MAX_ROWS {
            return Err(invalid(format!("Name at most {MAX_ROWS} exchanges.")));
        }
        if input.columns.is_empty() || input.columns.len() > MAX_COLUMNS {
            return Err(invalid(format!("Name 1 to {MAX_COLUMNS} headers.")));
        }
        if input
            .columns
            .iter()
            .any(|column| column.name.is_empty() || column.name.len() > MAX_NAME)
        {
            return Err(invalid(format!("A header name has 1 to {MAX_NAME} bytes.")));
        }
        let work = (input.exchanges.clone(), input.columns.clone());
        Ok((reading("Read headers of stored exchanges."), work))
    }

    async fn run(
        &self,
        (exchanges, columns): Self::Work,
        context: Context,
    ) -> Result<Outcome<HeadersOutput>, CommandError> {
        let project = self.0.project(context.caller())?;
        let cancel = Cancel::new();
        let _stop = CancelOnDrop(cancel.clone());
        let values = project.storage.read(move |reader| {
            exchanges
                .iter()
                .map(|id| {
                    if cancel.is_cancelled() {
                        return Err(StoreError::Interrupted);
                    }
                    cells(reader, *id, &columns)
                })
                .collect::<Result<Vec<_>, _>>()
        });
        let values = tokio::select! {
            values = values => {
                values.map_err(|error| self.0.failed("the headers cannot be read", &error))?
            }
            () = context.cancelled() => return Err(stopped()),
        };
        let summary = format!("Read headers of {} exchanges.", values.len());
        let output = HeadersOutput {
            values: Untrusted::new(values),
        };
        Ok(Outcome::new(output, summary))
    }
}

fn cells(
    reader: &Reader,
    id: ExchangeId,
    columns: &[ColumnInput],
) -> Result<Vec<Option<String>>, StoreError> {
    let read = |side| {
        let is_needed = columns.iter().any(|column| Side::from(column.side) == side);
        if !is_needed {
            return Ok(None);
        }
        match reader.message(id, side) {
            // A cleanup can remove an exchange while the table still shows it.
            Err(StoreError::NotFound(_) | StoreError::Removed { .. }) => Ok(None),
            result => result,
        }
    };
    let (request, response) = (read(Side::Request)?, read(Side::Response)?);
    let (sent, delivered) = (read(Side::Sent)?, read(Side::Delivered)?);
    Ok(columns
        .iter()
        .map(|column| {
            let message = match column.side {
                SideInput::Request => request.as_ref(),
                SideInput::Response => response.as_ref(),
                SideInput::Sent => sent.as_ref(),
                SideInput::Delivered => delivered.as_ref(),
            };
            message.and_then(|message| header_value(message, &column.name, MAX_CELL))
        })
        .collect())
}

/// Every value of a header in one text of at most `limit` bytes.
fn header_value(message: &Message, name: &str, limit: usize) -> Option<String> {
    let mut joined: Option<Vec<u8>> = None;
    for header in message.parsed().headers() {
        if !header
            .name
            .trim_ascii()
            .eq_ignore_ascii_case(name.trim().as_bytes())
        {
            continue;
        }
        let value = joined.get_or_insert_default();
        if !value.is_empty() {
            value.extend_from_slice(b", ");
        }
        value.extend_from_slice(&header.value);
        if value.len() > limit {
            break;
        }
    }
    joined.map(|value| shown(&value, limit))
}

/// Bytes as text without control characters, cut after `limit` bytes.
fn shown(bytes: &[u8], limit: usize) -> String {
    const CUT: char = '…';
    // Text of this many bytes always fills the limit, so a long value is not converted whole.
    let start = bytes.get(..limit.saturating_add(4)).unwrap_or(bytes);
    let mut text = String::new();
    for character in String::from_utf8_lossy(start).chars() {
        let character = if character.is_control() {
            char::REPLACEMENT_CHARACTER
        } else {
            character
        };
        let length = text.len().saturating_add(character.len_utf8());
        if length > limit.saturating_sub(CUT.len_utf8()) {
            text.push(CUT);
            break;
        }
        text.push(character);
    }
    text
}

// Finding

const MAX_MATCHES: u32 = 10_000;
const DEFAULT_MATCHES: u32 = 100;
/// Most bytes of a stored body that are searched.
const MAX_SEARCHED: u64 = 64 * 1024 * 1024;
/// Time for one search. The window stops waiting after ten seconds.
const FIND_TIME: Duration = Duration::from_secs(8);
const CHUNK: usize = 64 * 1024;

/// Input of finding text in one message.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FindInput {
    /// The exchange.
    id: ExchangeId,
    /// Which message.
    side: SideInput,
    /// Whether to undo compression and transfer coding of the body first.
    #[serde(default)]
    decoded: bool,
    /// Text or regular expression, at most 4096 bytes.
    pattern: String,
    /// Whether `pattern` is a regular expression. `^` and `$` match at lines, and `\b` knows
    /// ASCII words only.
    #[serde(default)]
    is_regex: bool,
    /// Whether upper and lower case differ.
    #[serde(default)]
    match_case: bool,
    /// Matches to return, at most 10000.
    limit: Option<u32>,
}

/// One place in a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct Place {
    /// First byte. Counting starts at the head, and the body follows it directly.
    offset: u64,
    /// Number of bytes.
    length: u64,
}

/// What was found.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct FindOutput {
    /// Places in order. They never overlap.
    matches: Vec<Place>,
    /// Whether there are more matches than the limit.
    more: bool,
    /// Whether everything after the last match was searched too. It was not when the time was
    /// over, the body is very large, or its encoding is damaged.
    is_whole: bool,
}

pub(crate) struct Find(pub(crate) Arc<Engine>);

impl Command for Find {
    type Input = FindInput;
    type Work = (FindInput, Finder);
    type Output = FindOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.find",
            "Find text or a regular expression in one message.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("traffic_find")
    }

    async fn prepare(
        &self,
        input: &FindInput,
        _: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let reading_as = Reading {
            is_regex: input.is_regex,
            match_case: input.match_case,
        };
        let finder = Finder::new(&input.pattern, reading_as)?;
        let action = reading("Find text in one message.").body(input.id.to_string());
        Ok((action, (input.clone(), finder)))
    }

    async fn run(
        &self,
        (input, finder): Self::Work,
        context: Context,
    ) -> Result<Outcome<FindOutput>, CommandError> {
        let project = self.0.project(context.caller())?;
        let cancel = Cancel::new();
        let _stop = CancelOnDrop(cancel.clone());
        let id = input.id;
        let search = project
            .storage
            .read(move |reader| Ok(find_in(reader, &input, &finder, &cancel)));
        let found = tokio::select! {
            found = search => {
                found.map_err(|error| self.0.failed("the message cannot be searched", &error))?
            }
            () = context.cancelled() => return Err(stopped()),
        };
        let output = found.map_err(|failure| match failure {
            Failure::Store(error) => self
                .0
                .failed("the message cannot be searched", &error.into()),
            Failure::Search(error) => error,
        })?;
        let summary = format!("Found {} places.", output.matches.len());
        Ok(Outcome::new(output, summary).object(id))
    }
}

enum Failure {
    Store(StoreError),
    Search(CommandError),
}

impl From<StoreError> for Failure {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

fn find_in(
    reader: &Reader,
    input: &FindInput,
    finder: &Finder,
    cancel: &Cancel,
) -> Result<FindOutput, Failure> {
    let stop = Stop::after(FIND_TIME, cancel);
    let nothing = FindOutput {
        matches: Vec::new(),
        more: false,
        is_whole: true,
    };
    // A removed exchange is an error, a missing response is not.
    let Some(message) = reader.message(input.id, input.side.into())? else {
        return Ok(nothing);
    };
    let (content, is_all) = content_of(reader, &message, input.decoded, cancel)?;
    let limit = input.limit.unwrap_or(DEFAULT_MATCHES).clamp(1, MAX_MATCHES);
    let found = finder
        .find(
            &content,
            usize::try_from(limit).unwrap_or(usize::MAX),
            &stop,
        )
        .map_err(Failure::Search)?;
    Ok(FindOutput {
        matches: found
            .matches
            .iter()
            .map(|place| Place {
                offset: count(place.start),
                length: count(place.len()),
            })
            .collect(),
        more: found.more,
        is_whole: is_all && !found.more && !found.is_late,
    })
}

/// The head and then the body, and whether that is everything.
fn content_of(
    reader: &Reader,
    message: &Message,
    decoded: bool,
    cancel: &Cancel,
) -> Result<(Vec<u8>, bool), StoreError> {
    let mut content = message.head.clone();
    let Some(body) = message.body else {
        return Ok((content, true));
    };
    if decoded {
        let body = reader.decoded_body(message, MAX_DECODED)?;
        content.extend_from_slice(&body.bytes);
        return Ok((content, body.is_whole));
    }
    let mut source = reader.bodies().open(body)?.take(MAX_SEARCHED);
    let mut chunk = vec![0; CHUNK];
    loop {
        if cancel.is_cancelled() {
            return Err(StoreError::Interrupted);
        }
        let length = source
            .read(&mut chunk)
            .map_err(|_| StoreError::BodyCorrupted(body.hash))?;
        if length == 0 {
            return Ok((content, body.size <= MAX_SEARCHED));
        }
        content.extend_from_slice(chunk.get(..length).unwrap_or_default());
    }
}

fn stopped() -> CommandError {
    CommandError::before_send(ErrorCode::Cancelled, "The search was stopped.")
}
