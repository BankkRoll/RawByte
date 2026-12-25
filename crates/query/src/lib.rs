//! One parser for the query language used in every area.
//!
//! ```
//! use rawbyte_query::{Area, parse};
//!
//! let query = parse("(status:401 or status:403) and path~api", Area::Traffic)?;
//! assert_eq!(query.to_string(), "(status:401 or status:403) path~api");
//! # Ok::<(), rawbyte_query::QueryError>(())
//! ```
//!
//! # Rules
//!
//! - `-` binds first, then `and` (or a space), then `or`. So `a b or -c d` means
//!   `(a b) or ((-c) d)`.
//! - `:` and `~` touch the field and the value. Spaces are allowed around `=`, `<`, `<=`, `>` and
//!   `>=`.
//! - A value runs to the next space, quote or parenthesis, and to the next comma inside a list.
//!   Everything else is part of it, so `path~api/v1` and `host:[::1]` need no quotes.
//! - Only `=` starts a regular expression. `path:/api/v1` is plain text.
//! - Text ignores case unless the term starts with `cs:`. A regular expression follows its own
//!   `i` flag instead.
//! - A test on a missing value is false. `-` is always the exact opposite, so `-type:image` keeps
//!   records that have no type.
//! - Times are UTC unless they carry an offset. A date means the whole day: `since:2026-12-25`
//!   starts with that day and `after:2026-12-25` starts when it ends. The clock is never read
//!   here; the evaluator receives the current time.
//! - `sort` and `limit` belong to the whole query and stand outside parentheses.
//!
//! # Modules
//!
//! - [`field`]: every field with its type, areas and description
//! - [`tree`]: the syntax tree
//! - [`value`]: numbers, sizes, durations, times and networks
//! - [`pattern`]: regular expressions with bounded cost
//! - [`problem`]: errors with a position and a correction
//! - [`complete`](mod@complete): autocomplete
//! - [`matching`]: how text is compared
//! - [`evaluate`]: the reference meaning of a query
//! - [`limits`]: the largest accepted query

pub mod complete;
pub mod evaluate;
pub mod field;
mod format;
mod lexer;
pub mod limits;
pub mod matching;
mod nearest;
mod parser;
pub mod pattern;
pub mod problem;
pub mod span;
pub mod tree;
pub mod value;

pub use complete::{Completion, Suggestion, Vocabulary, complete};
pub use evaluate::{Evaluator, FieldValue, Record};
pub use field::{Area, Field, FieldInfo, ValueType};
pub use matching::Needle;
pub use parser::parse;
pub use pattern::Pattern;
pub use problem::{Fix, Problem, ProblemCode, QueryError};
pub use span::{Located, Span};
pub use tree::{Case, Choice, Comparison, Expr, FieldTest, Query, QueryTree, SortKey, Test, Word};
pub use value::{Bounds, Moment, Network, Precision, Value};
