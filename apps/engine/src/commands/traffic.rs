//! Stored traffic: searching, reading, marking and pinning it.

use std::{
    collections::BTreeSet,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use blake3::Hasher;
use rawbyte_commands::{
    BoxFuture, ObjectId,
    history::{Change, Direction, ItemChange, ReverseError, Reversible, Version},
};
use rawbyte_core::{
    Actor, Timestamp, Untrusted,
    id::{EvidenceId, ExchangeId},
};
use rawbyte_query::{Area, Field, SortKey, parse};
use rawbyte_store::{
    Cancel, Completeness, LabelKind, Message, Project, Reader, SearchOptions, Side, StoreError,
};

use super::{
    prelude::*,
    shapes::{self, Bytes, FoundRow, NOTE, Row, TAG, labels_of},
};
use crate::storage::{Storage, StorageError};

const MAX_ROWS: u32 = 500;
const DEFAULT_ROWS: u32 = 100;
/// A search in bodies returns what it has after this time, with a cursor to go on.
const SEARCH_TIME: Duration = Duration::from_secs(2);
/// A count delays the page it belongs to, so it gives up early.
const COUNT_TIME: Duration = Duration::from_millis(250);

// Searching

/// Input of a search.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SearchInput {
    /// Query text. Everything matches when it is empty.
    query: Option<String>,
    /// Where the last page ended.
    cursor: Option<String>,
    /// Rows to return, at most 500 for a person and 100 for others.
    limit: Option<u32>,
    /// An order that replaces the one in the query. Send it again with every cursor.
    sort: Option<SortInput>,
    /// Matches to pass over after the cursor.
    skip: Option<u64>,
    /// Whether to count every match too.
    #[serde(default)]
    count: bool,
}

/// An order of the rows.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SortInput {
    /// What decides the order.
    field: SortField,
    /// Whether the largest or latest comes first. Rows without a value always come last.
    #[serde(default)]
    descending: bool,
}

/// A column that can be sorted, by its name in the query language.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
pub(crate) enum SortField {
    #[serde(rename = "time")]
    Time,
    #[serde(rename = "method")]
    Method,
    #[serde(rename = "host")]
    Host,
    #[serde(rename = "path")]
    Path,
    #[serde(rename = "status")]
    Status,
    #[serde(rename = "response.type")]
    ResponseType,
    #[serde(rename = "response.size")]
    ResponseSize,
    #[serde(rename = "duration")]
    Duration,
}

impl From<SortInput> for SortKey {
    fn from(sort: SortInput) -> Self {
        Self {
            field: match sort.field {
                SortField::Time => Field::Time,
                SortField::Method => Field::Method,
                SortField::Host => Field::Host,
                SortField::Path => Field::Path,
                SortField::Status => Field::Status,
                SortField::ResponseType => Field::ResponseType,
                SortField::ResponseSize => Field::ResponseSize,
                SortField::Duration => Field::Duration,
            },
            descending: sort.descending,
        }
    }
}

/// How many exchanges match.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub(crate) struct Total {
    /// Matches that were counted.
    count: u64,
    /// Whether that is all of them. Otherwise there are at least that many.
    is_exact: bool,
}

/// One page of rows.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SearchOutput {
    /// Matching exchanges in order.
    rows: Vec<FoundRow>,
    /// Matches in the whole project, when the input asked for it.
    total: Option<Total>,
    /// Whether later exchanges enter at the start of this order.
    newest_first: bool,
    /// Exchanges that could not be checked because a body is damaged. They may match too.
    unreadable: Vec<ExchangeId>,
    /// Whether the search index still catches up. The rows are complete either way.
    indexing: bool,
}

pub(crate) struct Search(pub(crate) Arc<Engine>);

/// Stops a search when the command that waits for it is dropped.
pub(super) struct CancelOnDrop(pub(super) Cancel);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Command for Search {
    type Input = SearchInput;
    type Work = (rawbyte_query::Query, SearchOptions, bool);
    type Output = SearchOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.search",
            "Search stored traffic with the query language.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("traffic_search")
    }

    async fn prepare(
        &self,
        input: &SearchInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let query = parse(input.query.as_deref().unwrap_or_default(), Area::Traffic)?;
        let cursor = input
            .cursor
            .as_deref()
            .map(str::parse)
            .transpose()
            .map_err(|error: StoreError| CommandError::from(&error))?;
        let most = if caller.is_person() {
            MAX_ROWS
        } else {
            DEFAULT_ROWS
        };
        let options = SearchOptions {
            page_size: input.limit.unwrap_or(DEFAULT_ROWS).clamp(1, most),
            cursor,
            sort: input.sort.map(Into::into),
            skip: input.skip.unwrap_or_default(),
            budget: Some(SEARCH_TIME),
            cancel: Cancel::new(),
        };
        let work = (query, options, input.count);
        Ok((reading("Search the stored traffic."), work))
    }

    async fn run(
        &self,
        (query, options, counts): Self::Work,
        context: Context,
    ) -> Result<Outcome<SearchOutput>, CommandError> {
        let project = self.0.project(context.caller())?;
        let _stop = CancelOnDrop(options.cancel.clone());
        let first = options
            .sort
            .or_else(|| query.sort.first().map(|key| key.value));
        let newest_first = first.is_none_or(|key| key.field == Field::Time && key.descending);
        let search = project.storage.read(move |reader| {
            let page = reader.search(&query, &options)?;
            let rows = page
                .exchanges
                .into_iter()
                .map(|exchange| {
                    let labels = reader.labels(exchange.id)?;
                    Ok(FoundRow::new(exchange, &labels))
                })
                .collect::<Result<Vec<_>, StoreError>>()?;
            let total = if counts {
                let count = reader.count(&query, Some(COUNT_TIME), &options.cancel)?;
                Some(Total {
                    count: count.found,
                    is_exact: count.is_exact,
                })
            } else {
                None
            };
            let indexing = !page.index.is_current();
            Ok((rows, total, page.next, page.unreadable, indexing))
        });
        let (rows, total, next, unreadable, indexing) = tokio::select! {
            found = search => {
                found.map_err(|error| self.0.failed("the traffic cannot be searched", &error))?
            }
            () = context.cancelled() => {
                return Err(CommandError::before_send(
                    ErrorCode::Cancelled,
                    "The search was stopped.",
                ));
            }
        };
        let summary = format!("Found {} exchanges on this page.", rows.len());
        let output = SearchOutput {
            rows,
            total,
            newest_first,
            unreadable,
            indexing,
        };
        let outcome = Outcome::new(output, summary);
        Ok(match next {
            Some(cursor) => outcome.next_cursor(cursor.to_string()),
            None => outcome,
        })
    }
}

// Reading

/// Largest piece of a body for a person, and for everyone else.
const MAX_PART: u64 = 256 * 1024;
const MAX_PART_OTHERS: u64 = 32 * 1024;
/// Decoding always starts at the beginning, so a place far inside a large body is refused.
pub(super) const MAX_DECODED: u64 = 16 * 1024 * 1024;

/// One message of an exchange.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SideInput {
    /// The request as its author wrote it.
    Request,
    /// The response as the target sent it.
    Response,
    /// The request as it was sent, when somebody changed it on the way.
    Sent,
    /// The response as the client got it, when somebody changed it on the way.
    Delivered,
}

impl From<SideInput> for Side {
    fn from(side: SideInput) -> Self {
        match side {
            SideInput::Request => Self::Request,
            SideInput::Response => Self::Response,
            SideInput::Sent => Self::Sent,
            SideInput::Delivered => Self::Delivered,
        }
    }
}

/// Names a part of a body.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartInput {
    /// Which message.
    side: SideInput,
    /// First byte.
    #[serde(default)]
    offset: u64,
    /// Number of bytes, at most 262144 for a person and 32768 for others.
    #[serde(default)]
    length: Option<u64>,
    /// Whether to undo compression and transfer coding first.
    #[serde(default)]
    decoded: bool,
}

/// Input of reading one exchange.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GetInput {
    /// The exchange.
    id: ExchangeId,
    /// Part of a body to return with it.
    #[serde(default)]
    body: Option<PartInput>,
}

/// One exchange.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct GetOutput {
    /// The same row as in a search.
    row: Row,
    /// What was sent.
    request: Option<MessageOutput>,
    /// What came back.
    response: Option<MessageOutput>,
    /// The request as it was sent, when that is not `request`.
    sent: Option<MessageOutput>,
    /// The response as the client got it, when that is not `response`.
    delivered: Option<MessageOutput>,
    /// Notes.
    notes: Vec<String>,
    /// Pins.
    evidence: Vec<Pinned>,
    /// The requested part of a body.
    body: Option<Part>,
}

/// One message without its body.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct MessageOutput {
    /// Start line and headers, exactly as captured.
    head: Untrusted<Bytes>,
    /// Stored size of the body.
    body_size: u64,
    /// Size of the whole message as it was seen.
    wire_size: u64,
    /// Whether every byte was stored.
    completeness: Stored,
}

/// Whether every byte of a message was stored.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stored {
    /// Yes.
    Complete,
    /// It was larger than the limit.
    SizeLimit,
    /// The connection ended early.
    Interrupted,
}

/// A pin.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Pinned {
    /// Identifier.
    id: EvidenceId,
    /// When it was pinned.
    created: Timestamp,
    /// Who pinned it.
    actor: shapes::Author,
    /// Why it matters.
    note: String,
}

/// Part of a body.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Part {
    /// First byte.
    offset: u64,
    /// Number of bytes returned.
    length: u64,
    /// Whether the body continues after them.
    more: bool,
    /// Whether decoding failed somewhere, so that the content ends early.
    damaged: bool,
    /// The bytes.
    content: Untrusted<Bytes>,
}

impl From<Completeness> for Stored {
    fn from(completeness: Completeness) -> Self {
        match completeness {
            Completeness::Complete => Self::Complete,
            Completeness::SizeLimit => Self::SizeLimit,
            Completeness::Interrupted => Self::Interrupted,
        }
    }
}

impl From<Message> for MessageOutput {
    fn from(message: Message) -> Self {
        Self {
            head: Untrusted::new(message.head.as_slice().into()),
            body_size: message.body.map_or(0, |body| body.size),
            wire_size: message.wire_size,
            completeness: message.completeness.into(),
        }
    }
}

fn read_part(
    reader: &Reader,
    message: &Message,
    offset: u64,
    length: u64,
    decoded: bool,
) -> Result<Part, StoreError> {
    let size = usize::try_from(length).unwrap_or(usize::MAX);
    let end = offset.saturating_add(length);
    let (bytes, more, damaged) = if decoded {
        // One byte more shows whether the body continues.
        let found = reader.decoded_body(message, end.saturating_add(1))?;
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        let rest = found.bytes.get(start..).unwrap_or_default();
        let more = rest.len() > size;
        let ends_early = !found.is_whole && !more;
        (rest.get(..size).unwrap_or(rest).to_vec(), more, ends_early)
    } else if let Some(body) = message.body.filter(|body| offset < body.size) {
        let bytes = reader.bodies().read_part(body, offset, size)?;
        (bytes, end < body.size, false)
    } else {
        (Vec::new(), false, false)
    };
    Ok(Part {
        offset,
        length: count(bytes.len()),
        more,
        damaged,
        content: Untrusted::new(bytes.as_slice().into()),
    })
}

fn read_exchange(
    reader: &Reader,
    id: ExchangeId,
    part: Option<(PartInput, u64)>,
) -> Result<GetOutput, StoreError> {
    let exchange = reader.exchange(id)?;
    let labels = reader.labels(id)?;
    let request = reader.message(id, Side::Request)?;
    let response = reader.message(id, Side::Response)?;
    let sent = reader.message(id, Side::Sent)?;
    let delivered = reader.message(id, Side::Delivered)?;
    let body = match part {
        None => None,
        Some((part, length)) => match part.side {
            SideInput::Request => request.as_ref(),
            SideInput::Response => response.as_ref(),
            SideInput::Sent => sent.as_ref(),
            SideInput::Delivered => delivered.as_ref(),
        }
        .map(|message| read_part(reader, message, part.offset, length, part.decoded))
        .transpose()?,
    };
    Ok(GetOutput {
        notes: labels_of(&labels, NOTE),
        evidence: reader
            .evidence(id)?
            .into_iter()
            .map(|evidence| Pinned {
                id: evidence.id,
                created: evidence.created,
                actor: evidence.actor.into(),
                note: evidence.note,
            })
            .collect(),
        row: Row::new(exchange, &labels),
        request: request.map(Into::into),
        response: response.map(Into::into),
        sent: sent.map(Into::into),
        delivered: delivered.map(Into::into),
        body,
    })
}

pub(crate) struct Get(pub(crate) Arc<Engine>);

impl Command for Get {
    type Input = GetInput;
    type Work = (ExchangeId, Option<(PartInput, u64)>);
    type Output = GetOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.get",
            "Read one exchange and part of a body.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("traffic_get")
    }

    async fn prepare(
        &self,
        input: &GetInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let most = if caller.is_person() {
            MAX_PART
        } else {
            MAX_PART_OTHERS
        };
        let part = input
            .body
            .map(|part| (part, part.length.unwrap_or(MAX_PART_OTHERS).min(most)));
        if let Some((part, length)) = part
            && part.decoded
            && part.offset.saturating_add(length) > MAX_DECODED
        {
            return Err(CommandError::before_send(
                ErrorCode::TooLarge,
                "Only the first 16 MiB of a decoded body can be read in parts.",
            )
            .with_next("Read the body without decoding it."));
        }
        let action = reading("Read one exchange.").body(input.id.to_string());
        Ok((action, (input.id, part)))
    }

    async fn run(
        &self,
        (id, part): Self::Work,
        context: Context,
    ) -> Result<Outcome<GetOutput>, CommandError> {
        let project = self.0.project(context.caller())?;
        let output = project
            .storage
            .read(move |reader| read_exchange(reader, id, part))
            .await
            .map_err(|error| self.0.failed("the exchange cannot be read", &error))?;
        Ok(Outcome::new(output, "Read the exchange.").object(id))
    }
}

// Marking

const MAX_MARKED: usize = 500;
const MAX_LABELS: usize = 50;

/// Color mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Color {
    /// Removes the color.
    None,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Gray,
}

impl Color {
    pub(super) const fn stored(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Red => Some("red"),
            Self::Orange => Some("orange"),
            Self::Yellow => Some("yellow"),
            Self::Green => Some("green"),
            Self::Blue => Some("blue"),
            Self::Purple => Some("purple"),
            Self::Gray => Some("gray"),
        }
    }
}

/// Input of a change to marks.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnnotateInput {
    /// The exchanges to change, at most 500.
    exchanges: Vec<ExchangeId>,
    /// Tags to add.
    #[serde(default)]
    add_tags: Vec<String>,
    /// Tags to remove.
    #[serde(default)]
    remove_tags: Vec<String>,
    /// Notes to add.
    #[serde(default)]
    add_notes: Vec<String>,
    /// Notes to remove, by their exact text.
    #[serde(default)]
    remove_notes: Vec<String>,
    /// New color. It stays when left out.
    #[serde(default)]
    color: Option<Color>,
}

/// Result of a change to marks.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct AnnotateOutput {
    /// Exchanges that are different now.
    changed: Vec<ExchangeId>,
}

/// Everything about an exchange that a person or tool can mark.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Marks {
    tags: BTreeSet<String>,
    notes: BTreeSet<String>,
    color: Option<String>,
}

impl Marks {
    fn read(reader: &Reader, id: ExchangeId) -> Result<Self, StoreError> {
        let labels = reader.labels(id)?;
        Ok(Self {
            tags: labels_of(&labels, TAG).into_iter().collect(),
            notes: labels_of(&labels, NOTE).into_iter().collect(),
            color: reader.exchange(id)?.color,
        })
    }

    fn version(&self) -> Version {
        let mut hasher = Hasher::new();
        let mut add = |text: &str| {
            hasher.update(&count(text.len()).to_le_bytes());
            hasher.update(text.as_bytes());
        };
        for set in [&self.tags, &self.notes] {
            add(&set.len().to_string());
            for text in set {
                add(text);
            }
        }
        add(self.color.as_deref().unwrap_or_default());
        Version::new(hasher.finalize().to_hex().as_str())
    }

    fn edited(&self, input: &AnnotateInput) -> Self {
        let mut new = self.clone();
        for (set, add, remove) in [
            (&mut new.tags, &input.add_tags, &input.remove_tags),
            (&mut new.notes, &input.add_notes, &input.remove_notes),
        ] {
            set.retain(|text| !remove.contains(text));
            set.extend(add.iter().cloned());
        }
        if let Some(color) = input.color {
            new.color = color.stored().map(str::to_owned);
        }
        new
    }

    /// Changes only what differs.
    fn write(
        &self,
        old: &Self,
        project: &mut Project,
        id: ExchangeId,
        actor: &Actor,
    ) -> Result<(), StoreError> {
        for (kind, old, new) in [
            (LabelKind::Tag, &old.tags, &self.tags),
            (LabelKind::Comment, &old.notes, &self.notes),
        ] {
            for text in old.difference(new) {
                project.remove_label(id, kind, text, actor)?;
            }
            for text in new.difference(old) {
                project.add_label(id, kind, text, actor)?;
            }
        }
        if old.color != self.color {
            project.set_color(id, self.color.as_deref(), actor)?;
        }
        Ok(())
    }
}

struct MarkChange {
    id: ExchangeId,
    before: Marks,
    after: Marks,
}

/// Applies every change or none. The store has one transaction per label, so after a failure the
/// changes that were already made are taken back one by one.
fn write_marks<'a>(
    project: &mut Project,
    reader: &Reader,
    changes: impl IntoIterator<Item = (ExchangeId, &'a Marks)>,
    actor: &Actor,
) -> Result<(), StoreError> {
    let mut done: Vec<(ExchangeId, Marks)> = Vec::new();
    for (id, new) in changes {
        let old = Marks::read(reader, id)?;
        done.push((id, old.clone()));
        if let Err(error) = new.write(&old, project, id, actor) {
            for (id, old) in done.into_iter().rev() {
                let now = Marks::read(reader, id)?;
                old.write(&now, project, id, actor)?;
            }
            return Err(error);
        }
    }
    Ok(())
}

struct ReverseMarks {
    project: Arc<crate::record::OpenProject>,
    changes: Arc<Vec<MarkChange>>,
    actor: Actor,
}

impl Reversible for ReverseMarks {
    fn apply<'a>(
        &'a self,
        direction: Direction,
        expected: &'a [Version],
    ) -> BoxFuture<'a, Result<Vec<Version>, ReverseError>> {
        Box::pin(async move {
            let (changes, actor) = (Arc::clone(&self.changes), self.actor.clone());
            let expected = expected.to_vec();
            self.project
                .storage
                .write(move |project, reader| {
                    for (change, expected) in changes.iter().zip(&expected) {
                        if Marks::read(reader, change.id)?.version() != *expected {
                            return Ok(Err(change.id));
                        }
                    }
                    let target = |change: &'_ MarkChange| match direction {
                        Direction::Undo => change.before.clone(),
                        Direction::Redo => change.after.clone(),
                    };
                    let new: Vec<_> = changes
                        .iter()
                        .map(|change| (change.id, target(change)))
                        .collect();
                    write_marks(
                        project,
                        reader,
                        new.iter().map(|(id, marks)| (*id, marks)),
                        &actor,
                    )?;
                    Ok(Ok(new.iter().map(|(_, marks)| marks.version()).collect()))
                })
                .await
                .map_err(|_| ReverseError::Failed)?
                .map_err(|id| ReverseError::Conflict {
                    item: ObjectId::from(id),
                    by: None,
                })
        })
    }
}

pub(crate) struct Annotate(pub(crate) Arc<Engine>);

impl Command for Annotate {
    type Input = AnnotateInput;
    type Work = AnnotateInput;
    type Output = AnnotateOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.annotate",
            "Change tags, notes and the color of exchanges.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .tool("traffic_annotate")
    }

    async fn prepare(
        &self,
        input: &AnnotateInput,
        _: &Caller,
    ) -> Result<(Action, AnnotateInput), CommandError> {
        let labels = [
            &input.add_tags,
            &input.remove_tags,
            &input.add_notes,
            &input.remove_notes,
        ];
        if input.exchanges.is_empty() || input.exchanges.len() > MAX_MARKED {
            return Err(invalid(format!("Name 1 to {MAX_MARKED} exchanges.")));
        }
        if labels.iter().any(|list| list.len() > MAX_LABELS) {
            return Err(invalid(format!(
                "Use at most {MAX_LABELS} tags or notes at once."
            )));
        }
        if labels.iter().any(|list| list.iter().any(String::is_empty)) {
            return Err(invalid("A tag or note cannot be empty."));
        }
        if labels.iter().all(|list| list.is_empty()) && input.color.is_none() {
            return Err(invalid("Name at least one change."));
        }
        let sentence = format!("Change the marks of {} exchanges.", input.exchanges.len());
        let mut preview = Preview::new(sentence);
        for (label, list) in ["Add tags", "Remove tags", "Add notes", "Remove notes"]
            .into_iter()
            .zip(labels)
        {
            if !list.is_empty() {
                preview = preview.detail(label, list.join("\n"));
            }
        }
        Ok((Action::new(Effect::ChangeLocal, preview), input.clone()))
    }

    async fn run(
        &self,
        input: AnnotateInput,
        context: Context,
    ) -> Result<Outcome<AnnotateOutput>, CommandError> {
        let project = self.0.project(context.caller())?;
        let actor = context.caller().actor().clone();
        let author = actor.clone();
        let changes = project
            .storage
            .write(move |project, reader| {
                let ids: BTreeSet<_> = input.exchanges.iter().copied().collect();
                let mut changes = Vec::new();
                for id in ids {
                    let before = Marks::read(reader, id)?;
                    let after = before.edited(&input);
                    if before != after {
                        changes.push(MarkChange { id, before, after });
                    }
                }
                write_marks(
                    project,
                    reader,
                    changes.iter().map(|change| (change.id, &change.after)),
                    &author,
                )?;
                Ok(changes)
            })
            .await
            .map_err(|error| self.0.failed("the marks cannot be changed", &error))?;
        let output = AnnotateOutput {
            changed: changes.iter().map(|change| change.id).collect(),
        };
        let summary = format!("Changed {} exchanges.", changes.len());
        let items = changes
            .iter()
            .map(|change| ItemChange {
                item: ObjectId::from(change.id),
                before: change.before.version(),
                after: change.after.version(),
            })
            .collect();
        let steps = ReverseMarks {
            project,
            changes: Arc::new(changes),
            actor,
        };
        let mut outcome = Outcome::new(output, summary).change(Change::new(items, steps));
        for id in outcome.output.changed.clone() {
            outcome = outcome.object(id);
        }
        Ok(outcome)
    }
}

// Pinning

/// Input of pinning.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PinInput {
    /// The exchange.
    exchange: ExchangeId,
    /// Why it matters.
    #[serde(default)]
    note: String,
}

/// Result of pinning.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct PinOutput {
    /// Identifier of the evidence.
    evidence: EvidenceId,
}

fn pins(reader: &Reader, id: ExchangeId) -> Result<Version, StoreError> {
    let pins = reader.evidence(id)?;
    let ids: Vec<_> = pins.iter().map(|pin| pin.id.to_string()).collect();
    Ok(Version::new(ids.join(" ")))
}

struct ReversePin {
    storage: Arc<crate::record::OpenProject>,
    input: PinInput,
    actor: Actor,
    current: Arc<Mutex<EvidenceId>>,
}

impl Reversible for ReversePin {
    fn apply<'a>(
        &'a self,
        direction: Direction,
        expected: &'a [Version],
    ) -> BoxFuture<'a, Result<Vec<Version>, ReverseError>> {
        Box::pin(async move {
            let (input, actor) = (self.input.clone(), self.actor.clone());
            let current = Arc::clone(&self.current);
            let expected = expected.first().cloned().ok_or(ReverseError::Failed)?;
            let id = input.exchange;
            let storage: &Storage = &self.storage.storage;
            storage
                .write(move |project, reader| {
                    if pins(reader, id)? != expected {
                        return Ok(None);
                    }
                    let mut current = current.lock().unwrap_or_else(PoisonError::into_inner);
                    match direction {
                        Direction::Undo => project.unpin_evidence(*current)?,
                        Direction::Redo => {
                            *current = project.pin_evidence(id, &input.note, &actor)?;
                        }
                    }
                    Ok(Some(vec![pins(reader, id)?]))
                })
                .await
                .map_err(|_| ReverseError::Failed)?
                .ok_or_else(|| ReverseError::Conflict {
                    item: ObjectId::from(id),
                    by: None,
                })
        })
    }
}

pub(crate) struct Pin(pub(crate) Arc<Engine>);

impl Command for Pin {
    type Input = PinInput;
    type Work = PinInput;
    type Output = PinOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "evidence.pin",
            "Keep an exchange as evidence.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .tool("evidence_pin")
    }

    async fn prepare(
        &self,
        input: &PinInput,
        _: &Caller,
    ) -> Result<(Action, PinInput), CommandError> {
        let preview = Preview::new("Keep an exchange as evidence. No cleanup removes it.")
            .detail("Exchange", input.exchange.to_string())
            .detail("Note", &input.note);
        Ok((Action::new(Effect::ChangeLocal, preview), input.clone()))
    }

    async fn run(
        &self,
        input: PinInput,
        context: Context,
    ) -> Result<Outcome<PinOutput>, CommandError> {
        let open = self.0.project(context.caller())?;
        let actor = context.caller().actor().clone();
        let (pin, author) = (input.clone(), actor.clone());
        let (evidence, before, after) = open
            .storage
            .write(move |project, reader| {
                let before = pins(reader, pin.exchange)?;
                let evidence = project.pin_evidence(pin.exchange, &pin.note, &author)?;
                Ok((evidence, before, pins(reader, pin.exchange)?))
            })
            .await
            .map_err(|error| self.0.failed("the exchange cannot be pinned", &error))?;
        let item = ItemChange {
            item: ObjectId::from(input.exchange),
            before,
            after,
        };
        let steps = ReversePin {
            storage: open,
            input,
            actor,
            current: Arc::new(Mutex::new(evidence)),
        };
        Ok(
            Outcome::new(PinOutput { evidence }, "Pinned the exchange as evidence.")
                .object(evidence)
                .change(Change::new(vec![item], steps)),
        )
    }
}

/// Input of unpinning.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UnpinInput {
    /// Identifier of the evidence.
    evidence: EvidenceId,
}

pub(crate) struct Unpin(pub(crate) Arc<Engine>);

impl Command for Unpin {
    type Input = UnpinInput;
    type Work = EvidenceId;
    type Output = PinOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "evidence.unpin",
            "Stop keeping an exchange as evidence.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo("Pinning the exchange again creates new evidence.")
    }

    async fn prepare(
        &self,
        input: &UnpinInput,
        _: &Caller,
    ) -> Result<(Action, EvidenceId), CommandError> {
        let preview = Preview::new("Stop keeping an exchange as evidence. The exchange stays.")
            .detail("Evidence", input.evidence.to_string());
        Ok((Action::new(Effect::ChangeLocal, preview), input.evidence))
    }

    async fn run(
        &self,
        evidence: EvidenceId,
        context: Context,
    ) -> Result<Outcome<PinOutput>, CommandError> {
        self.0
            .project(context.caller())?
            .storage
            .write(move |project, _| project.unpin_evidence(evidence))
            .await
            .map_err(|error: StorageError| self.0.failed("the pin cannot be removed", &error))?;
        Ok(Outcome::new(PinOutput { evidence }, "Removed the pin.").object(evidence))
    }
}
