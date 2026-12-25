//! The syntax tree.
//!
//! [`QueryTree`] is plain data that a filter builder can assemble and change. [`Query`] wraps a
//! tree that passed every check, so code that runs queries accepts only a [`Query`].

use std::ops::Deref;

use serde::{Deserialize, Serialize};

use crate::{
    field::{Area, Field},
    format,
    limits::MAX_DEPTH,
    parser,
    pattern::Pattern,
    problem::{Problem, ProblemCode, QueryError},
    span::{Located, Span},
    value::{Bounds, Value},
};

use rawbyte_core::Timestamp;

/// Each pair of parentheses can hold an `or` of `and`s, so it adds up to two levels to the tree.
const MAX_NESTING: usize = 2 * (MAX_DEPTH + 1);

/// A query that was checked. It holds valid fields, values and patterns within every limit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Query(QueryTree);

impl Query {
    pub(crate) const fn new(tree: QueryTree) -> Self {
        Self(tree)
    }

    /// Takes the tree out, for editing.
    pub fn into_tree(self) -> QueryTree {
        self.0
    }
}

impl Deref for Query {
    type Target = QueryTree;

    fn deref(&self) -> &QueryTree {
        &self.0
    }
}

/// A filter with its order and size.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryTree {
    /// What a record must match. Without a filter every record matches.
    #[serde(default)]
    pub filter: Option<Located<Expr>>,
    /// Sort keys, most important first.
    #[serde(default)]
    pub sort: Vec<Located<SortKey>>,
    /// Most records to return.
    #[serde(default)]
    pub limit: Option<Located<u32>>,
}

impl QueryTree {
    /// Checks a tree that was built or changed by hand, for example by the filter builder.
    ///
    /// The tree must have the shape the parser produces, so an empty group or a value of the wrong
    /// type is refused instead of being repaired in silence. Positions in the result refer to the
    /// formatted text.
    pub fn check(&self, area: Area) -> Result<Query, QueryError> {
        let invalid = || {
            QueryError::from(Problem::new(
                ProblemCode::InvalidTree,
                Span::default(),
                "This filter has an empty group or a value that does not fit its field.",
            ))
        };
        if self
            .filter
            .as_ref()
            .is_some_and(|filter| !filter.value.fits_depth(MAX_NESTING))
        {
            return Err(Problem::too_deep(Span::default()).into());
        }
        let query = parser::parse(&format::tree(self), area)?;
        if query.0 == *self {
            Ok(query)
        } else {
            Err(invalid())
        }
    }
}

/// A condition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Expr {
    /// Every part matches. It has at least two parts.
    And(Vec<Located<Expr>>),
    /// At least one part matches. It has at least two parts.
    Or(Vec<Located<Expr>>),
    /// The part does not match.
    Not(Box<Located<Expr>>),
    /// The indexed text contains a word or phrase.
    Word(Word),
    /// A field passes a test.
    Field(FieldTest),
}

impl Expr {
    /// Stops at the limit, so a tree of any depth is safe to measure.
    fn fits_depth(&self, left: usize) -> bool {
        match self {
            Self::And(parts) | Self::Or(parts) => left
                .checked_sub(1)
                .is_some_and(|left| parts.iter().all(|part| part.value.fits_depth(left))),
            Self::Not(part) => left
                .checked_sub(1)
                .is_some_and(|left| part.value.fits_depth(left)),
            Self::Word(_) | Self::Field(_) => true,
        }
    }
}

/// Whether letter case counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Case {
    /// Upper and lower case are the same.
    #[default]
    Ignore,
    /// Case must match. Written `cs:`.
    Sensitive,
}

/// Plain words that search the indexed text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    /// The text to find, never empty. A quoted phrase is one word.
    pub text: String,
    /// Whether letter case counts.
    #[serde(default)]
    pub case: Case,
}

/// A test on one field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldTest {
    /// The field.
    pub field: Located<Field>,
    /// The test. Its position covers the operator and the value.
    pub test: Located<Test>,
    /// Whether letter case counts. Always [`Case::Ignore`] for fields that are not text and for
    /// regular expressions, which have their own flag.
    #[serde(default)]
    pub case: Case,
}

/// What a field must satisfy. A list field passes when any of its values passes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Test {
    /// `has:field`: at least one value exists, even an empty one.
    Exists,
    /// `field:value` or `field:from..to`.
    Is(Choice),
    /// `field:(a,b)`: any entry matches. It has at least one entry.
    OneOf(Vec<Located<Choice>>),
    /// `field~text`.
    Contains(String),
    /// `field=/pattern/flags`.
    Matches(Pattern),
    /// `field>value`. The operator is never [`Comparison::Equal`], which is [`Test::Is`].
    Compare(Comparison, Value),
    /// `field > other`. Fails when either value is missing.
    CompareField(Comparison, Located<Field>),
}

impl Test {
    /// Turns a test on a number, size, duration or time into ranges. The test passes when the
    /// value is in any of them. Returns nothing for every other test.
    pub fn ranges(&self, now: Timestamp) -> Option<Vec<Bounds>> {
        match self {
            Self::Is(choice) => Some(vec![choice.bounds(now)?]),
            Self::OneOf(choices) => choices
                .iter()
                .map(|choice| choice.value.bounds(now))
                .collect(),
            Self::Compare(comparison, value) => Some(vec![comparison.bounds(value.bounds(now)?)]),
            Self::Exists | Self::Contains(_) | Self::Matches(_) | Self::CompareField(..) => None,
        }
    }
}

/// One accepted value or range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Choice {
    /// Exactly this value.
    Exact(Value),
    /// From the first value to the second, both included.
    Between(Value, Value),
}

impl Choice {
    fn bounds(&self, now: Timestamp) -> Option<Bounds> {
        match self {
            Self::Exact(value) => value.bounds(now),
            Self::Between(from, to) => Some(Bounds {
                first: from.bounds(now)?.first,
                last: to.bounds(now)?.last,
            }),
        }
    }
}

/// How two values are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    /// `<`
    Less,
    /// `<=`
    AtMost,
    /// `=`, only between two fields.
    Equal,
    /// `>=`
    AtLeast,
    /// `>`
    Greater,
}

impl Comparison {
    /// The operator as written.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Less => "<",
            Self::AtMost => "<=",
            Self::Equal => "=",
            Self::AtLeast => ">=",
            Self::Greater => ">",
        }
    }

    /// Applies the operator to two values.
    pub fn holds<T: Ord>(self, left: &T, right: &T) -> bool {
        match self {
            Self::Less => left < right,
            Self::AtMost => left <= right,
            Self::Equal => left == right,
            Self::AtLeast => left >= right,
            Self::Greater => left > right,
        }
    }

    /// The values that pass when compared with a period, such as a whole day.
    const fn bounds(self, period: Bounds) -> Bounds {
        let (first, last) = match self {
            Self::Less => (i64::MIN, period.first.saturating_sub(1)),
            Self::AtMost => (i64::MIN, period.last),
            Self::Equal => (period.first, period.last),
            Self::AtLeast => (period.first, i64::MAX),
            Self::Greater => (period.last.saturating_add(1), i64::MAX),
        };
        Bounds { first, last }
    }
}

/// One `sort:` term.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortKey {
    /// The field to sort by.
    pub field: Field,
    /// Largest or latest first. Written `sort:-field`. Records without a value always come last.
    #[serde(default)]
    pub descending: bool,
}
