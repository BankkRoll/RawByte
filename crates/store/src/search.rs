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
use rawbyte_query::{Evaluator, Query, SortKey};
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

/// What ends the statement that is running now.
#[derive(Clone, Debug)]
struct Limits {
    cancel: Cancel,
    deadline: Option<Instant>,
}

/// Lets the database ask whether the current search has to stop.
#[derive(Clone, Debug, Default)]
pub(crate) struct Current(Arc<Mutex<Option<Limits>>>);

impl Current {
    fn set(&self, limits: Option<Limits>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = limits;
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|limits| {
                limits.cancel.is_cancelled()
                    || limits.deadline.is_some_and(|end| Instant::now() >= end)
            })
    }
}

/// How to run a search.
#[derive(Clone, Debug)]
pub struct SearchOptions {
    /// Most exchanges to return, up to [`MAX_PAGE`].
    pub page_size: u32,
    /// Where the last page ended. Start with `None`.
    pub cursor: Option<Cursor>,
    /// An order that replaces the one in the query. A cursor belongs to the order it came from.
    pub sort: Option<SortKey>,
    /// Matches to pass over after `cursor`. When the budget ends first, the page is empty and its
    /// cursor remembers how many are left.
    pub skip: u64,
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
            sort: None,
            skip: 0,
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

/// How many exchanges a query finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    /// Matches that were counted.
    pub found: u64,
    /// Whether that is all of them. Otherwise there are at least `found`, because the time was
    /// over or a body could not be read.
    pub is_exact: bool,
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
    /// Matches that still have to be passed over.
    skip: u64,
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
    /// Matches that still have to be passed over before the first is kept.
    skip: u64,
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

/// Whether a row matches, or `None` when its content is missing or damaged.
fn is_readable_match<T: Hit>(
    hit: &T,
    evaluator: &Evaluator,
    reader: &Reader,
    seq: i64,
) -> Result<Option<bool>> {
    match hit.is_match(evaluator, reader, seq) {
        Ok(is_match) => Ok(Some(is_match)),
        Err(StoreError::BodyMissing(_) | StoreError::BodyCorrupted(_)) => Ok(None),
        Err(error) => Err(error),
    }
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
        let limits = Limits {
            cancel: options.cancel.clone(),
            deadline: None,
        };
        self.within(limits, || self.run_search(query, options))
    }

    /// Runs statements that end with [`StoreError::Interrupted`] at a limit.
    fn within<T>(&self, limits: Limits, run: impl FnOnce() -> Result<T>) -> Result<T> {
        self.current.set(Some(limits));
        let result = run();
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

    /// Counts the exchanges that [`Reader::search`] finds, including the query's own limit.
    ///
    /// After about `budget` it stops, and the result is a lower bound.
    ///
    /// # Errors
    ///
    /// [`StoreError::Interrupted`] when `cancel` was used, and the errors of a search.
    pub fn count(&self, query: &Query, budget: Option<Duration>, cancel: &Cancel) -> Result<Count> {
        let deadline = budget.and_then(|budget| Instant::now().checked_add(budget));
        let limits = Limits {
            cancel: cancel.clone(),
            deadline,
        };
        let mut count = Count {
            found: 0,
            is_exact: true,
        };
        match self.within(limits, || self.run_count(query, &mut count)) {
            Err(StoreError::Interrupted) if !cancel.is_cancelled() => {
                count.is_exact = false;
                Ok(count)
            }
            Err(error) => Err(error),
            Ok(()) => Ok(count),
        }
    }

    fn run_count(&self, query: &Query, count: &mut Count) -> Result<()> {
        let most = query
            .limit
            .as_ref()
            .map_or(u64::MAX, |limit| u64::from(limit.value));
        let Some(filter) = query.filter.as_ref().map(|filter| &filter.value) else {
            let all: i64 =
                self.connection
                    .query_row("SELECT count(*) FROM exchanges", [], |row| row.get(0))?;
            count.found = most.min(all.unsigned_abs());
            return Ok(());
        };
        let now = Timestamp::now();
        let evaluator = Evaluator::new(query, now)
            .map_err(|error| StoreError::UnsupportedQuery(error.message))?;
        // One read transaction, so the content types and the rows belong to the same moment.
        let transaction = self.connection.unchecked_transaction()?;
        let media = MediaTypes::load(&transaction)?;
        let matching = Compiler {
            target: Target::Exchange,
            now,
            is_narrowing: true,
            media: &media,
        }
        .filter(filter);
        let is_decided = matching.is_exact;
        let mut statement = Condition::new("SELECT ");
        statement.push(if is_decided { "1" } else { COLUMNS });
        statement.push(" FROM exchanges e WHERE ");
        statement.append(matching);
        let mut prepared = transaction.prepare_cached(&statement.sql)?;
        let mut rows = prepared.query(params_from_iter(statement.parameters))?;
        while count.found < most
            && let Some(row) = rows.next()?
        {
            // The database only asks after many steps, and a check can take long by itself.
            if self.current.is_cancelled() {
                return Err(StoreError::Interrupted);
            }
            let is_match = is_decided || {
                let (seq, exchange) = from_row(row)?;
                let checked = is_readable_match(&exchange, &evaluator, self, seq)?;
                count.is_exact &= checked.is_some();
                checked == Some(true)
            };
            count.found = count.found.saturating_add(u64::from(is_match));
        }
        if count.found >= most {
            count.is_exact = true;
        }
        Ok(())
    }

    fn run_search<T: Hit>(
        &self,
        query: &Query,
        options: &SearchOptions,
    ) -> Result<(Collected<T>, Option<Cursor>, IndexStatus)> {
        let started = Instant::now();
        let sort: Vec<SortKey> = match options.sort {
            Some(key) => vec![key],
            None => query.sort.iter().map(|key| key.value).collect(),
        };
        let mut query_hash = blake3::Hasher::new();
        query_hash
            .update(T::TABLE.as_bytes())
            .update(query.to_string().as_bytes());
        if let Some(key) = options.sort {
            query_hash
                .update(&[0, u8::from(key.descending)])
                .update(key.field.name().as_bytes());
        }
        let query_hash = query_hash.finalize().to_string();
        let order = compile::order(T::TARGET, sort);
        let mut position = match &options.cursor {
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
                skip: 0,
                values: Vec::new(),
            },
        };
        let evaluator = Evaluator::new(query, position.now)
            .map_err(|error| StoreError::UnsupportedQuery(error.message))?;
        // The query's own limit also covers what is passed over. The cursor holds what is left
        // after that, so only a new skip counts.
        position.left = position
            .left
            .map(|left| left.saturating_sub(u32::try_from(options.skip).unwrap_or(u32::MAX)));
        let mut collected = Collected {
            found: Vec::new(),
            unreadable: Vec::new(),
            skip: position.skip.saturating_add(options.skip),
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
                skip: collected.skip,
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
        let is_decided = matching.as_ref().is_none_or(|matching| matching.is_exact);
        if collected.skip > 0 && is_decided {
            let statement = self.places::<T>(compile(true), &after);
            match self.pass_over(statement, &mut collected.skip)? {
                Some(place) => after = place,
                None => return Ok(()),
            }
            if collected.skip > 0 {
                collected.next = Some(after);
                return Ok(());
            }
        }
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
        let statement = self.select::<T>(matching, &after);
        if matches!(
            self.read(statement, is_decided, None, &mut after, collected)?,
            End::Page
        ) {
            collected.next = Some(after);
        }
        Ok(())
    }

    /// Passes over rows that match, until none are left to skip or the time is over.
    ///
    /// Returns the place of the last one, or `None` when there were no more rows.
    fn pass_over(&self, statement: Condition, skip: &mut u64) -> Result<Option<Vec<Key>>> {
        let mut prepared = self.reader.connection.prepare_cached(&statement.sql)?;
        let mut rows = prepared.query(params_from_iter(statement.parameters))?;
        while let Some(row) = rows.next()? {
            if self.options.cancel.is_cancelled() {
                return Err(StoreError::Interrupted);
            }
            *skip = skip.saturating_sub(1);
            if *skip == 0 || self.is_late() {
                return self.place(row, 0).map(Some);
            }
        }
        Ok(None)
    }

    fn is_late(&self) -> bool {
        self.options
            .budget
            .is_some_and(|budget| self.started.elapsed() >= budget)
    }

    /// The sort values of a row, which start at column `first`.
    fn place(&self, row: &Row<'_>, first: usize) -> Result<Vec<Key>> {
        (first..first.saturating_add(self.order.len()))
            .map(|number| Key::try_from(row.get::<_, Parameter>(number)?))
            .collect()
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
        let mut skipped = 0_usize;
        while let Some(row) = rows.next()? {
            if self.options.cancel.is_cancelled() {
                return Err(StoreError::Interrupted);
            }
            looked_at = looked_at.saturating_add(1);
            *after = self.place(row, columns)?;
            if row.get::<_, Option<bool>>(test)? == Some(true) {
                let (seq, hit) = T::read(row)?;
                let is_match = is_exact || {
                    let checked = is_readable_match(&hit, &self.evaluator, self.reader, seq)?;
                    if checked.is_none() {
                        collected.unreadable.push(hit.name());
                    }
                    checked == Some(true)
                };
                if is_match && collected.skip > 0 {
                    collected.skip = collected.skip.saturating_sub(1);
                    skipped = skipped.saturating_add(1);
                } else if is_match {
                    collected.found.push(hit);
                }
            }
            if collected.found.len() >= self.wanted || self.is_late() {
                return Ok(End::Page);
            }
            if let Some(look) = look
                && (looked_at == look.most
                    || (look.ends_early
                        && looked_at >= 100
                        && looked_at.is_power_of_two()
                        && self.is_too_rare(
                            collected.found.len().saturating_add(skipped),
                            looked_at,
                            look.most,
                        )))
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
        statement.push(", 1");
        self.push_matching::<T>(&mut statement, test, after);
        statement
    }

    fn push_matching<T: Hit>(
        &self,
        statement: &mut Condition,
        test: Option<Condition>,
        after: &[Key],
    ) {
        statement.push(" FROM ");
        statement.push(T::TABLE);
        statement.push(T::JOINED);
        statement.push(" WHERE 1");
        if let Some(test) = test {
            statement.push(" AND ");
            statement.append(test);
        }
        self.push_place::<T>(statement, after);
    }

    /// Reads only the places of rows that pass the test.
    fn places<T: Hit>(&self, test: Option<Condition>, after: &[Key]) -> Condition {
        let mut statement = Condition::new("SELECT ");
        for (number, column) in self.order.iter().enumerate() {
            if number > 0 {
                statement.push(", ");
            }
            statement.push(column.value);
        }
        self.push_matching::<T>(&mut statement, test, after);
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
