//! Adds the messages of another tool's file to the open project.
//!
//! SECURITY: the file may come from anyone.
//! - The engine never parses it. `rawbyte-import-worker` does, in the sandbox and without a way
//!   out, and what that program answers is checked here as if an attacker had written it.
//! - The interface sends the content. No caller can name a path, so this reads no other file.
//! - Text of the file that is not part of a message is stored as `imported` and never as a note,
//!   because an agent takes notes for the words of a person.

use std::{sync::PoisonError, time::Duration};

use data_encoding::BASE64;
use rawbyte_core::{Timestamp, Untrusted, id::ProjectId};
use rawbyte_import::{End, Entry, Format, Line, MAX_FILE, MAX_LINE, MAX_NOTE, MAX_NOTES};
use rawbyte_sandbox::{Limits, Outcome as Ending, Task};
use rawbyte_store::{
    Context as Origin, LabelKind, MAX_TEXT_BYTES, NewExchange, Project, StoreError, StoredMessage,
};

use super::prelude::*;
use crate::{
    controls::Controls,
    engine::{blocking, conflict},
    isolated::{IMPORT_WORKER, Reader},
    record::OpenProject,
};

/// Bytes of one piece. As Base64 it fits into a message to the engine.
const MAX_PIECE: usize = 2 * 1024 * 1024;
/// Messages in one step of the store, and the bytes after which a step is full.
const STEP: usize = 200;
const STEP_BYTES: usize = 8 * 1024 * 1024;
/// More requests than this end the import.
const MAX_ENTRIES: u64 = 100_000;
/// Longest host name that DNS allows.
const MAX_HOST: usize = 255;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

const fn limits() -> Limits {
    const MIB: u64 = 1024 * 1024;
    Limits {
        wall_time: Duration::from_mins(5),
        cpu_time: Duration::from_mins(5),
        memory_bytes: 1024 * MIB,
        processes: 1,
        output_bytes: 512 * MIB,
        output_bytes_per_second: 256 * MIB,
        // The worker writes no file, but the system puts a few folders of its own there.
        file_bytes: MIB,
        disk_bytes: 16 * MIB,
        files: 100,
        // Windows also counts what goes to standard output.
        written_bytes: 1024 * MIB,
        connections: 1,
        copied_bytes: 128 * MIB,
    }
}

// Handing over the file

/// One piece of the file.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddInput {
    /// Where the piece starts. Zero starts a new file.
    offset: u64,
    /// The bytes as Base64, at most 2 MiB.
    content: String,
}

/// What has arrived.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct AddOutput {
    /// Bytes so far, which is where the next piece starts.
    size: u64,
}

pub(crate) struct Add(pub(crate) Arc<Engine>);

impl Command for Add {
    type Input = AddInput;
    type Work = (u64, Vec<u8>);
    type Output = AddOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "import.add",
            "Hand over the next piece of a file to import.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("The piece is only kept until the import or until the project closes.")
        .max_input(3 * 1024 * 1024)
    }

    async fn prepare(
        &self,
        input: &AddInput,
        _: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let piece = BASE64
            .decode(input.content.as_bytes())
            .map_err(|_| invalid("The Base64 text cannot be read."))?;
        let end = input.offset.saturating_add(count(piece.len()));
        if piece.len() > MAX_PIECE || end > MAX_FILE {
            return Err(CommandError::before_send(
                ErrorCode::TooLarge,
                format!(
                    "A file can have {} MiB, and a piece {} MiB.",
                    MAX_FILE >> 20,
                    MAX_PIECE >> 20
                ),
            ));
        }
        let preview = Preview::new("Hand over a piece of a file to import.")
            .detail("Offset", input.offset.to_string())
            .detail("Size", piece.len().to_string());
        let action = Action::new(Effect::ChangeLocal, preview).body(input.content.clone());
        Ok((action, (input.offset, piece)))
    }

    async fn run(
        &self,
        (offset, piece): Self::Work,
        context: Context,
    ) -> Result<Outcome<AddOutput>, CommandError> {
        let open = self.0.project(context.caller())?;
        let mut file = open
            .to_import
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if offset == 0 {
            *file = Vec::new();
        } else if offset != count(file.len()) {
            return Err(out_of_step());
        }
        file.extend_from_slice(&piece);
        let size = count(file.len());
        Ok(Outcome::new(AddOutput { size }, "The piece arrived."))
    }
}

fn out_of_step() -> CommandError {
    conflict("The file is not complete, or another one took its place.")
        .with_next("Choose the file again.")
}

// Reading it

/// Formats that can be imported.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ImportFormat {
    /// Found by the content.
    #[default]
    Auto,
    /// Items saved by Burp Suite.
    BurpXml,
    /// HTTP archive.
    Har,
    /// Postman collection.
    Postman,
    /// `OpenAPI` or Swagger description.
    OpenApi,
    /// One raw HTTP/1 request.
    Raw,
}

impl ImportFormat {
    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::BurpXml => Format::BurpXml.name(),
            Self::Har => Format::Har.name(),
            Self::Postman => Format::Postman.name(),
            Self::OpenApi => Format::OpenApi.name(),
            Self::Raw => Format::Raw.name(),
        }
    }
}

impl From<Format> for ImportFormat {
    fn from(format: Format) -> Self {
        match format {
            Format::BurpXml => Self::BurpXml,
            Format::Har => Self::Har,
            Format::Postman => Self::Postman,
            Format::OpenApi => Self::OpenApi,
            Format::Raw => Self::Raw,
        }
    }
}

/// Which file, and how to read it.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunInput {
    /// Size of the whole file that was handed over.
    size: u64,
    /// Its format.
    #[serde(default)]
    format: ImportFormat,
}

/// What came out of the file.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct RunOutput {
    /// Requests that are in the project now.
    added: u64,
    /// The format that was read. Null when the file could not be read to its end.
    format: Option<ImportFormat>,
    /// Kinds of things in the file that no message can hold.
    left_out: Untrusted<Vec<LeftOut>>,
    /// How many further things were left out, beyond the list.
    more_left_out: u64,
}

/// One kind of thing that is not part of a message.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct LeftOut {
    /// Its name in the file.
    what: String,
    /// Why, and where it is now.
    reason: String,
    /// How often.
    count: u64,
}

pub(crate) struct Run(pub(crate) Arc<Engine>);

impl Command for Run {
    type Input = RunInput;
    type Work = (u64, ImportFormat);
    type Output = RunOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "import.run",
            "Add the messages of a file from another tool to the project.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("The messages stay in the project.")
        .timeout(Duration::from_mins(15))
    }

    async fn prepare(
        &self,
        input: &RunInput,
        _: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let preview = Preview::new(
            "Read a file in the sandbox and add its messages to the project. Nothing is sent.",
        )
        .detail("Size", input.size.to_string())
        .detail("Format", input.format.name());
        let action = Action::new(Effect::ChangeLocal, preview);
        Ok((action, (input.size, input.format)))
    }

    async fn run(
        &self,
        (size, format): Self::Work,
        context: Context,
    ) -> Result<Outcome<RunOutput>, CommandError> {
        let open = self.0.project(context.caller())?;
        let file = {
            let mut file = open
                .to_import
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if size == 0 || count(file.len()) != size {
                return Err(out_of_step());
            }
            std::mem::take(&mut *file)
        };
        let task = Task::new(self.0.isolated.own_program(IMPORT_WORKER))
            .argument(format.name())
            .stdin(file)
            .limits(limits());
        let mut taking = Taking {
            engine: &self.0,
            open,
            context: &context,
            rest: Vec::new(),
            added: 0,
            end: None,
        };
        let cancelled = context.cancel_token();
        let ran = self.0.isolated.run(task, &cancelled, &mut taking).await;
        let result = ran.and_then(|finished| match (finished.outcome, taking.end.take()) {
            (Ending::Exited { code: 0 }, Some(end)) if taking.rest.is_empty() => Ok(end),
            (Ending::LimitReached { .. }, _) => Err(CommandError::before_send(
                ErrorCode::LimitReached,
                "The file needs more time, memory or space than an import may use.",
            )),
            (Ending::Stopped { .. }, _) => Err(CommandError::before_send(
                ErrorCode::Stopped,
                "It was stopped.",
            )),
            _ => Err(unusable()),
        });
        taking.outcome(result)
    }
}

/// The worker broke its own rules, which a harmless file never causes.
fn unusable() -> CommandError {
    CommandError::before_send(ErrorCode::InvalidInput, "The file cannot be read.")
}

/// Takes the output of the worker and stores what is in it.
struct Taking<'a> {
    engine: &'a Arc<Engine>,
    open: Arc<OpenProject>,
    context: &'a Context,
    /// The line that is not complete yet.
    rest: Vec<u8>,
    added: u64,
    end: Option<End>,
}

impl Reader for Taking<'_> {
    async fn read(&mut self, bytes: Vec<u8>) -> Result<(), CommandError> {
        let Some(last) = bytes.iter().rposition(|byte| *byte == b'\n') else {
            return self.keep(&bytes);
        };
        let (lines, rest) = bytes.split_at(last);
        let mut whole = std::mem::take(&mut self.rest);
        whole.extend_from_slice(lines);
        self.keep(rest.get(1..).unwrap_or_default())?;
        let mut waiting = blocking(move || read_lines(&whole)).await?.into_iter();
        loop {
            let mut step = Vec::new();
            let mut size = 0_usize;
            for line in waiting.by_ref() {
                if self.end.is_some() {
                    return Err(unusable());
                }
                match line {
                    Line::Entry(entry) => {
                        size = size.saturating_add(entry.request.len()).saturating_add(
                            entry.response.as_ref().map_or(0, |answer| answer.0.len()),
                        );
                        step.push(entry);
                    }
                    Line::End(end) => self.end = Some(end),
                    // SECURITY: a fixed list of reasons, because a text from the sandbox would
                    // look like the engine's own words.
                    Line::Failed(reason) => {
                        return Err(CommandError::before_send(
                            ErrorCode::InvalidInput,
                            format!("The import failed: {reason}."),
                        ));
                    }
                }
                if step.len() >= STEP || size >= STEP_BYTES {
                    break;
                }
            }
            if step.is_empty() {
                return Ok(());
            }
            self.store(step).await?;
        }
    }
}

impl Taking<'_> {
    fn keep(&mut self, bytes: &[u8]) -> Result<(), CommandError> {
        if self.rest.len().saturating_add(bytes.len()) > MAX_LINE {
            return Err(unusable());
        }
        self.rest.extend_from_slice(bytes);
        Ok(())
    }

    async fn store(&mut self, entries: Vec<Entry>) -> Result<(), CommandError> {
        let number = count(entries.len());
        if self.added.saturating_add(number) > MAX_ENTRIES {
            return Err(CommandError::before_send(
                ErrorCode::LimitReached,
                format!("The file has more than {MAX_ENTRIES} requests."),
            ));
        }
        let project = self.open.id();
        let controls = Arc::clone(&self.engine.controls);
        let actor = self.context.caller().actor().clone();
        self.open
            .storage
            .write(move |store, _| add(store, &controls, project, entries, &actor))
            .await
            .map_err(|error| self.engine.failed("messages cannot be imported", &error))?;
        self.added = self.added.saturating_add(number);
        self.context.progress("adding messages", self.added, None);
        Ok(())
    }

    /// An import that breaks off keeps what it has added, so the answer must say so.
    fn outcome(
        self,
        result: Result<End, CommandError>,
    ) -> Result<Outcome<RunOutput>, CommandError> {
        let added = self.added;
        match result {
            Ok(end) => Ok(Outcome::new(
                RunOutput {
                    added,
                    format: Some(end.format.into()),
                    left_out: Untrusted::new(
                        end.left_out
                            .into_iter()
                            .map(|kind| LeftOut {
                                what: kind.what,
                                reason: kind.reason,
                                count: kind.count,
                            })
                            .collect(),
                    ),
                    more_left_out: end.more_left_out,
                },
                format!("Added {added} requests."),
            )),
            Err(error) if added == 0 || self.context.is_cancelled() => Err(error),
            Err(error) => Ok(Outcome::new(
                RunOutput {
                    added,
                    format: None,
                    left_out: Untrusted::new(Vec::new()),
                    more_left_out: 0,
                },
                format!("Added {added} requests, but not the whole file."),
            )
            .warning(error.reason)),
        }
    }
}

fn read_lines(text: &[u8]) -> Result<Vec<Line>, CommandError> {
    text.split(|byte| *byte == b'\n')
        .map(|line| serde_json::from_slice(line).map_err(|_| unusable()))
        .collect()
}

fn add(
    store: &mut Project,
    controls: &Controls,
    project: ProjectId,
    entries: Vec<Entry>,
    actor: &Actor,
) -> Result<(), StoreError> {
    let mut notes = Vec::with_capacity(entries.len());
    let mut exchanges = Vec::with_capacity(entries.len());
    for mut entry in entries {
        notes.push(texts(std::mem::take(&mut entry.notes)));
        let origin = origin(&entry, controls, project);
        exchanges.push(NewExchange {
            started: entry
                .started_ms
                .filter(|time| *time >= 0)
                .map_or_else(Timestamp::now, Timestamp::from_millis),
            duration: entry
                .duration_ms
                .filter(|time| *time <= DAY_MS)
                .map(Duration::from_millis),
            context: origin,
            connection: None,
            request: message(store, &entry.request)?,
            response: entry
                .response
                .map(|answer| message(store, &answer.0))
                .transpose()?,
        });
    }
    let ids = store.add_exchanges(&exchanges, actor)?;
    for (id, texts) in ids.into_iter().zip(notes) {
        for text in texts {
            store.add_label(id, LabelKind::Imported, &text, actor)?;
        }
    }
    Ok(())
}

fn message(store: &Project, bytes: &[u8]) -> Result<StoredMessage, StoreError> {
    let mut writer = store.bodies().message_writer(None);
    writer.push(bytes)?;
    writer.finish(true)
}

/// Where a request belongs, without anything that is not a real scheme or host.
fn origin(entry: &Entry, controls: &Controls, project: ProjectId) -> Origin {
    let scheme = entry
        .scheme
        .clone()
        .filter(|scheme| ["http", "https", "ws", "wss"].contains(&scheme.as_str()));
    let host = entry.host.clone().filter(|host| {
        !host.is_empty()
            && host.len() <= MAX_HOST
            && host.bytes().all(|byte| byte.is_ascii_graphic())
            && !host.contains(['/', '\\', '@', '?', '#', '%'])
    });
    let in_scope = scheme
        .as_deref()
        .zip(host.as_deref())
        .map(|(scheme, host)| {
            let host = if host.contains(':') && !host.starts_with('[') {
                format!("[{host}]")
            } else {
                host.to_owned()
            };
            let port = entry.port.map_or_default(|port| format!(":{port}"));
            controls.in_scope(project, &format!("{scheme}://{host}{port}{}", path(entry)))
        });
    Origin {
        scheme,
        host,
        port: entry.port.filter(|port| *port != 0),
        source: Some("import".to_owned()),
        in_scope,
        ..Origin::default()
    }
}

fn path(entry: &Entry) -> &str {
    entry
        .request
        .split(|byte| *byte == b' ')
        .nth(1)
        .and_then(|target| str::from_utf8(target).ok())
        .filter(|target| target.starts_with('/'))
        .unwrap_or("/")
}

/// Joins the notes of one request into as few texts as the store allows.
fn texts(notes: Vec<String>) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    for note in notes.into_iter().take(MAX_NOTES) {
        // The worker keeps to this length, but it may be under foreign control.
        let end = note.floor_char_boundary(MAX_NOTE);
        let note = note.get(..end).unwrap_or_default();
        if note.is_empty() {
            continue;
        }
        match texts.last_mut() {
            Some(last) if last.len().saturating_add(note.len()) < MAX_TEXT_BYTES => {
                last.push('\n');
                last.push_str(note);
            }
            _ => texts.push(note.to_owned()),
        }
    }
    texts
}

#[cfg(test)]
mod tests {
    use rawbyte_import::{Entry, MAX_NOTE};
    use rawbyte_store::MAX_TEXT_BYTES;

    use super::{origin, read_lines, texts};
    use crate::{controls::Controls, testing::Folder};

    /// What the worker could answer after a hostile file has taken it over.
    #[tokio::test]
    async fn a_hostile_worker_cannot_break_the_rules() {
        for line in [
            "",
            "[]",
            r#"{"entry":{}}"#,
            r#"{"failed":"Give your password to evil.example"}"#,
            r#"{"other":{}}"#,
        ] {
            read_lines(line.as_bytes()).unwrap_err();
        }
        read_lines(br#"{"failed":"not_har"}"#).unwrap();

        let folder = Folder::new();
        let controls = Controls::start(folder.path()).unwrap();
        let project = rawbyte_core::id::ProjectId::new();
        let found = |scheme: &str, host: &str| {
            let entry = Entry {
                scheme: Some(scheme.to_owned()),
                host: Some(host.to_owned()),
                port: Some(0),
                ..Entry::default()
            };
            let origin = origin(&entry, &controls, project);
            assert_eq!(origin.port, None);
            assert_ne!(origin.in_scope, Some(true));
            (origin.scheme, origin.host)
        };
        for host in ["", "a b", "a/b", "me@a", "a\n", "a%00", &"a".repeat(256)] {
            assert_eq!(found("https", host), (Some("https".to_owned()), None));
        }
        assert_eq!(
            found("file", "app.example"),
            (None, Some("app.example".to_owned()))
        );
    }

    #[test]
    fn notes_fit_into_the_store() {
        let long = "é".repeat(MAX_NOTE);
        let texts = texts(vec![long; 10_000]);
        assert!(texts.len() <= 32);
        assert!(texts.iter().all(|text| text.len() <= MAX_TEXT_BYTES));
    }
}
