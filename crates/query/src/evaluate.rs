//! The reference meaning of a query.
//!
//! Other ways to run a query, such as SQL, must give the same result as [`Evaluator`].

use std::{borrow::Cow, cmp::Ordering, net::IpAddr};

use rawbyte_core::Timestamp;
use regex::bytes::Regex;

use crate::{
    field::{Field, ValueType},
    matching::{Needle, fold},
    pattern::PatternError,
    tree::{Case, Choice, Comparison, Expr, FieldTest, Query, SortKey, Test},
    value::{Bounds, Network, Value},
};

/// One value of a field. The variant must fit the field's [`ValueType`]; a value of another type
/// never matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue<'a> {
    /// Text, a host, a keyword or a full content type with its parameters. Any bytes.
    Text(Cow<'a, [u8]>),
    /// A header, cookie or parameter.
    Pair {
        /// Its name.
        name: Cow<'a, [u8]>,
        /// Its value.
        value: Cow<'a, [u8]>,
    },
    /// A number, a size in bytes or a duration in milliseconds.
    Number(u64),
    /// A moment.
    Time(Timestamp),
    /// An IP address.
    Address(IpAddr),
    /// The value of a flag that is set.
    Present,
}

impl<'a> FieldValue<'a> {
    /// A text value.
    pub fn text(text: &'a (impl AsRef<[u8]> + ?Sized)) -> Self {
        Self::Text(Cow::Borrowed(text.as_ref()))
    }

    /// A name with its value.
    pub fn pair(
        name: &'a (impl AsRef<[u8]> + ?Sized),
        value: &'a (impl AsRef<[u8]> + ?Sized),
    ) -> Self {
        Self::Pair {
            name: Cow::Borrowed(name.as_ref()),
            value: Cow::Borrowed(value.as_ref()),
        }
    }

    fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Number(number) => Some(i64::try_from(*number).unwrap_or(i64::MAX)),
            Self::Time(time) => Some(time.as_millis()),
            _ => None,
        }
    }
}

/// Something a query can test.
pub trait Record {
    /// Every value of a field. Empty when the field is missing.
    fn values(&self, field: Field) -> Vec<FieldValue<'_>>;

    /// The texts that plain words search. A word must be found whole inside one of them.
    fn indexed_text(&self) -> Vec<Cow<'_, [u8]>>;
}

/// A query that is ready to test records.
#[derive(Clone, Debug)]
pub struct Evaluator {
    filter: Option<Node>,
    sort: Vec<SortKey>,
    limit: Option<u32>,
}

#[derive(Clone, Debug)]
enum Node {
    And(Vec<Node>),
    Or(Vec<Node>),
    Not(Box<Node>),
    Word(Needle),
    Field(Field, Check),
}

#[derive(Clone, Debug)]
enum Check {
    Exists,
    Ranges(Vec<Bounds>),
    Exact(Vec<Exact>),
    Contains(Needle),
    Matches(Regex),
    CompareField(Comparison, Field),
}

#[derive(Clone, Debug)]
enum Exact {
    Text(Needle),
    Media(Needle),
    Pair(Needle, Option<Needle>),
    Network(Network),
}

impl Evaluator {
    /// Prepares a query. Relative times count back from `now`.
    pub fn new(query: &Query, now: Timestamp) -> Result<Self, PatternError> {
        Ok(Self {
            filter: query
                .filter
                .as_ref()
                .map(|filter| prepare(&filter.value, now))
                .transpose()?,
            sort: query.sort.iter().map(|key| key.value).collect(),
            limit: query.limit.as_ref().map(|limit| limit.value),
        })
    }

    /// Whether the record passes the filter. Order and limit do not matter here.
    pub fn matches(&self, record: &impl Record) -> bool {
        self.filter.as_ref().is_none_or(|node| node.matches(record))
    }

    /// Orders two records by the sort terms. Records without a value come last in either
    /// direction, and text is compared by its folded bytes.
    pub fn compare<R: Record>(&self, left: &R, right: &R) -> Ordering {
        self.sort
            .iter()
            .map(|key| {
                let value = |record: &R| record.values(key.field).first().and_then(SortValue::new);
                match (value(left), value(right)) {
                    (Some(left), Some(right)) if key.descending => right.cmp(&left),
                    (Some(left), Some(right)) => left.cmp(&right),
                    (left, right) => right.is_some().cmp(&left.is_some()),
                }
            })
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }

    /// Filters, sorts and limits. Records that sort equally keep their order.
    pub fn select<'a, R: Record>(&self, records: impl IntoIterator<Item = &'a R>) -> Vec<&'a R> {
        let mut found: Vec<_> = records
            .into_iter()
            .filter(|record| self.matches(*record))
            .collect();
        found.sort_by(|left, right| self.compare(*left, *right));
        if let Some(limit) = self.limit {
            found.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        }
        found
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SortValue {
    Integer(i64),
    Address(IpAddr),
    Text(Vec<u8>),
}

impl SortValue {
    fn new(value: &FieldValue<'_>) -> Option<Self> {
        match value {
            FieldValue::Number(_) | FieldValue::Time(_) => value.as_integer().map(Self::Integer),
            FieldValue::Address(address) => Some(Self::Address(address.to_canonical())),
            FieldValue::Text(text) => Some(Self::Text(fold(text).into_owned())),
            FieldValue::Pair { .. } | FieldValue::Present => None,
        }
    }
}

// The depth of a checked query is limited, so recursion is safe here.
fn prepare(expr: &Expr, now: Timestamp) -> Result<Node, PatternError> {
    let all = |parts: &[crate::span::Located<Expr>]| {
        parts
            .iter()
            .map(|part| prepare(&part.value, now))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(match expr {
        Expr::And(parts) => Node::And(all(parts)?),
        Expr::Or(parts) => Node::Or(all(parts)?),
        Expr::Not(part) => Node::Not(Box::new(prepare(&part.value, now)?)),
        Expr::Word(word) => Node::Word(Needle::new(&word.text, word.case)),
        Expr::Field(term) => Node::Field(term.field.value, prepare_test(term, now)?),
    })
}

fn prepare_test(term: &FieldTest, now: Timestamp) -> Result<Check, PatternError> {
    let test = &term.test.value;
    if let Some(ranges) = test.ranges(now) {
        return Ok(Check::Ranges(ranges));
    }
    let exact = |choice: &Choice| match choice {
        Choice::Exact(value) => exact(term.field.value, value, term.case),
        Choice::Between(..) => None,
    };
    Ok(match test {
        Test::Exists => Check::Exists,
        Test::Is(choice) => Check::Exact(exact(choice).into_iter().collect()),
        Test::OneOf(choices) => Check::Exact(
            choices
                .iter()
                .filter_map(|choice| exact(&choice.value))
                .collect(),
        ),
        Test::Contains(part) => Check::Contains(Needle::new(part, term.case)),
        Test::Matches(pattern) => Check::Matches(pattern.compile()?),
        Test::CompareField(comparison, other) => Check::CompareField(*comparison, other.value),
        Test::Compare(..) => Check::Ranges(Vec::new()),
    })
}

fn exact(field: Field, value: &Value, case: Case) -> Option<Exact> {
    match value {
        Value::Text(text) if field.value_type() == ValueType::Media => {
            Some(Exact::Media(Needle::new(text, case)))
        }
        Value::Text(text) => Some(Exact::Text(Needle::new(text, case))),
        Value::Pair { name, value } => Some(Exact::Pair(
            Needle::new(name, case),
            value.as_ref().map(|value| Needle::new(value, case)),
        )),
        Value::Network(network) => Some(Exact::Network(*network)),
        Value::Number(_) | Value::Size(_) | Value::Duration(_) | Value::Time(_) => None,
    }
}

impl Node {
    fn matches(&self, record: &impl Record) -> bool {
        match self {
            Self::And(parts) => parts.iter().all(|part| part.matches(record)),
            Self::Or(parts) => parts.iter().any(|part| part.matches(record)),
            Self::Not(part) => !part.matches(record),
            Self::Word(needle) => record.indexed_text().iter().any(|text| needle.is_in(text)),
            Self::Field(field, Check::CompareField(comparison, other)) => {
                let integer = |field| record.values(field).first()?.as_integer();
                match (integer(*field), integer(*other)) {
                    (Some(left), Some(right)) => comparison.holds(&left, &right),
                    _ => false,
                }
            }
            Self::Field(field, check) => record
                .values(*field)
                .iter()
                .any(|value| check.accepts(*field, value)),
        }
    }
}

impl Check {
    fn accepts(&self, field: Field, value: &FieldValue<'_>) -> bool {
        match self {
            Self::Exists => true,
            Self::Ranges(ranges) => value
                .as_integer()
                .is_some_and(|value| ranges.iter().any(|range| range.contains(value))),
            Self::Exact(choices) => choices.iter().any(|choice| choice.accepts(value)),
            Self::Contains(needle) => {
                whole_text(field, value).is_some_and(|text| needle.is_in(&text))
            }
            Self::Matches(regex) => {
                whole_text(field, value).is_some_and(|text| regex.is_match(&text))
            }
            // Needs the whole record, so the caller handles it.
            Self::CompareField(..) => false,
        }
    }
}

impl Exact {
    fn accepts(&self, value: &FieldValue<'_>) -> bool {
        match (self, value) {
            (Self::Text(needle), FieldValue::Text(text)) => needle.equals(text),
            (Self::Media(needle), FieldValue::Text(text)) => needle.is_media_type(text),
            (Self::Pair(name, expected), FieldValue::Pair { name: n, value: v }) => {
                name.equals(n) && expected.as_ref().is_none_or(|expected| expected.equals(v))
            }
            (Self::Network(network), FieldValue::Address(address)) => network.contains(*address),
            _ => false,
        }
    }
}

/// The text that `~` and regular expressions search. A pair is searched as `name: value` for
/// headers and as `name=value` for the rest.
fn whole_text<'a>(field: Field, value: &'a FieldValue<'_>) -> Option<Cow<'a, [u8]>> {
    match value {
        FieldValue::Text(text) => Some(Cow::Borrowed(text)),
        FieldValue::Pair { name, value } => {
            let separator: &[u8] = match field.value_type() {
                ValueType::Pair('=') => b"=",
                _ => b": ",
            };
            Some(Cow::Owned([name, separator, value].concat()))
        }
        _ => None,
    }
}
