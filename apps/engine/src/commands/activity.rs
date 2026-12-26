//! Reading the activity record.

use rawbyte_core::{
    Timestamp,
    id::{ActionId, ProjectId},
};
use rawbyte_store::{ActivityEntry, Reader, StoreError};
use serde_json::Value;

use super::{prelude::*, shapes::Author};

const MAX_ROWS: usize = 200;
const DEFAULT_ROWS: u64 = 100;
const PAGE: u64 = 500;
/// Entries examined by one call. A rare match further back needs another call.
const MAX_EXAMINED: u64 = 20_000;

/// How an action ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Ended {
    Ok,
    Error,
    Refused,
}

/// What came out of a question to the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answered {
    /// Allowed one time.
    AllowedOnce,
    /// Allowed together with all further actions of this kind.
    AllowedKind,
    /// The person said no, or closed the question.
    Declined,
    /// Nobody answered in time, or the action changed or was withdrawn in between.
    Expired,
}

impl Answered {
    fn from_record(get: impl Fn(&'static str) -> Option<String>) -> Option<Self> {
        let is = |pointer, value| get(pointer).as_deref() == Some(value);
        if is("/decision", "approved_once") {
            Some(Self::AllowedOnce)
        } else if is("/decision", "approved_kind") {
            Some(Self::AllowedKind)
        } else if is("/phase", "refused") && is("/result/code", "approval_invalid") {
            let is_person = get("/result/reason")
                .is_some_and(|reason| reason.starts_with("A person did not allow"));
            Some(if is_person {
                Self::Declined
            } else {
                Self::Expired
            })
        } else {
            None
        }
    }
}

/// Input of an activity search. Every given condition must match.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SearchInput {
    /// Text in the command, description, target or result, in any letter case.
    text: Option<String>,
    /// Command name, or an area such as `scope`.
    command: Option<String>,
    /// Kind of actor, such as `user` or `agent`.
    actor: Option<String>,
    /// How it ended.
    ended: Option<Ended>,
    /// Only actions that a person was asked about, each of them once.
    #[serde(default)]
    asked: bool,
    /// Only entries before this number, which is how the next page is read.
    before: Option<u64>,
    /// Entries to return, at most 200.
    limit: Option<u64>,
}

/// One page of the record.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SearchOutput {
    /// Entries, newest first.
    entries: Vec<EntryOutput>,
    /// Pass this as `before` to go on. Missing at the start of the record.
    before: Option<u64>,
}

/// One entry.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct EntryOutput {
    /// Place in the record.
    sequence: u64,
    /// Action. The start and the end of one action share it.
    action: ActionId,
    /// When it happened.
    time: Timestamp,
    /// Command name.
    command: String,
    /// `started`, `finished`, `completed` or `refused`.
    phase: String,
    /// Who acted.
    actor: Author,
    /// Permission class.
    class: String,
    /// The command's own description.
    summary: String,
    /// First targets.
    targets: Vec<String>,
    /// What allowed or refused it.
    decision: String,
    /// What the person answered, when they were asked about it.
    answered: Option<Answered>,
    /// `ok` or `error`, when it has ended.
    status: Option<String>,
    /// Result in plain words.
    result: Option<String>,
}

fn text(value: &Value, pointer: &str) -> Option<String> {
    Some(value.pointer(pointer)?.as_str()?.to_owned())
}

impl From<ActivityEntry> for EntryOutput {
    /// Reads the parts that are shown. The record itself is checked elsewhere, so a part that is
    /// missing here is left empty.
    fn from(entry: ActivityEntry) -> Self {
        let body: Value = serde_json::from_str(&entry.body).unwrap_or_default();
        let get = |pointer| text(&body, pointer);
        Self {
            sequence: entry.sequence,
            action: entry.action,
            time: entry.time,
            command: entry.command,
            phase: get("/phase").unwrap_or_default(),
            actor: Author {
                kind: get("/actor/kind").unwrap_or_default(),
                name: ["/actor/name", "/actor/run", "/actor/client"]
                    .into_iter()
                    .find_map(get),
            },
            class: get("/class").unwrap_or_default(),
            summary: get("/summary").unwrap_or_default(),
            targets: body
                .pointer("/targets")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|target| Some(target.as_str()?.to_owned()))
                .collect(),
            decision: get("/decision").unwrap_or_default(),
            answered: Answered::from_record(get),
            status: get("/result/status"),
            result: get("/result/summary").or_else(|| get("/result/reason")),
        }
    }
}

impl SearchInput {
    fn matches(&self, entry: &EntryOutput) -> bool {
        let named = self.command.as_deref().is_none_or(|name| {
            entry.command == name
                || entry
                    .command
                    .split_once('.')
                    .is_some_and(|(area, _)| area == name)
        });
        let ended = self.ended.is_none_or(|ended| match ended {
            Ended::Ok => entry.status.as_deref() == Some("ok"),
            Ended::Error => entry.status.as_deref() == Some("error") && entry.phase != "refused",
            Ended::Refused => entry.phase == "refused",
        });
        let asked = !self.asked || (entry.answered.is_some() && entry.phase != "finished");
        named
            && ended
            && asked
            && self
                .actor
                .as_deref()
                .is_none_or(|kind| entry.actor.kind == kind)
            && self.text.as_deref().is_none_or(|text| {
                let text = text.to_lowercase();
                [&entry.command, &entry.summary]
                    .into_iter()
                    .chain(&entry.targets)
                    .chain(&entry.result)
                    .any(|part| part.to_lowercase().contains(&text))
            })
    }

    /// Goes back from the newest entry, page by page.
    fn find(&self, reader: &Reader, project: ProjectId) -> Result<SearchOutput, StoreError> {
        let last = reader
            .activity_head(project)?
            .map_or(0, |(sequence, _)| sequence);
        let mut end = self.before.unwrap_or(u64::MAX).min(last.saturating_add(1));
        let stop = end.saturating_sub(MAX_EXAMINED);
        let wanted = usize::try_from(self.limit.unwrap_or(DEFAULT_ROWS))
            .unwrap_or(MAX_ROWS)
            .clamp(1, MAX_ROWS);
        let mut entries = Vec::new();
        while end > 1 && end > stop {
            let after = end.saturating_sub(1).saturating_sub(PAGE);
            let size = end.saturating_sub(1).saturating_sub(after);
            let page = reader.activity(project, after, u32::try_from(size).unwrap_or(u32::MAX))?;
            for entry in page.into_iter().rev() {
                let entry = EntryOutput::from(entry);
                if self.matches(&entry) {
                    let sequence = entry.sequence;
                    entries.push(entry);
                    if entries.len() >= wanted {
                        return Ok(SearchOutput {
                            entries,
                            before: (sequence > 1).then_some(sequence),
                        });
                    }
                }
            }
            end = after.saturating_add(1);
        }
        Ok(SearchOutput {
            entries,
            before: (end > 1).then_some(end),
        })
    }
}

pub(crate) struct Search(pub(crate) Arc<Engine>);

impl Command for Search {
    type Input = SearchInput;
    type Work = SearchInput;
    type Output = SearchOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "activity.search",
            "Search the record of actions.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("activity_search")
    }

    async fn prepare(
        &self,
        input: &SearchInput,
        _: &Caller,
    ) -> Result<(Action, SearchInput), CommandError> {
        Ok((reading("Search the activity record."), input.clone()))
    }

    async fn run(
        &self,
        input: SearchInput,
        context: Context,
    ) -> Result<Outcome<SearchOutput>, CommandError> {
        let record = self.0.record(context.caller())?;
        let id = record.id();
        let output = record
            .storage
            .read(move |reader| input.find(reader, id))
            .await
            .map_err(|error| self.0.failed("the activity cannot be read", &error))?;
        let summary = format!("Found {} entries on this page.", output.entries.len());
        Ok(Outcome::new(output, summary))
    }
}
