//! Turns a checked query into SQL with parameters.
//!
//! SECURITY: SQL text is only ever assembled from string constants in this file, which the type of
//! [`Condition::push`] enforces. Everything that comes from a query travels as a parameter.
//!
//! Each condition is either exact, or it lets some extra exchanges through and is marked so. It
//! never leaves out a match. The caller checks the extra ones with the query language's own
//! evaluator, which therefore decides every case that SQL cannot.

use rawbyte_core::Timestamp;
use rawbyte_query::{
    Bounds, Case, Choice, Comparison, Expr, Field, FieldTest, Located, Network, SortKey, Test,
    Value, ValueType,
    matching::{Needle, fold},
};
use rusqlite::{Connection, types::Value as Parameter};

use crate::{database::address_key, error::Result, exchange::GRAPHQL, literals::Need};

/// Most different content types that are listed. A server that invents more only makes searches by
/// type slower.
const MAX_MEDIA_TYPES: usize = 200;

/// Most bytes in that list.
const MAX_MEDIA_BYTES: usize = 16 * 1024;

/// What a search returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// Rows of `exchanges e`.
    Exchange,
    /// Rows of `stream_messages m` with their stream `s` and the exchange `e` that opened it.
    Message,
}

/// A piece of SQL with its parameters.
#[derive(Clone, Debug, Default)]
pub(crate) struct Condition {
    pub(crate) sql: String,
    pub(crate) parameters: Vec<Parameter>,
    /// Whether it lets through nothing but matches.
    pub(crate) is_exact: bool,
    /// Whether it asks the full-text index.
    pub(crate) is_narrowed: bool,
}

impl Condition {
    pub(crate) fn new(sql: &'static str) -> Self {
        Self {
            sql: sql.to_owned(),
            parameters: Vec::new(),
            is_exact: true,
            is_narrowed: false,
        }
    }

    /// Lets everything through.
    fn undecided() -> Self {
        Self {
            is_exact: false,
            ..Self::new("1")
        }
    }

    fn never() -> Self {
        Self::new("0")
    }

    pub(crate) fn push(&mut self, sql: &'static str) {
        self.sql.push_str(sql);
    }

    pub(crate) fn bind(&mut self, value: impl Into<Parameter>) {
        self.sql.push('?');
        self.parameters.push(value.into());
    }

    pub(crate) fn append(&mut self, other: Self) {
        self.sql.push_str(&other.sql);
        self.parameters.extend(other.parameters);
        self.is_exact &= other.is_exact;
        self.is_narrowed |= other.is_narrowed;
    }

    fn join(parts: impl IntoIterator<Item = Self>, word: &'static str) -> Self {
        let mut joined = Self::new("(");
        for (number, part) in parts.into_iter().enumerate() {
            if number > 0 {
                joined.push(word);
            }
            joined.append(part);
        }
        joined.push(")");
        joined
    }

    fn any(parts: Vec<Self>) -> Self {
        if parts.is_empty() {
            Self::never()
        } else {
            Self::join(parts, " OR ")
        }
    }

    fn all(parts: Vec<Self>) -> Self {
        if parts.is_empty() {
            Self::new("1")
        } else {
            Self::join(parts, " AND ")
        }
    }

    fn not(self) -> Self {
        // The opposite of "maybe" is "maybe", so nothing can be left out.
        if !self.is_exact {
            return Self::undecided();
        }
        let mut negated = Self::new("NOT coalesce(");
        negated.append(self);
        negated.push(", 0)");
        negated
    }

    fn inexact(mut self) -> Self {
        self.is_exact = false;
        self
    }
}

/// Where a field is stored.
enum Place {
    /// A text column.
    Text(&'static str),
    /// A column with a whole number.
    Number(&'static str),
    /// A column with an address.
    Address(&'static str),
    /// Rows in `labels`.
    Label(&'static str),
    /// Only in the message itself. The full-text columns narrow the search.
    Message(&'static str),
    /// A fixed fact about every exchange.
    One,
    /// Never present on an exchange.
    Nothing,
}

fn place(target: Target, field: Field) -> Place {
    match target {
        Target::Exchange => exchange_place(field),
        Target::Message => message_place(field),
    }
}

/// Fields of a stream message, and those of the exchange that opened its stream.
fn message_place(field: Field) -> Place {
    match field {
        Field::WsDirection => {
            Place::Text("CASE m.direction WHEN 0 THEN 'sent' WHEN 1 THEN 'received' END")
        }
        Field::Event => Place::Text("m.kind"),
        Field::Time => Place::Number("m.time"),
        Field::Size => Place::Number("m.wire_size"),
        Field::Body => Place::Message(""),
        Field::Protocol => Place::Text("s.protocol"),
        Field::Identity => Place::Text("s.identity"),
        field if belongs_to_opener(field) => exchange_place(field),
        Field::Count => Place::One,
        _ => Place::Nothing,
    }
}

/// Whether a stream message has this field from the exchange that opened its stream.
pub(crate) const fn belongs_to_opener(field: Field) -> bool {
    matches!(
        field,
        Field::Scheme
            | Field::Host
            | Field::Port
            | Field::Path
            | Field::Query
            | Field::Tls
            | Field::Ip
            | Field::Process
            | Field::Device
            | Field::Source
            | Field::Role
            | Field::Tenant
            | Field::Scope
            | Field::Run
            | Field::Color
            | Field::Rule
            | Field::Check
            | Field::Tag
            | Field::Comment
            | Field::Collection
            | Field::Finding
            | Field::Coverage
    )
}

fn exchange_place(field: Field) -> Place {
    match field {
        Field::Method => Place::Text("e.method"),
        Field::Scheme => Place::Text("e.scheme"),
        Field::Host => Place::Text("e.host"),
        Field::Port => Place::Number("e.port"),
        Field::Path => Place::Text("e.path"),
        Field::Query => Place::Text("e.query"),
        Field::RequestType => Place::Text("e.request_type"),
        Field::ResponseType => Place::Text("e.response_type"),
        Field::RequestSize => Place::Number("e.request_size"),
        Field::Status => Place::Number("e.status"),
        Field::ResponseSize | Field::Size => Place::Number("e.response_size"),
        Field::Title => Place::Text("e.title"),
        Field::Redirect => Place::Text("e.redirect"),
        Field::Time => Place::Number("e.started"),
        Field::Duration => Place::Number("e.duration_ms"),
        Field::Protocol => Place::Text("e.protocol"),
        Field::Tls => Place::Text("e.tls"),
        Field::Ip => Place::Address("e.ip"),
        Field::Process => Place::Text("e.process"),
        Field::Device => Place::Text("e.device"),
        Field::Source => Place::Text("e.source"),
        Field::Identity => Place::Text("e.identity"),
        Field::Role => Place::Text("e.role"),
        Field::Tenant => Place::Text("e.tenant"),
        Field::Scope => Place::Text("CASE e.in_scope WHEN 1 THEN 'in' WHEN 0 THEN 'out' END"),
        Field::Run => Place::Text("e.run"),
        Field::Color => Place::Text("e.color"),
        Field::GrpcMethod => Place::Text("e.grpc_method"),
        Field::Rule => Place::Label("rule"),
        Field::Check => Place::Label("check"),
        Field::Tag => Place::Label("tag"),
        Field::Comment => Place::Label("comment"),
        Field::Collection => Place::Label("collection"),
        Field::Finding => Place::Label("finding"),
        Field::Coverage => Place::Label("coverage"),
        Field::GraphqlOperation => Place::Label(GRAPHQL),
        Field::Param | Field::Cookie => Place::Message("{parameters} : "),
        Field::Header => Place::Message("{request_head response_head} : "),
        Field::RequestHeader => Place::Message("{request_head} : "),
        Field::ResponseHeader => Place::Message("{response_head} : "),
        Field::Body => Place::Message("{request_body response_body} : "),
        Field::RequestBody => Place::Message("{request_body} : "),
        Field::ResponseBody => Place::Message("{response_body} : "),
        // `type` has two columns and `auth` is a flag. Both are handled before this is asked.
        Field::Type | Field::Auth | Field::WsDirection | Field::Event => Place::Nothing,
        Field::Count => Place::One,
    }
}

/// Fields that are empty in the database until the exchange is indexed.
const fn is_late(field: Field) -> bool {
    matches!(field, Field::Title | Field::GraphqlOperation)
}

/// Exchanges that are newer than their index entry.
const WAITING: &str = "e.seq IN (SELECT exchange FROM index_queue)";
const WAITING_MESSAGE: &str = "m.id IN (SELECT message FROM stream_queue)";

/// Turns the parts of one query into conditions.
pub(crate) struct Compiler<'a> {
    pub(crate) target: Target,
    pub(crate) now: Timestamp,
    /// Whether to ask the full-text index. Without it, those parts let everything through.
    pub(crate) is_narrowing: bool,
    pub(crate) media: &'a MediaTypes,
}

impl Compiler<'_> {
    // The depth of a checked query is limited, so recursion is safe here.
    pub(crate) fn filter(&self, expression: &Expr) -> Condition {
        let each =
            |parts: &[Located<Expr>]| parts.iter().map(|part| self.filter(&part.value)).collect();
        match expression {
            Expr::And(parts) => Condition::all(each(parts)),
            Expr::Or(parts) => Condition::any(each(parts)),
            Expr::Not(part) => {
                if let Expr::Field(term) = &part.value
                    && let Some(others) = self.media_test(term, true)
                {
                    return others;
                }
                self.filter(&part.value).not()
            }
            Expr::Word(word) => self.narrowed("", &Need::text(&folded(&word.text))),
            Expr::Field(term) => self.field_test(term),
        }
    }

    fn field_test(&self, term: &FieldTest) -> Condition {
        let field = term.field.value;
        let test = &term.test.value;
        if self.target == Target::Exchange {
            if let Some(condition) = self.media_test(term, false) {
                return condition;
            }
            if field == Field::Type {
                let on = |field| {
                    let mut term = term.clone();
                    term.field.value = field;
                    self.field_test(&term)
                };
                return Condition::any(vec![on(Field::RequestType), on(Field::ResponseType)]);
            }
            if field == Field::Auth {
                return match test {
                    Test::Exists => Condition::new("e.auth = 1"),
                    _ => Condition::undecided(),
                };
            }
        }
        let condition = match place(self.target, field) {
            Place::Text(column) => self.text_test(field, column, test, term.case),
            Place::Number(column) => self.number_test(column, test),
            Place::Address(column) => address_test(column, test),
            Place::Label(label) => label_test(label, test, term.case),
            Place::Message(columns) => self.message_test(field, columns, test),
            Place::One => self.number_test("1", test),
            Place::Nothing => Condition::never(),
        };
        if is_late(field) && self.target == Target::Exchange {
            let waiting = Condition::new(WAITING).inexact();
            return Condition::any(vec![waiting, condition]);
        }
        condition
    }

    /// Tests a content type against the list of those that exist, or for `is_opposite` finds the
    /// exchanges with any other.
    ///
    /// Both forms name the wanted types one by one, so the index leads straight to them, even when
    /// nearly every exchange has the unwanted type.
    fn media_test(&self, term: &FieldTest, is_opposite: bool) -> Option<Condition> {
        if self.target != Target::Exchange {
            return None;
        }
        let columns: &[(&str, &Option<Vec<String>>)] = match term.field.value {
            Field::Type => &[
                (REQUEST_MEDIA, &self.media.request),
                (RESPONSE_MEDIA, &self.media.response),
            ],
            Field::RequestType => &[(REQUEST_MEDIA, &self.media.request)],
            Field::ResponseType => &[(RESPONSE_MEDIA, &self.media.response)],
            _ => return None,
        };
        let needles = choices(&term.test.value)?
            .into_iter()
            .map(|choice| match choice {
                Choice::Exact(Value::Text(wanted)) => Some(Needle::new(wanted, term.case)),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let parts = columns
            .iter()
            .map(|(column, existing)| {
                let is_wanted = |media: &&String| {
                    needles
                        .iter()
                        .any(|needle| needle.is_media_type(media.as_bytes()))
                        != is_opposite
                };
                let mut condition = Condition::new("(");
                if is_opposite {
                    condition.push(column);
                    condition.push(" IS NULL OR ");
                }
                condition.push(column);
                condition.push(" IN (");
                for (number, media) in existing.as_ref()?.iter().filter(is_wanted).enumerate() {
                    if number > 0 {
                        condition.push(", ");
                    }
                    condition.bind(media.clone());
                }
                condition.push("))");
                Some(condition)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(if is_opposite {
            Condition::all(parts)
        } else {
            Condition::any(parts)
        })
    }

    fn text_test(&self, field: Field, column: &'static str, test: &Test, case: Case) -> Condition {
        if let Some(choices) = choices(test) {
            let is_media = field.value_type() == ValueType::Media;
            let one = |choice: &&Choice| match choice {
                // A media type also matches by group, such as `json`. The group is part of the text.
                Choice::Exact(Value::Text(wanted)) if is_media => {
                    contains(column, wanted, Case::Ignore).inexact()
                }
                Choice::Exact(Value::Text(wanted)) => equals(column, wanted, case),
                _ => Condition::undecided(),
            };
            return Condition::any(choices.iter().map(one).collect());
        }
        // The path is part of the request head, so the index can find it without a scan.
        let is_in_head = matches!(field, Field::Path | Field::Query)
            && self.target == Target::Exchange
            && self.is_narrowing;
        match test {
            Test::Exists => {
                let mut condition = Condition::new("(");
                condition.push(column);
                condition.push(" IS NOT NULL)");
                condition
            }
            Test::Contains(wanted) => {
                let exact = contains(column, wanted, case);
                let need = Need::text(&folded(wanted));
                if !is_in_head || need == Need::Nothing {
                    return exact;
                }
                let is_exact = exact.is_exact;
                let mut both =
                    Condition::all(vec![self.narrowed("{request_head} : ", &need), exact]);
                both.is_exact = is_exact;
                both
            }
            Test::Matches(pattern) if is_in_head => {
                self.narrowed("{request_head} : ", &Need::of(pattern))
            }
            _ => Condition::undecided(),
        }
    }

    fn number_test(&self, column: &'static str, test: &Test) -> Condition {
        if let Some(ranges) = test.ranges(self.now) {
            return Condition::any(ranges.iter().map(|range| within(column, *range)).collect());
        }
        match test {
            Test::Exists => {
                let mut condition = Condition::new("(");
                condition.push(column);
                condition.push(" IS NOT NULL)");
                condition
            }
            Test::CompareField(comparison, other) => match place(self.target, other.value) {
                Place::Number(other) => {
                    let mut condition = Condition::new("(");
                    condition.push(column);
                    condition.push(operator(*comparison));
                    condition.push(other);
                    condition.push(")");
                    condition
                }
                _ => Condition::undecided(),
            },
            _ => Condition::undecided(),
        }
    }

    fn message_test(&self, field: Field, columns: &'static str, test: &Test) -> Condition {
        match test {
            Test::Exists if self.target == Target::Message => Condition::new("m.size > 0"),
            Test::Exists => match field {
                Field::RequestBody => Condition::new(HAS_REQUEST_BODY),
                Field::ResponseBody => Condition::new(HAS_RESPONSE_BODY),
                Field::Body => Condition::any(vec![
                    Condition::new(HAS_REQUEST_BODY),
                    Condition::new(HAS_RESPONSE_BODY),
                ]),
                _ => Condition::undecided(),
            },
            Test::Contains(wanted) => self.narrowed(columns, &Need::text(&folded(wanted))),
            Test::Matches(pattern) => self.narrowed(columns, &Need::of(pattern)),
            _ => match choices(test) {
                Some(choices) => Condition::any(
                    choices
                        .iter()
                        .map(|choice| {
                            let need = match choice {
                                Choice::Exact(Value::Text(wanted)) => Need::text(&folded(wanted)),
                                Choice::Exact(Value::Pair { name, value }) => {
                                    let value = value.as_deref().unwrap_or_default();
                                    Need::all([
                                        Need::text(&folded(name)),
                                        Need::text(&folded(value)),
                                    ])
                                }
                                _ => Need::Nothing,
                            };
                            self.narrowed(columns, &need)
                        })
                        .collect(),
                ),
                None => Condition::undecided(),
            },
        }
    }

    /// Rows whose indexed text fulfils a need, and those not indexed yet.
    ///
    /// Lets everything through when the index cannot help.
    fn narrowed(&self, columns: &'static str, need: &Need) -> Condition {
        let expression = need.expression().filter(|_| self.is_narrowing);
        let Some(expression) = expression else {
            return Condition::undecided();
        };
        let (found, waiting) = match self.target {
            Target::Exchange => (
                "(e.seq IN (SELECT rowid FROM search WHERE search MATCH ",
                WAITING,
            ),
            Target::Message => (
                "(m.id IN (SELECT rowid FROM stream_search WHERE stream_search MATCH ",
                WAITING_MESSAGE,
            ),
        };
        let mut condition = Condition::new(found);
        condition.bind(format!("{columns}({expression})"));
        condition.push(") OR ");
        condition.push(waiting);
        condition.push(")");
        condition.is_narrowed = true;
        condition.inexact()
    }
}

/// The content type without its parameters, exactly as the index on it spells it.
const REQUEST_MEDIA: &str = "substr(e.request_type, 1, instr(e.request_type || ';', ';') - 1)";
const RESPONSE_MEDIA: &str = "substr(e.response_type, 1, instr(e.response_type || ';', ';') - 1)";

/// The different content types in a project without their parameters. `None` when there are too
/// many.
#[derive(Clone, Debug, Default)]
pub(crate) struct MediaTypes {
    pub(crate) request: Option<Vec<String>>,
    pub(crate) response: Option<Vec<String>>,
}

impl MediaTypes {
    pub(crate) fn load(connection: &Connection) -> Result<Self> {
        let list = |column: &str| -> Result<Option<Vec<String>>> {
            // PERF: each step jumps to the next different value in the index, so this takes a few
            // lookups however many exchanges there are.
            let sql = format!(
                "WITH RECURSIVE types (name) AS (
                    SELECT min({column}) FROM exchanges e
                    UNION ALL
                    SELECT (SELECT min({column}) FROM exchanges e WHERE {column} > types.name)
                    FROM types WHERE types.name IS NOT NULL
                 )
                 SELECT name FROM types WHERE name IS NOT NULL LIMIT {}",
                MAX_MEDIA_TYPES.saturating_add(1)
            );
            let mut statement = connection.prepare_cached(&sql)?;
            let mut rows = statement.query([])?;
            let mut names = Vec::new();
            let mut left = MAX_MEDIA_BYTES;
            while let Some(row) = rows.next()? {
                let name: String = row.get(0)?;
                // SECURITY: a server chooses these texts, and may send many long ones.
                let Some(rest) = left.checked_sub(name.len()) else {
                    return Ok(None);
                };
                left = rest;
                names.push(name);
            }
            Ok((names.len() <= MAX_MEDIA_TYPES).then_some(names))
        };
        Ok(Self {
            request: list(REQUEST_MEDIA)?,
            response: list(RESPONSE_MEDIA)?,
        })
    }
}

fn choices(test: &Test) -> Option<Vec<&Choice>> {
    match test {
        Test::Is(choice) => Some(vec![choice]),
        Test::OneOf(choices) => Some(choices.iter().map(|choice| &choice.value).collect()),
        _ => None,
    }
}

/// The column that holds the folded text of another one. It has an index.
fn key_of(column: &str) -> Option<&'static str> {
    Some(match column {
        "e.host" => "e.host_key",
        "e.method" => "e.method_key",
        "e.path" => "e.path_key",
        "e.response_type" => "e.response_type_key",
        _ => return None,
    })
}

/// Compares folded text. For the case-sensitive form, the text itself.
fn equals(column: &'static str, text: &str, case: Case) -> Condition {
    if let Some(key) = key_of(column) {
        let mut condition = Condition::new("(");
        condition.push(key);
        condition.push(" = ");
        condition.bind(folded(text));
        if case == Case::Sensitive {
            condition.push(" AND ");
            condition.push(column);
            condition.push(" = ");
            condition.bind(text.to_owned());
        }
        condition.push(")");
        return condition;
    }
    // The index on the column ignores ASCII case only, and stops at a zero character. The second
    // half makes the comparison exact.
    let mut condition = Condition::new("(");
    if text.is_ascii() {
        condition.push(column);
        condition.push(" = ");
        condition.bind(text.to_owned());
        condition.push(" COLLATE NOCASE AND ");
    }
    match case {
        Case::Ignore => {
            condition.push("fold(");
            condition.push(column);
            condition.push(") = ");
            condition.bind(folded(text));
        }
        Case::Sensitive => {
            condition.push(column);
            condition.push(" = ");
            condition.bind(text.to_owned());
        }
    }
    condition.push(")");
    condition
}

fn contains(column: &'static str, text: &str, case: Case) -> Condition {
    let mut condition = Condition::new("(instr(");
    match (case, key_of(column)) {
        (Case::Ignore, Some(key)) => {
            condition.push(key);
            condition.push(", ");
            condition.bind(folded(text));
        }
        (Case::Ignore, None) => {
            condition.push("fold(");
            condition.push(column);
            condition.push("), ");
            condition.bind(folded(text));
        }
        (Case::Sensitive, _) => {
            condition.push(column);
            condition.push(", ");
            condition.bind(text.to_owned());
        }
    }
    condition.push(") > 0)");
    condition
}

fn folded(text: &str) -> String {
    String::from_utf8_lossy(&fold(text.as_bytes())).into_owned()
}

fn within(column: &'static str, range: Bounds) -> Condition {
    let mut condition = Condition::new("(");
    condition.push(column);
    if range.first == range.last {
        // PERF: with one value, the index also gives the order of the result.
        condition.push(" = ");
        condition.bind(range.first);
        condition.push(")");
        return condition;
    }
    condition.push(" BETWEEN ");
    condition.bind(range.first);
    condition.push(" AND ");
    condition.bind(range.last);
    condition.push(")");
    condition
}

const fn operator(comparison: Comparison) -> &'static str {
    match comparison {
        Comparison::Less => " < ",
        Comparison::AtMost => " <= ",
        Comparison::Equal => " = ",
        Comparison::AtLeast => " >= ",
        Comparison::Greater => " > ",
    }
}

fn address_test(column: &'static str, test: &Test) -> Condition {
    let Some(choices) = choices(test) else {
        return match test {
            Test::Exists => {
                let mut condition = Condition::new("(");
                condition.push(column);
                condition.push(" IS NOT NULL)");
                condition
            }
            _ => Condition::undecided(),
        };
    };
    let one = |choice: &&Choice| match choice {
        Choice::Exact(Value::Network(network)) => {
            let (first, last) = ends(*network);
            let mut condition = Condition::new("(address_key(");
            condition.push(column);
            condition.push(") BETWEEN ");
            condition.bind(first);
            condition.push(" AND ");
            condition.bind(last);
            condition.push(")");
            condition
        }
        _ => Condition::undecided(),
    };
    Condition::any(choices.iter().map(one).collect())
}

/// First and last address of a network, in the form that sorts.
fn ends(network: Network) -> (Vec<u8>, Vec<u8>) {
    let first = address_key(network.address);
    let mut last = first.clone();
    // The first byte is the address family, so the address starts at bit 8.
    let fixed = usize::from(network.prefix).saturating_add(8);
    for (number, byte) in last.iter_mut().enumerate() {
        let start = number.saturating_mul(8);
        for bit in 0..8_usize {
            if start.saturating_add(bit) >= fixed {
                *byte |= 0x80 >> bit;
            }
        }
    }
    (first, last)
}

fn label_test(label: &'static str, test: &Test, case: Case) -> Condition {
    let value = match test {
        Test::Exists => Condition::new("1"),
        Test::Contains(wanted) => contains("l.value", wanted, case),
        _ => match choices(test) {
            Some(choices) => Condition::any(
                choices
                    .iter()
                    .map(|choice| match choice {
                        Choice::Exact(Value::Text(wanted)) => equals("l.value", wanted, case),
                        _ => Condition::undecided(),
                    })
                    .collect(),
            ),
            None => Condition::undecided(),
        },
    };
    let mut condition =
        Condition::new("e.seq IN (SELECT l.exchange FROM labels l WHERE l.field = ");
    condition.bind(label.to_owned());
    condition.push(" AND ");
    condition.append(value);
    condition.push(")");
    condition
}

const HAS_REQUEST_BODY: &str = "EXISTS (SELECT 1 FROM messages m WHERE m.exchange = e.seq \
    AND m.side = 0 AND m.body IS NOT NULL)";
const HAS_RESPONSE_BODY: &str = "EXISTS (SELECT 1 FROM messages m WHERE m.exchange = e.seq \
    AND m.side = 1 AND m.body IS NOT NULL)";

/// One column of the result order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Order {
    /// SQL for the value that is sorted.
    pub(crate) value: &'static str,
    pub(crate) descending: bool,
}

/// The full order of a search. It ends with a unique column, so it is always the same.
///
/// Without sort terms, and among equal rows, the newest comes first.
pub(crate) fn order(target: Target, keys: impl IntoIterator<Item = SortKey>) -> Vec<Order> {
    let mut order = Vec::new();
    for key in keys {
        let value = match (key.field, place(target, key.field)) {
            // It is the same for every row, or there is none.
            (_, Place::Label(_) | Place::Message(_) | Place::One | Place::Nothing) => continue,
            (Field::Protocol, _) if target == Target::Message => "fold(s.protocol)",
            (Field::Identity, _) if target == Target::Message => "fold(s.identity)",
            (Field::Event, _) => "fold(m.kind)",
            (Field::Ip, _) => "address_key(e.ip)",
            (Field::Method, _) => "e.method_key",
            (Field::Scheme, _) => "fold(e.scheme)",
            (Field::Host, _) => "e.host_key",
            (Field::Path, _) => "e.path_key",
            (Field::RequestType, _) => "fold(e.request_type)",
            (Field::ResponseType, _) => "e.response_type_key",
            (Field::Title, _) => "fold(e.title)",
            (Field::Redirect, _) => "fold(e.redirect)",
            (Field::Protocol, _) => "fold(e.protocol)",
            (Field::Tls, _) => "fold(e.tls)",
            (Field::Process, _) => "fold(e.process)",
            (Field::Device, _) => "fold(e.device)",
            (Field::Source, _) => "fold(e.source)",
            (Field::Identity, _) => "fold(e.identity)",
            (Field::Role, _) => "fold(e.role)",
            (Field::Tenant, _) => "fold(e.tenant)",
            (Field::Run, _) => "fold(e.run)",
            (Field::Color, _) => "fold(e.color)",
            (Field::GrpcMethod, _) => "fold(e.grpc_method)",
            (_, Place::Text(column) | Place::Number(column) | Place::Address(column)) => column,
        };
        order.push(Order {
            value,
            descending: key.descending,
        });
    }
    let last = match target {
        Target::Exchange => ["e.started", "e.seq"],
        Target::Message => ["m.time", "m.id"],
    };
    order.extend(last.map(|value| Order {
        value,
        descending: true,
    }));
    order
}

/// The index that reads rows in this order, or nearly so. `None` when the rows must be sorted.
pub(crate) fn index_in_order(target: Target, order: &[Order]) -> Option<&'static str> {
    let first = order.first()?;
    if target == Target::Message {
        // The order of the exchanges says little about the order of their messages.
        return (first.value == "m.time").then_some("stream_messages_time");
    }
    // PERF: equal rows follow from new to old. In an ascending order, the usual index would have
    // them the other way round, and half of a project can have the same method or status.
    Some(match first.value {
        "e.host_key" if first.descending => "exchanges_host",
        "e.host_key" => "exchanges_host_up",
        "e.method_key" if first.descending => "exchanges_method",
        "e.method_key" => "exchanges_method_up",
        "e.response_type_key" if first.descending => "exchanges_response_type_key",
        "e.response_type_key" => "exchanges_response_type_up",
        "e.status" if !first.descending => "exchanges_status_up",
        "e.started" => "exchanges_started",
        "e.path_key" => "exchanges_path",
        "e.duration_ms" => "exchanges_duration",
        "e.response_size" => "exchanges_response_size",
        "e.status" => "exchanges_status",
        _ => return None,
    })
}

/// Rows after the given values in this order. Rows without a value come last.
pub(crate) fn after(target: Target, order: &[Order], values: &[Parameter]) -> Condition {
    let mut alternatives = Vec::new();
    // PERF: when only the default order is used, comparing both columns at once lets SQLite jump
    // to the right place in the index.
    if let ([first, second], [started, seq]) = (order, values) {
        let mut condition = Condition::new("(");
        condition.push(first.value);
        condition.push(", ");
        condition.push(second.value);
        condition.push(") < (");
        condition.bind(started.clone());
        condition.push(", ");
        condition.bind(seq.clone());
        condition.push(")");
        return condition;
    }
    for (position, (column, value)) in order.iter().zip(values).enumerate() {
        if *value == Parameter::Null {
            // Nothing sorts after a missing value in this column.
            continue;
        }
        let mut condition = Condition::new("(");
        for (column, value) in order.iter().zip(values).take(position) {
            condition.push(column.value);
            condition.push(" IS ");
            condition.bind(value.clone());
            condition.push(" AND ");
        }
        condition.push("(");
        condition.push(column.value);
        condition.push(if column.descending { " < " } else { " > " });
        condition.bind(value.clone());
        condition.push(" OR ");
        condition.push(column.value);
        condition.push(" IS NULL))");
        alternatives.push(condition);
    }
    let mut condition = Condition::any(alternatives);
    if let (Some(first), Some(value)) = (order.first(), values.first())
        && target == Target::Exchange
        && first.value == "e.path_key"
    {
        // PERF: this adds nothing, but lets SQLite start at the right place in the index. Every
        // exchange has a path. Other columns can be empty, and empty values come last.
        condition.push(" AND ");
        condition.push(first.value);
        condition.push(if first.descending { " <= " } else { " >= " });
        condition.bind(value.clone());
    }
    condition
}
