//! Runs queries over stored exchanges, page by page.

use std::{
    fmt,
    str::FromStr,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use rawbyte_core::{Timestamp, id::ExchangeId};
use rawbyte_query::{Evaluator, Query};
use rusqlite::{params_from_iter, types::Value as Parameter};
use serde::{Deserialize, Serialize};

use crate::{
    compile::{self, Condition, Order},
    error::{Result, StoreError},
    exchange::{COLUMNS, Exchange, from_row},
    index::{self, IndexStatus},
    project::Reader,
    record::StoredRecord,
};

/// Most exchanges in one page.
pub const MAX_PAGE: u32 = 10_000;

/// Longest accepted cursor. Sorting by a long text puts that text in the cursor.
const MAX_CURSOR_BYTES: usize = 4 * 1024 * 1024;

/// Stops a running search from another thread.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// Creates a handle for one search.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops the search that uses this handle. It then fails with [`StoreError::Interrupted`].
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether [`Cancel::cancel`] was called.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Lets the database ask whether the current search was cancelled.
#[derive(Clone, Debug, Default)]
pub(crate) struct Current(Arc<Mutex<Option<Cancel>>>);

impl Current {
    fn set(&self, cancel: Option<Cancel>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = cancel;
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(Cancel::is_cancelled)
    }
}

/// How to run a search.
#[derive(Clone, Debug)]
pub struct SearchOptions {
    /// Most exchanges to return, up to [`MAX_PAGE`].
    pub page_size: u32,
    /// Where the last page ended. Start with `None`.
    pub cursor: Option<Cursor>,
    /// Return early after about this long, with what was found and a cursor to go on. It applies
    /// while candidates are checked one by one, which is the slow part of a search in bodies.
    pub budget: Option<Duration>,
    /// Stops the search from another thread.
    pub cancel: Cancel,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            page_size: 100,
            cursor: None,
            budget: None,
            cancel: Cancel::new(),
        }
    }
}

/// One page of results.
#[derive(Clone, Debug)]
pub struct Page {
    /// Matching exchanges in order.
    pub exchanges: Vec<Exchange>,
    /// Where to go on. `None` when there is nothing more. A last page that is exactly full still
    /// has one, and the page after it is empty.
    pub next: Option<Cursor>,
    /// Exchanges that could not be checked because a body is missing or corrupted. They may or may
    /// not match, so tell the user.
    pub unreadable: Vec<ExchangeId>,
    /// How far the index was behind. The result is complete either way.
    pub index: IndexStatus,
}

/// Marks a place in the results of one query.
///
/// It names the last exchange by its sort values, not by a count. New traffic therefore never
/// shifts, repeats or hides a row on the next page. Relative times such as `since:2h` keep counting
/// from the first page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor(String);

#[derive(Serialize, Deserialize)]
struct Position {
    /// Hash of the query, so that a cursor cannot be used with another one.
    query: String,
    now: Timestamp,
    /// Rows left under the query's own limit.
    left: Option<u32>,
    values: Vec<Key>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Key {
    None,
    Number(i64),
    Text(String),
    Bytes(Vec<u8>),
}

impl Cursor {
    fn new(position: &Position) -> Result<Self> {
        serde_json::to_string(position)
            .map(Self)
            .map_err(|error| StoreError::Damaged(format!("cannot write a page marker: {error}")))
    }

    fn read(&self, query: &str) -> Result<Position> {
        serde_json::from_str::<Position>(&self.0)
            .ok()
            .filter(|position| position.query == query)
            .ok_or(StoreError::InvalidCursor)
    }
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Cursor {
    type Err = StoreError;

    fn from_str(text: &str) -> Result<Self> {
        if text.len() > MAX_CURSOR_BYTES {
            return Err(StoreError::InvalidCursor);
        }
        Ok(Self(text.to_owned()))
    }
}

impl From<Key> for Parameter {
    fn from(key: Key) -> Self {
        match key {
            Key::None => Self::Null,
            Key::Number(number) => Self::Integer(number),
            Key::Text(text) => Self::Text(text),
            Key::Bytes(bytes) => Self::Blob(bytes),
        }
    }
}

impl TryFrom<Parameter> for Key {
    type Error = StoreError;

    fn try_from(value: Parameter) -> Result<Self> {
        Ok(match value {
            Parameter::Null => Self::None,
            Parameter::Integer(number) => Self::Number(number),
            Parameter::Text(text) => Self::Text(text),
            Parameter::Blob(bytes) => Self::Bytes(bytes),
            Parameter::Real(_) => {
                return Err(StoreError::Damaged("a sort value has a wrong type".into()));
            }
        })
    }
}

impl Reader {
    /// Finds exchanges, newest first unless the query sorts differently.
    ///
    /// The result is the same as testing every exchange with [`Evaluator`]. Only sorting by
    /// `title` depends on the index: exchanges that still wait for it sort as having none.
    pub fn search(&self, query: &Query, options: &SearchOptions) -> Result<Page> {
        self.current.set(Some(options.cancel.clone()));
        let result = self.run_search(query, options);
        self.current.set(None);
        match result {
            Err(StoreError::Database(error))
                if error.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted) =>
            {
                Err(StoreError::Interrupted)
            }
            other => other,
        }
    }

    fn run_search(&self, query: &Query, options: &SearchOptions) -> Result<Page> {
        let started = Instant::now();
        let query_hash = blake3::hash(query.to_string().as_bytes()).to_string();
        let order = compile::order(query.sort.iter().map(|key| key.value));
        let position = match &options.cursor {
            Some(cursor) => {
                let position = cursor.read(&query_hash)?;
                if position.values.len() != order.len() {
                    return Err(StoreError::InvalidCursor);
                }
                position
            }
            None => Position {
                query: query_hash,
                now: Timestamp::now(),
                left: query.limit.as_ref().map(|limit| limit.value),
                values: Vec::new(),
            },
        };
        let evaluator = Evaluator::new(query, position.now)
            .map_err(|error| StoreError::UnsupportedQuery(error.message))?;
        let condition = query
            .filter
            .as_ref()
            .map(|filter| compile::filter(&filter.value, position.now));
        let is_exact = condition
            .as_ref()
            .is_none_or(|condition| condition.is_exact);

        // One read transaction, so the index status and the rows belong to the same moment.
        let transaction = self.connection.unchecked_transaction()?;
        let mut page = Page {
            exchanges: Vec::new(),
            next: None,
            unreadable: Vec::new(),
            index: index::status(&transaction)?,
        };
        let wanted = options
            .page_size
            .clamp(1, MAX_PAGE)
            .min(position.left.unwrap_or(u32::MAX));
        if wanted == 0 {
            return Ok(page);
        }
        let wanted = usize::try_from(wanted).unwrap_or(usize::MAX);

        let statement = select(&order, condition, &position);
        let mut prepared = transaction.prepare_cached(&statement.sql)?;
        let mut rows = prepared.query(params_from_iter(statement.parameters))?;
        let first_key = prepared_columns();
        while let Some(row) = rows.next()? {
            if options.cancel.is_cancelled() {
                return Err(StoreError::Interrupted);
            }
            let (seq, exchange) = from_row(row)?;
            let mut matches = true;
            if !is_exact {
                let record = StoredRecord::new(&transaction, &self.bodies, seq, &exchange);
                matches = evaluator.matches(&record);
                match record.take_failure() {
                    None => {}
                    Some(StoreError::BodyMissing(_) | StoreError::BodyCorrupted(_)) => {
                        page.unreadable.push(exchange.id);
                        matches = false;
                    }
                    Some(error) => return Err(error),
                }
            }
            if matches {
                page.exchanges.push(exchange);
            }
            let is_full = page.exchanges.len() >= wanted;
            let is_late = options
                .budget
                .is_some_and(|budget| started.elapsed() >= budget);
            if is_full || is_late {
                let found = u32::try_from(page.exchanges.len()).unwrap_or(u32::MAX);
                let left = position.left.map(|left| left.saturating_sub(found));
                if left != Some(0) {
                    let values = (0..order.len())
                        .map(|number| {
                            Key::try_from(
                                row.get::<_, Parameter>(first_key.saturating_add(number))?,
                            )
                        })
                        .collect::<Result<_>>()?;
                    page.next = Some(Cursor::new(&Position {
                        query: position.query,
                        now: position.now,
                        left,
                        values,
                    })?);
                }
                return Ok(page);
            }
        }
        Ok(page)
    }
}

/// Number of columns before the sort values.
fn prepared_columns() -> usize {
    COLUMNS.split(',').count()
}

fn select(order: &[Order], condition: Option<Condition>, position: &Position) -> Condition {
    let mut statement = Condition::default();
    statement.push("SELECT ");
    statement.push(COLUMNS);
    for column in order {
        statement.push(", ");
        statement.push(column.value);
    }
    statement.push(" FROM exchanges e WHERE 1");
    if let Some(condition) = condition {
        statement.push(" AND ");
        statement.sql.push_str(&condition.sql);
        statement.parameters.extend(condition.parameters);
    }
    if !position.values.is_empty() {
        let values: Vec<Parameter> = position.values.iter().cloned().map(Into::into).collect();
        let after = compile::after(order, &values);
        statement.push(" AND ");
        statement.sql.push_str(&after.sql);
        statement.parameters.extend(after.parameters);
    }
    statement.push(" ORDER BY ");
    for (number, column) in order.iter().enumerate() {
        if number > 0 {
            statement.push(", ");
        }
        statement.push(column.value);
        // SQLite treats a missing value as the smallest, so it already comes last downwards.
        statement.push(if column.descending {
            " DESC"
        } else {
            " ASC NULLS LAST"
        });
    }
    statement
}
