//! One stored exchange as the query language sees it.
//!
//! The index, the SQL and the final check of a search all read text from here, so they cannot
//! disagree about what an exchange contains.

use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
};

use rawbyte_query::{Field, FieldValue, Record};
use rusqlite::Connection;

use crate::{
    bodies::Bodies,
    compile::belongs_to_opener,
    derive::{self, Pair},
    error::{Result, StoreError},
    exchange::{self, Exchange, GRAPHQL, LabelKind, Side},
    index,
    message::{Head, Message},
    stream::{self, Direction, Stream, StreamMessage},
};

/// How much of each decoded body is searched.
pub const MAX_SEARCHED_BYTES: u64 = 1024 * 1024;

/// How far into a body a zero byte is looked for, to tell media from mislabeled text.
const SNIFFED: usize = 1024;

/// Loads parts of an exchange when a query first asks for them.
pub(crate) struct StoredRecord<'a> {
    connection: &'a Connection,
    bodies: &'a Bodies,
    seq: i64,
    exchange: &'a Exchange,
    request: Part,
    response: Part,
    labels: OnceCell<Vec<(String, String)>>,
    late: OnceCell<Late>,
    /// The query language cannot report a failure, so the first one is kept here.
    failure: RefCell<Option<StoreError>>,
}

/// One message with its searchable body.
struct Part {
    side: Side,
    message: OnceCell<Option<Message>>,
    body: OnceCell<Vec<u8>>,
}

/// Fields that need a body, so they are stored only when the exchange is indexed.
#[derive(Default)]
struct Late {
    title: Option<String>,
    operations: Vec<String>,
}

impl Part {
    const fn new(side: Side) -> Self {
        Self {
            side,
            message: OnceCell::new(),
            body: OnceCell::new(),
        }
    }
}

impl<'a> StoredRecord<'a> {
    pub(crate) fn new(
        connection: &'a Connection,
        bodies: &'a Bodies,
        seq: i64,
        exchange: &'a Exchange,
    ) -> Self {
        Self {
            connection,
            bodies,
            seq,
            exchange,
            request: Part::new(Side::Request),
            response: Part::new(Side::Response),
            labels: OnceCell::new(),
            late: OnceCell::new(),
            failure: RefCell::new(None),
        }
    }

    /// Takes the first failure met while reading.
    pub(crate) fn take_failure(&self) -> Option<StoreError> {
        self.failure.borrow_mut().take()
    }

    fn keep<T: Default>(&self, result: Result<T>) -> T {
        result.unwrap_or_else(|error| {
            self.failure.borrow_mut().get_or_insert(error);
            T::default()
        })
    }

    fn head<'s>(&'s self, part: &'s Part) -> Head<'s> {
        Head::new(self.message(part).map_or(&[], |message| &message.head))
    }

    fn message<'s>(&'s self, part: &'s Part) -> Option<&'s Message> {
        part.message
            .get_or_init(|| self.keep(exchange::load_message(self.connection, self.seq, part.side)))
            .as_ref()
    }

    /// Searchable body: decoded, up to the limit. Images and other media give no text.
    fn body<'s>(&'s self, part: &'s Part) -> &'s [u8] {
        part.body.get_or_init(|| {
            let Some(message) = self.message(part) else {
                return Vec::new();
            };
            let decoded = self
                .keep(
                    index::decoded(self.connection, self.bodies, message, MAX_SEARCHED_BYTES)
                        .map(Some),
                )
                .map_or_else(Vec::new, |decoded| decoded.bytes);
            let media = message.parsed().media_type();
            let is_media = ["image/", "audio/", "video/", "font/"]
                .iter()
                .any(|kind| media.starts_with(kind));
            if is_media && decoded.iter().take(SNIFFED).any(|&byte| byte == 0) {
                Vec::new()
            } else {
                decoded
            }
        })
    }

    fn has_body(&self, part: &Part) -> bool {
        self.message(part)
            .is_some_and(|message| message.body.is_some())
    }

    fn labels(&self) -> &[(String, String)] {
        self.labels
            .get_or_init(|| self.keep(exchange::load_labels(self.connection, self.seq)))
    }

    fn label(&self, kind: LabelKind) -> Vec<FieldValue<'_>> {
        self.labels()
            .iter()
            .filter(|(field, _)| field == kind.name())
            .map(|(_, value)| FieldValue::text(value))
            .collect()
    }

    fn late(&self) -> &Late {
        self.late.get_or_init(|| {
            if self.keep(index::is_waiting(self.connection, self.seq)) {
                return Late {
                    title: self.title(),
                    operations: self.operations(),
                };
            }
            Late {
                title: self.exchange.title.clone(),
                operations: self
                    .labels()
                    .iter()
                    .filter(|(field, _)| field == GRAPHQL)
                    .map(|(_, value)| value.clone())
                    .collect(),
            }
        })
    }

    /// Title read from the page itself.
    pub(crate) fn title(&self) -> Option<String> {
        derive::title(self.head(&self.response), self.body(&self.response))
    }

    /// GraphQL operations read from the request itself.
    pub(crate) fn operations(&self) -> Vec<String> {
        derive::graphql_operations(self.head(&self.request), self.body(&self.request))
    }

    /// Parameters and cookies of both messages, for the index.
    pub(crate) fn pairs(&self) -> Vec<Pair<'static>> {
        let mut pairs = self.parameters();
        pairs.extend(self.cookies());
        pairs
    }

    fn parameters(&self) -> Vec<Pair<'static>> {
        derive::parameters(self.head(&self.request), self.body(&self.request))
    }

    fn cookies(&self) -> Vec<Pair<'static>> {
        let mut cookies = derive::request_cookies(self.head(&self.request));
        cookies.extend(derive::response_cookies(self.head(&self.response)));
        cookies
    }

    pub(crate) fn request_head(&self) -> Vec<u8> {
        head_text(self.head(&self.request))
    }

    pub(crate) fn response_head(&self) -> Vec<u8> {
        head_text(self.head(&self.response))
    }

    pub(crate) fn request_body(&self) -> &[u8] {
        self.body(&self.request)
    }

    pub(crate) fn response_body(&self) -> &[u8] {
        self.body(&self.response)
    }

    /// Host, title and labels, one per entry.
    pub(crate) fn notes(&self) -> Vec<Cow<'_, [u8]>> {
        let mut notes = Vec::new();
        if let Some(host) = &self.exchange.context.host {
            notes.push(Cow::Borrowed(host.as_bytes()));
        }
        if let Some(title) = &self.late().title {
            notes.push(Cow::Borrowed(title.as_bytes()));
        }
        for (field, value) in self.labels() {
            if field != GRAPHQL {
                notes.push(Cow::Borrowed(value.as_bytes()));
            }
        }
        notes
    }

    fn headers<'s>(&'s self, part: &'s Part) -> impl Iterator<Item = FieldValue<'s>> {
        self.head(part)
            .headers()
            .into_iter()
            .map(|header| FieldValue::Pair {
                name: Cow::Borrowed(header.name),
                value: header.value,
            })
    }

    fn body_value<'s>(&'s self, part: &'s Part) -> Option<FieldValue<'s>> {
        self.has_body(part)
            .then(|| FieldValue::Text(Cow::Borrowed(self.body(part))))
    }
}

/// One stored stream message as the query language sees it.
pub(crate) struct StreamRecord<'a> {
    message: &'a StreamMessage,
    stream: &'a Stream,
    /// The exchange that opened the stream.
    opener: Option<StoredRecord<'a>>,
    content: Vec<u8>,
}

impl<'a> StreamRecord<'a> {
    pub(crate) fn new(
        connection: &Connection,
        bodies: &Bodies,
        message: &'a StreamMessage,
        stream: &'a Stream,
        opener: Option<StoredRecord<'a>>,
    ) -> Result<Self> {
        Ok(Self {
            message,
            stream,
            opener,
            content: stream::beginning(connection, bodies, &message.content, MAX_SEARCHED_BYTES)?,
        })
    }

    pub(crate) fn take_failure(&self) -> Option<StoreError> {
        self.opener.as_ref()?.take_failure()
    }
}

impl Record for StreamRecord<'_> {
    fn values(&self, field: Field) -> Vec<FieldValue<'_>> {
        match field {
            Field::WsDirection => vec![FieldValue::text(match self.message.direction {
                Direction::Sent => "sent",
                Direction::Received => "received",
            })],
            Field::Event => vec![FieldValue::text(&self.message.kind)],
            Field::Time => vec![FieldValue::Time(self.message.time)],
            Field::Size => vec![FieldValue::Number(self.message.wire_size)],
            Field::Body if self.content.is_empty() => Vec::new(),
            Field::Body => vec![FieldValue::text(&self.content)],
            Field::Protocol => vec![FieldValue::text(&self.stream.protocol)],
            Field::Identity => self
                .stream
                .identity
                .as_ref()
                .map(FieldValue::text)
                .into_iter()
                .collect(),
            Field::Count => vec![FieldValue::Number(1)],
            field if belongs_to_opener(field) => self
                .opener
                .as_ref()
                .map_or_default(|opener| opener.values(field)),
            _ => Vec::new(),
        }
    }

    fn indexed_text(&self) -> Vec<Cow<'_, [u8]>> {
        vec![Cow::Borrowed(&self.content)]
    }
}

/// Start line and headers with one spelling of spaces and line ends.
fn head_text(head: Head<'_>) -> Vec<u8> {
    let mut text = head.start_line().to_vec();
    for header in head.headers() {
        text.push(b'\n');
        text.extend_from_slice(header.name);
        text.extend_from_slice(b": ");
        text.extend_from_slice(&header.value);
    }
    text
}

fn pairs(pairs: Vec<Pair<'static>>) -> Vec<FieldValue<'static>> {
    pairs
        .into_iter()
        .map(|(name, value)| FieldValue::Pair { name, value })
        .collect()
}

impl Record for StoredRecord<'_> {
    fn values(&self, field: Field) -> Vec<FieldValue<'_>> {
        fn text(value: Option<&String>) -> Vec<FieldValue<'_>> {
            value.map(FieldValue::text).into_iter().collect()
        }
        fn number(value: Option<u64>) -> Vec<FieldValue<'static>> {
            value.map(FieldValue::Number).into_iter().collect()
        }
        let exchange = self.exchange;
        let context = &exchange.context;
        match field {
            Field::Method => vec![FieldValue::text(&exchange.method)],
            Field::Scheme => text(context.scheme.as_ref()),
            Field::Host => text(context.host.as_ref()),
            Field::Port => number(context.port.map(u64::from)),
            Field::Path => vec![FieldValue::text(&exchange.path)],
            Field::Query => text(exchange.query.as_ref()),
            Field::Param => pairs(self.parameters()),
            Field::Header => self
                .headers(&self.request)
                .chain(self.headers(&self.response))
                .collect(),
            Field::RequestHeader => self.headers(&self.request).collect(),
            Field::ResponseHeader => self.headers(&self.response).collect(),
            Field::Cookie => pairs(self.cookies()),
            Field::Body => self
                .body_value(&self.request)
                .into_iter()
                .chain(self.body_value(&self.response))
                .collect(),
            Field::RequestBody => self.body_value(&self.request).into_iter().collect(),
            Field::ResponseBody => self.body_value(&self.response).into_iter().collect(),
            Field::Type => [&exchange.request_type, &exchange.response_type]
                .into_iter()
                .flatten()
                .map(FieldValue::text)
                .collect(),
            Field::RequestType => text(exchange.request_type.as_ref()),
            Field::ResponseType => text(exchange.response_type.as_ref()),
            Field::RequestSize => number(Some(exchange.request_size)),
            Field::ResponseSize | Field::Size => number(exchange.response_size),
            Field::Status => number(exchange.status.map(u64::from)),
            Field::Title => text(self.late().title.as_ref()),
            Field::Redirect => text(exchange.redirect.as_ref()),
            Field::Time => vec![FieldValue::Time(exchange.started)],
            Field::Duration => number(
                exchange
                    .duration
                    .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)),
            ),
            Field::Count => number(Some(1)),
            Field::Protocol => text(context.protocol.as_ref()),
            Field::Tls => text(context.tls.as_ref()),
            Field::Ip => context.ip.map(FieldValue::Address).into_iter().collect(),
            Field::Process => text(context.process.as_ref()),
            Field::Device => text(context.device.as_ref()),
            Field::Source => text(context.source.as_ref()),
            Field::Identity => text(context.identity.as_ref()),
            Field::Role => text(context.role.as_ref()),
            Field::Tenant => text(context.tenant.as_ref()),
            Field::Scope => context
                .in_scope
                .map(|is_in| FieldValue::text(if is_in { "in" } else { "out" }))
                .into_iter()
                .collect(),
            Field::Run => context
                .run
                .map(|run| FieldValue::Text(Cow::Owned(run.to_string().into_bytes())))
                .into_iter()
                .collect(),
            Field::Color => text(exchange.color.as_ref()),
            Field::Rule => self.label(LabelKind::Rule),
            Field::Check => self.label(LabelKind::Check),
            Field::Tag => self.label(LabelKind::Tag),
            Field::Comment => self.label(LabelKind::Comment),
            Field::Collection => self.label(LabelKind::Collection),
            Field::Finding => self.label(LabelKind::Finding),
            Field::Coverage => self.label(LabelKind::Coverage),
            Field::GraphqlOperation => self
                .late()
                .operations
                .iter()
                .map(FieldValue::text)
                .collect(),
            Field::GrpcMethod => text(exchange.grpc_method.as_ref()),
            // These belong to single stream messages. `StreamRecord` has them.
            Field::WsDirection | Field::Event => Vec::new(),
            Field::Auth => exchange
                .has_credentials
                .then_some(FieldValue::Present)
                .into_iter()
                .collect(),
        }
    }

    fn indexed_text(&self) -> Vec<Cow<'_, [u8]>> {
        let mut texts = vec![
            Cow::Owned(self.request_head()),
            Cow::Borrowed(self.request_body()),
            Cow::Owned(self.response_head()),
            Cow::Borrowed(self.response_body()),
        ];
        texts.extend(self.notes());
        texts
    }
}
