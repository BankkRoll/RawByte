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

use rawbyte_core::{
    Timestamp,
    id::{ExchangeId, StreamId},
};
use rawbyte_query::{Evaluator, Query};
use rusqlite::{Row, params_from_iter, types::Value as Parameter};
use serde::{Deserialize, Serialize};

use crate::{
    compile::{self, Compiler, Condition, MediaTypes, Order, Target},
    error::{Result, StoreError},
    exchange::{self, COLUMNS, Exchange, from_row},
    index::{self, IndexStatus},
    project::Reader,
    record::{StoredRecord, StreamRecord},
    stream::{self, StreamMessage, message_from_row},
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

/// A stream message that a search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundMessage {
    /// The stream it belongs to.
    pub stream: StreamId,
    /// The exchange that opened the stream.
    pub exchange: Option<ExchangeId>,
    /// The message.
    pub message: StreamMessage,
}

/// One page of stream messages.
#[derive(Clone, Debug)]
pub struct MessagePage {
    /// Matching messages in order.
    pub messages: Vec<FoundMessage>,
    /// Where to go on, as in [`Page::next`].
    pub next: Option<Cursor>,
    /// Messages that could not be checked because their content is missing or corrupted, as stream
    /// and position.
    pub unreadable: Vec<(StreamId, u64)>,
    /// How far the index was behind. The result is complete either way.
    pub index: IndexStatus,
}

/// How many rows are looked at one by one in the order of the result, before the full-text index
/// is asked. A word that is in most rows fills the page from here.
const FIRST_LOOK: u32 = 2000;

/// The same for a query that does not need the full-text index, where a look costs much less.
const FIRST_LOOK_WITHOUT_INDEX: u32 = 20_000;

/// How many rows a search looks at before it asks for the matches only. Any numbers above zero give
/// the same result.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FirstLook {
    pub(crate) with_index: u32,
    pub(crate) without_index: u32,
}

impl Default for FirstLook {
    fn default() -> Self {
        Self {
            with_index: FIRST_LOOK,
            without_index: FIRST_LOOK_WITHOUT_INDEX,
        }
    }
}

/// The end of a first look.
#[derive(Clone, Copy)]
struct Look {
    most: u32,
    /// Whether it ends early when matches are rare.
    ends_early: bool,
}

/// What one kind of row needs to be searched.
trait Hit: Sized {
    const TARGET: Target;
    /// Read by `read`.
    const COLUMNS: &'static str;
    const TABLE: &'static str;
    /// Joined tables when rows are read in the order of an index of `TABLE`.
    const JOINED_IN_ORDER: &'static str;
    /// Joined tables in any order that SQLite prefers.
    const JOINED: &'static str;
    type Name;

    fn read(row: &Row<'_>) -> Result<(i64, Self)>;

    fn name(&self) -> Self::Name;

    /// Whether the query language finds it. An error means that its content cannot be read.
    fn is_match(&self, evaluator: &Evaluator, reader: &Reader, seq: i64) -> Result<bool>;
}

impl Hit for Exchange {
    const TARGET: Target = Target::Exchange;
    const COLUMNS: &'static str = COLUMNS;
    const TABLE: &'static str = "exchanges e";
    const JOINED_IN_ORDER: &'static str = "";
    const JOINED: &'static str = "";
    type Name = ExchangeId;

    fn read(row: &Row<'_>) -> Result<(i64, Self)> {
        from_row(row)
    }

    fn name(&self) -> ExchangeId {
        self.id
    }

    fn is_match(&self, evaluator: &Evaluator, reader: &Reader, seq: i64) -> Result<bool> {
        let record = StoredRecord::new(&reader.connection, &reader.bodies, seq, self);
        let matches = evaluator.matches(&record);
        record.take_failure().map_or(Ok(matches), Err)
    }
}

impl Hit for FoundMessage {
    const TARGET: Target = Target::Message;
    const COLUMNS: &'static str = FOUND_COLUMNS;
    const TABLE: &'static str = "stream_messages m";
    const JOINED_IN_ORDER: &'static str = " CROSS JOIN streams s ON s.seq = m.stream \
        LEFT JOIN exchanges e ON e.seq = s.exchange";
    const JOINED: &'static str = " JOIN streams s ON s.seq = m.stream \
        LEFT JOIN exchanges e ON e.seq = s.exchange";
    type Name = (StreamId, u64);

    fn read(row: &Row<'_>) -> Result<(i64, Self)> {
        let damaged = || StoreError::Damaged("a stream has a wrong identifier".into());
        let (id, message) = message_from_row(row)?;
        let stream: String = row.get(10)?;
        let exchange: Option<String> = row.get(11)?;
        let found = Self {
            stream: stream.parse().map_err(|_| damaged())?,
            exchange: exchange
                .map(|exchange| exchange.parse().map_err(|_| damaged()))
                .transpose()?,
            message,
        };
        Ok((id, found))
    }

    fn name(&self) -> (StreamId, u64) {
        (self.stream, self.message.position)
    }

    fn is_match(&self, evaluator: &Evaluator, reader: &Reader, _: i64) -> Result<bool> {
        let (connection, bodies) = (&reader.connection, &reader.bodies);
        let stream = stream::load(connection, self.stream)?;
        let opener = match self.exchange {
            Some(id) => {
                let seq = exchange::find(connection, id)?;
                Some((seq, exchange::load(connection, seq)?))
            }
            None => None,
        };
        let opener = opener
            .as_ref()
            .map(|(seq, exchange)| StoredRecord::new(connection, bodies, *seq, exchange));
        let record = StreamRecord::new(connection, bodies, &self.message, &stream, opener)?;
        let matches = evaluator.matches(&record);
        record.take_failure().map_or(Ok(matches), Err)
    }
}

/// The columns of `message_from_row` with the stream and the exchange that opened it.
const FOUND_COLUMNS: &str = "m.id, m.position, m.time, m.direction, m.kind, m.content, m.body, \
    m.size, m.wire_size, m.completeness, s.id, e.id";

/// What a search collects.
struct Collected<T: Hit> {
    found: Vec<T>,
    unreadable: Vec<T::Name>,
    /// Where to go on, unless everything was looked at.
    next: Option<Vec<Key>>,
}

/// One search while it runs.
struct Run<'a> {
    reader: &'a Reader,
    evaluator: Evaluator,
    order: Vec<Order>,
    wanted: usize,
    options: &'a SearchOptions,
    started: Instant,
}

/// How reading a statement ended.
enum End {
    /// The page is full or the time is over.
    Page,
    /// There were no more rows.
    Rows,
    /// Looking at single rows does not pay off.
    TooRare,
}

impl Reader {
    /// Finds exchanges, newest first unless the query sorts differently.
    ///
    /// The result is the same as testing every exchange with [`Evaluator`]. Only sorting by
    /// `title` depends on the index: exchanges that still wait for it sort as having none.
    pub fn search(&self, query: &Query, options: &SearchOptions) -> Result<Page> {
        let (collected, next, index) = self.find::<Exchange>(query, options)?;
        Ok(Page {
            exchanges: collected.found,
            next,
            unreadable: collected.unreadable,
            index,
        })
    }

    /// Finds stream messages, newest first unless the query sorts differently.
    ///
    /// Plain words and `body` search the first 1 MiB of each message. `ws.direction`, `event` (the
    /// kind of the message), `time`, `size`, `protocol` and `identity` are those of the message
    /// and its stream. The connection, path, labels and the like are those of the exchange that
    /// opened the stream. A message has no other fields.
    pub fn search_messages(&self, query: &Query, options: &SearchOptions) -> Result<MessagePage> {
        let (collected, next, index) = self.find::<FoundMessage>(query, options)?;
        Ok(MessagePage {
            messages: collected.found,
            next,
            unreadable: collected.unreadable,
            index,
        })
    }

    fn find<T: Hit>(
        &self,
        query: &Query,
        options: &SearchOptions,
    ) -> Result<(Collected<T>, Option<Cursor>, IndexStatus)> {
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

    fn run_search<T: Hit>(
        &self,
        query: &Query,
        options: &SearchOptions,
    ) -> Result<(Collected<T>, Option<Cursor>, IndexStatus)> {
        let started = Instant::now();
        let query_hash = blake3::Hasher::new()
            .update(T::TABLE.as_bytes())
            .update(query.to_string().as_bytes())
            .finalize()
            .to_string();
        let order = compile::order(T::TARGET, query.sort.iter().map(|key| key.value));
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
        let mut collected = Collected {
            found: Vec::new(),
            unreadable: Vec::new(),
            next: None,
        };
        // One read transaction, so the index status and the rows belong to the same moment.
        let transaction = self.connection.unchecked_transaction()?;
        let index = index::status(&transaction)?;
        let wanted = options
            .page_size
            .clamp(1, MAX_PAGE)
            .min(position.left.unwrap_or(u32::MAX));
        if wanted == 0 {
            return Ok((collected, None, index));
        }
        let run = Run {
            reader: self,
            evaluator,
            order,
            wanted: usize::try_from(wanted).unwrap_or(usize::MAX),
            options,
            started,
        };
        run.collect(query, position.now, position.values, &mut collected)?;

        let found = u32::try_from(collected.found.len()).unwrap_or(u32::MAX);
        let left = position.left.map(|left| left.saturating_sub(found));
        let next = match collected.next.take() {
            Some(values) if left != Some(0) => Some(Cursor::new(&Position {
                query: position.query,
                now: position.now,
                left,
                values,
            })?),
            _ => None,
        };
        Ok((collected, next, index))
    }
}

impl Run<'_> {
    /// Looks at rows one by one while that is promising, and then asks for the matches only.
    ///
    /// The first way is instant for a query that matches often, where the second one would first
    /// list every match in the project. The second one is made for rare matches. Both use the same
    /// order, so the second goes on exactly where the first stopped.
    fn collect<T: Hit>(
        &self,
        query: &Query,
        now: Timestamp,
        mut after: Vec<Key>,
        collected: &mut Collected<T>,
    ) -> Result<()> {
        let filter = query.filter.as_ref().map(|filter| &filter.value);
        let media = MediaTypes::load(&self.reader.connection)?;
        let compile = |is_narrowing| {
            filter.map(|filter| {
                Compiler {
                    target: T::TARGET,
                    now,
                    is_narrowing,
                    media: &media,
                }
                .filter(filter)
            })
        };
        let matching = compile(true);
        if let Some(index) = compile::index_in_order(T::TARGET, &self.order) {
            let look = matching.as_ref().map(|matching| {
                let first = self.reader.first_look;
                Look {
                    most: if matching.is_narrowed {
                        first.with_index
                    } else {
                        first.without_index
                    },
                    ends_early: matching.is_narrowed,
                }
            });
            let test = compile(false).unwrap_or_else(|| Condition::new("1"));
            let is_exact = test.is_exact;
            let statement = self.look::<T>(index, test, &after, look);
            match self.read(statement, is_exact, look, &mut after, collected)? {
                End::Page => {
                    collected.next = Some(after);
                    return Ok(());
                }
                End::Rows => return Ok(()),
                End::TooRare => {}
            }
        }
        let is_exact = matching.as_ref().is_none_or(|matching| matching.is_exact);
        let statement = self.select::<T>(matching, &after);
        if matches!(
            self.read(statement, is_exact, None, &mut after, collected)?,
            End::Page
        ) {
            collected.next = Some(after);
        }
        Ok(())
    }

    /// Reads rows until the page is full. `after` becomes the place of the last row.
    ///
    /// With `look`, the statement returns that many rows at most, with the result of its test.
    fn read<T: Hit>(
        &self,
        statement: Condition,
        is_exact: bool,
        look: Option<Look>,
        after: &mut Vec<Key>,
        collected: &mut Collected<T>,
    ) -> Result<End> {
        let columns = T::COLUMNS.split(',').count();
        let test = columns.saturating_add(self.order.len());
        let mut prepared = self.reader.connection.prepare_cached(&statement.sql)?;
        let mut rows = prepared.query(params_from_iter(statement.parameters))?;
        let mut looked_at = 0_u32;
        while let Some(row) = rows.next()? {
            if self.options.cancel.is_cancelled() {
                return Err(StoreError::Interrupted);
            }
            looked_at = looked_at.saturating_add(1);
            *after = (columns..test)
                .map(|number| Key::try_from(row.get::<_, Parameter>(number)?))
                .collect::<Result<_>>()?;
            if row.get::<_, Option<bool>>(test)? == Some(true) {
                let (seq, hit) = T::read(row)?;
                let is_match = is_exact || {
                    match hit.is_match(&self.evaluator, self.reader, seq) {
                        Ok(is_match) => is_match,
                        Err(StoreError::BodyMissing(_) | StoreError::BodyCorrupted(_)) => {
                            collected.unreadable.push(hit.name());
                            false
                        }
                        Err(error) => return Err(error),
                    }
                };
                if is_match {
                    collected.found.push(hit);
                }
            }
            let is_late = self
                .options
                .budget
                .is_some_and(|budget| self.started.elapsed() >= budget);
            if collected.found.len() >= self.wanted || is_late {
                return Ok(End::Page);
            }
            if let Some(look) = look
                && (looked_at == look.most
                    || (look.ends_early
                        && looked_at >= 100
                        && looked_at.is_power_of_two()
                        && self.is_too_rare(collected.found.len(), looked_at, look.most)))
            {
                return Ok(End::TooRare);
            }
        }
        Ok(End::Rows)
    }

    /// Whether the page would not be full after `look` rows if matches stay as frequent.
    fn is_too_rare(&self, found: usize, looked_at: u32, look: u32) -> bool {
        let as_size = |number| usize::try_from(number).unwrap_or(usize::MAX);
        found.saturating_mul(as_size(look)) < self.wanted.saturating_mul(as_size(looked_at))
    }

    /// Reads every row in the order of an index and reports whether it passes the test.
    fn look<T: Hit>(
        &self,
        index: &'static str,
        test: Condition,
        after: &[Key],
        look: Option<Look>,
    ) -> Condition {
        let mut statement = self.columns::<T>();
        statement.push(", (");
        statement.append(test);
        statement.push(") FROM ");
        statement.push(T::TABLE);
        statement.push(" INDEXED BY ");
        statement.push(index);
        statement.push(T::JOINED_IN_ORDER);
        statement.push(" WHERE 1");
        self.push_place::<T>(&mut statement, after);
        if let Some(look) = look {
            statement.push(" LIMIT ");
            statement.bind(i64::from(look.most));
        }
        statement
    }

    /// Reads only rows that pass the test.
    fn select<T: Hit>(&self, test: Option<Condition>, after: &[Key]) -> Condition {
        let mut statement = self.columns::<T>();
        statement.push(", 1 FROM ");
        statement.push(T::TABLE);
        statement.push(T::JOINED);
        statement.push(" WHERE 1");
        if let Some(test) = test {
            statement.push(" AND ");
            statement.append(test);
        }
        self.push_place::<T>(&mut statement, after);
        statement
    }

    fn columns<T: Hit>(&self) -> Condition {
        let mut statement = Condition::new("SELECT ");
        statement.push(T::COLUMNS);
        for column in &self.order {
            statement.push(", ");
            statement.push(column.value);
        }
        statement
    }

    fn push_place<T: Hit>(&self, statement: &mut Condition, after: &[Key]) {
        if !after.is_empty() {
            let values: Vec<Parameter> = after.iter().cloned().map(Into::into).collect();
            statement.push(" AND ");
            statement.append(compile::after(T::TARGET, &self.order, &values));
        }
        statement.push(" ORDER BY ");
        for (number, column) in self.order.iter().enumerate() {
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
    }
}
