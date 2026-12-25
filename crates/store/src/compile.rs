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
    Bounds, Case, Choice, Comparison, Expr, Field, FieldTest, Network, SortKey, Test, Value,
    ValueType, matching::fold,
};
use rusqlite::types::Value as Parameter;

use crate::{database::address_key, exchange::GRAPHQL};

/// Most pieces of one search text that are looked up. More pieces narrow the result only a little
/// and each one costs a lookup.
const MAX_PIECES: usize = 12;

/// A piece of SQL with its parameters.
#[derive(Clone, Debug, Default)]
pub(crate) struct Condition {
    pub(crate) sql: String,
    pub(crate) parameters: Vec<Parameter>,
    /// Whether it lets through nothing but matches.
    pub(crate) is_exact: bool,
}

impl Condition {
    fn new(sql: &'static str) -> Self {
        Self {
            sql: sql.to_owned(),
            parameters: Vec::new(),
            is_exact: true,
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

    fn append(&mut self, other: Self) {
        self.sql.push_str(&other.sql);
        self.parameters.extend(other.parameters);
        self.is_exact &= other.is_exact;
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
    /// Only in the messages. The full-text columns narrow the search.
    Message(&'static str),
    /// A fixed fact about every exchange.
    One,
    /// Never present on an exchange.
    Nothing,
}

fn place(field: Field) -> Place {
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

// The depth of a checked query is limited, so recursion is safe here.
pub(crate) fn filter(expression: &Expr, now: Timestamp) -> Condition {
    let each = |parts: &[rawbyte_query::Located<Expr>]| {
        parts.iter().map(|part| filter(&part.value, now)).collect()
    };
    match expression {
        Expr::And(parts) => Condition::all(each(parts)),
        Expr::Or(parts) => Condition::any(each(parts)),
        Expr::Not(part) => filter(&part.value, now).not(),
        Expr::Word(word) => narrowed("", &[&word.text]).unwrap_or_else(Condition::undecided),
        Expr::Field(term) => field_test(term, now),
    }
}

fn field_test(term: &FieldTest, now: Timestamp) -> Condition {
    let field = term.field.value;
    let test = &term.test.value;
    if field == Field::Type {
        let on = |field| {
            let mut term = term.clone();
            term.field.value = field;
            field_test(&term, now)
        };
        return Condition::any(vec![on(Field::RequestType), on(Field::ResponseType)]);
    }
    if field == Field::Auth {
        return match test {
            Test::Exists => Condition::new("e.auth = 1"),
            _ => Condition::undecided(),
        };
    }
    let condition = match place(field) {
        Place::Text(column) => text_test(field, column, test, term.case),
        Place::Number(column) => number_test(column, test, now),
        Place::Address(column) => address_test(column, test),
        Place::Label(label) => label_test(label, test, term.case),
        Place::Message(columns) => message_test(field, columns, test),
        Place::One => number_test("1", test, now),
        Place::Nothing => Condition::never(),
    };
    if is_late(field) {
        let waiting = Condition::new(WAITING).inexact();
        return Condition::any(vec![waiting, condition]);
    }
    condition
}

/// Exchanges that are newer than their index entry.
const WAITING: &str = "e.seq IN (SELECT exchange FROM index_queue)";

fn choices(test: &Test) -> Option<Vec<&Choice>> {
    match test {
        Test::Is(choice) => Some(vec![choice]),
        Test::OneOf(choices) => Some(choices.iter().map(|choice| &choice.value).collect()),
        _ => None,
    }
}

fn text_test(field: Field, column: &'static str, test: &Test, case: Case) -> Condition {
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
    match test {
        Test::Exists => {
            let mut condition = Condition::new("(");
            condition.push(column);
            condition.push(" IS NOT NULL)");
            condition
        }
        Test::Contains(wanted) => {
            let exact = contains(column, wanted, case);
            // The path is part of the request head, so the index can find it without a scan.
            match (field, narrowed("{request_head} : ", &[wanted])) {
                (Field::Path | Field::Query, Some(narrowed)) => {
                    let is_exact = exact.is_exact;
                    let mut both = Condition::all(vec![narrowed, exact]);
                    both.is_exact = is_exact;
                    both
                }
                _ => exact,
            }
        }
        _ => Condition::undecided(),
    }
}

/// Compares folded text. For the case-sensitive form, the text itself.
fn equals(column: &'static str, text: &str, case: Case) -> Condition {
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
    match case {
        Case::Ignore => {
            condition.push("fold(");
            condition.push(column);
            condition.push("), ");
            condition.bind(folded(text));
        }
        Case::Sensitive => {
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

fn number_test(column: &'static str, test: &Test, now: Timestamp) -> Condition {
    if let Some(ranges) = test.ranges(now) {
        return Condition::any(ranges.iter().map(|range| within(column, *range)).collect());
    }
    match test {
        Test::Exists => {
            let mut condition = Condition::new("(");
            condition.push(column);
            condition.push(" IS NOT NULL)");
            condition
        }
        Test::CompareField(comparison, other) => match place(other.value) {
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

fn within(column: &'static str, range: Bounds) -> Condition {
    let mut condition = Condition::new("(");
    condition.push(column);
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

fn message_test(field: Field, columns: &'static str, test: &Test) -> Condition {
    match test {
        Test::Exists => match field {
            Field::RequestBody => Condition::new(HAS_REQUEST_BODY),
            Field::ResponseBody => Condition::new(HAS_RESPONSE_BODY),
            Field::Body => Condition::any(vec![
                Condition::new(HAS_REQUEST_BODY),
                Condition::new(HAS_RESPONSE_BODY),
            ]),
            _ => Condition::undecided(),
        },
        Test::Contains(wanted) => narrowed(columns, &[wanted]).unwrap_or_else(Condition::undecided),
        _ => match choices(test) {
            Some(choices) => Condition::any(
                choices
                    .iter()
                    .map(|choice| {
                        let found = match choice {
                            Choice::Exact(Value::Text(wanted)) => narrowed(columns, &[wanted]),
                            Choice::Exact(Value::Pair { name, value }) => match value {
                                Some(value) => narrowed(columns, &[name, value]),
                                None => narrowed(columns, &[name]),
                            },
                            _ => None,
                        };
                        found.unwrap_or_else(Condition::undecided)
                    })
                    .collect(),
            ),
            None => Condition::undecided(),
        },
    }
}

const HAS_REQUEST_BODY: &str = "EXISTS (SELECT 1 FROM messages m WHERE m.exchange = e.seq \
    AND m.side = 0 AND m.body IS NOT NULL)";
const HAS_RESPONSE_BODY: &str = "EXISTS (SELECT 1 FROM messages m WHERE m.exchange = e.seq \
    AND m.side = 1 AND m.body IS NOT NULL)";

/// Exchanges whose indexed text has every piece of every text, and those not indexed yet.
///
/// Returns `None` when the texts are too short for the index.
fn narrowed(columns: &'static str, texts: &[&String]) -> Option<Condition> {
    let pieces: Vec<String> = texts.iter().flat_map(|text| pieces(text)).collect();
    if pieces.is_empty() {
        return None;
    }
    let mut condition = Condition::new("(e.seq IN (SELECT rowid FROM search WHERE search MATCH ");
    condition.bind(format!("{columns}({})", pieces.join(" AND ")));
    condition.push(") OR ");
    condition.push(WAITING);
    condition.push(")");
    Some(condition.inexact())
}

/// Quoted pieces of three characters, spread evenly over the text.
fn pieces(text: &str) -> Vec<String> {
    let characters: Vec<char> = folded(text).chars().collect();
    let all: Vec<&[char]> = characters
        .windows(3)
        // A zero character would end the search expression.
        .filter(|piece| !piece.contains(&'\0'))
        .collect();
    let step = all.len().div_ceil(MAX_PIECES).max(1);
    let mut pieces: Vec<String> = all
        .iter()
        .step_by(step)
        .chain(all.last())
        .map(|piece| {
            // In the full-text language, a quote inside quotes is written twice.
            let piece: String = piece.iter().collect();
            format!("\"{}\"", piece.replace('"', "\"\""))
        })
        .collect();
    pieces.sort_unstable();
    pieces.dedup();
    pieces
}

/// One column of the result order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Order {
    /// SQL for the value that is sorted.
    pub(crate) value: &'static str,
    pub(crate) descending: bool,
}

/// The full order of a search. It ends with a unique column, so it is always the same.
///
/// Without sort terms, and among equal rows, the newest exchange comes first.
pub(crate) fn order(keys: impl IntoIterator<Item = SortKey>) -> Vec<Order> {
    let mut order = Vec::new();
    for key in keys {
        let value = match key.field {
            Field::Ip => "address_key(e.ip)",
            Field::Method => "fold(e.method)",
            Field::Scheme => "fold(e.scheme)",
            Field::Host => "fold(e.host)",
            Field::Path => "fold(e.path)",
            Field::RequestType => "fold(e.request_type)",
            Field::ResponseType => "fold(e.response_type)",
            Field::Title => "fold(e.title)",
            Field::Redirect => "fold(e.redirect)",
            Field::Protocol => "fold(e.protocol)",
            Field::Tls => "fold(e.tls)",
            Field::Process => "fold(e.process)",
            Field::Device => "fold(e.device)",
            Field::Source => "fold(e.source)",
            Field::Identity => "fold(e.identity)",
            Field::Role => "fold(e.role)",
            Field::Tenant => "fold(e.tenant)",
            Field::Run => "fold(e.run)",
            Field::Color => "fold(e.color)",
            Field::GrpcMethod => "fold(e.grpc_method)",
            other => match place(other) {
                Place::Text(column) | Place::Number(column) => column,
                // The value is the same for every exchange, or there is none.
                _ => continue,
            },
        };
        order.push(Order {
            value,
            descending: key.descending,
        });
    }
    for value in ["e.started", "e.seq"] {
        order.push(Order {
            value,
            descending: true,
        });
    }
    order
}

/// Rows after the given values in this order. Rows without a value come last.
pub(crate) fn after(order: &[Order], values: &[Parameter]) -> Condition {
    let mut alternatives = Vec::new();
    // PERF: when only the default order is used, comparing both columns at once lets SQLite jump
    // to the right place in the index.
    if let ([_, _], [started, seq]) = (order, values) {
        let mut condition = Condition::new("(e.started, e.seq) < (");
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
    Condition::any(alternatives)
}
