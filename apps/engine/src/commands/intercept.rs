//! What waits for a decision in the proxy.
//!
//! Every decision names the run of the proxy and the item in it. Item numbers start again with
//! each run, so without that a late click could decide about something else.
//!
//! A person decides directly. Everyone else has one command, which asks the person each time and
//! shows the whole change: whoever writes an answer decides what the browser of the person does
//! next, also outside the scope.

use rawbyte_client::{Field, Message};
use rawbyte_core::{
    Timestamp, Untrusted,
    id::{ExchangeId, RunId},
};
use rawbyte_gate::{Host, Scheme, Target, TestKind};
use rawbyte_proxy::{
    Action as Decision, Confirmed, Content, DecideError, Decider, Direction, Reply, Waiting,
    WhenOff,
};

use super::{capture::SwitchSettings, prelude::*, shapes::Bytes, transform::Content as Input};
use crate::{capture::View, engine::conflict};

/// Most items in one list. The rest is only counted.
const MAX_LISTED: usize = 500;

/// Largest content that can be edited here, which also fits into one message to the app.
const MAX_EDITED: usize = 1024 * 1024;

/// Part of a larger content that is shown.
const SHOWN: usize = 256 * 1024;

/// Longest content that a question shows completely, for changes that somebody else proposes.
const MAX_ASKED: usize = 8 * 1024;

const MAX_HOSTS: usize = 500;

fn view(
    engine: &Engine,
    context_project: rawbyte_core::id::ProjectId,
) -> Result<View, CommandError> {
    engine
        .capture
        .view(context_project)
        .ok_or_else(|| conflict("The capture does not run.").with_next("Start the capture."))
}

/// The proxy that the caller saw, and no later one.
fn same_run(engine: &Engine, caller: &Caller, run: RunId) -> Result<View, CommandError> {
    let view = view(engine, caller.project())?;
    if view.run == run {
        Ok(view)
    } else {
        Err(gone())
    }
}

fn gone() -> CommandError {
    CommandError::before_send(ErrorCode::NotFound, "This item no longer waits.")
        .with_next("Read the list again.")
}

fn find(view: &View, item: u64) -> Result<Waiting, CommandError> {
    view.intercept
        .waiting()
        .into_iter()
        .find(|waiting| waiting.item == item)
        .ok_or_else(gone)
}

fn refused(error: DecideError) -> CommandError {
    let code = match error {
        DecideError::Gone => return gone(),
        DecideError::WrongAction => ErrorCode::InvalidInput,
        DecideError::Outside => ErrorCode::OutOfScope,
        DecideError::NeedsPerson | DecideError::NotConfirmed => ErrorCode::PermissionDenied,
    };
    CommandError::before_send(code, format!("{error}."))
}

// -----------------------------------------------------------------------------
// Reading
// -----------------------------------------------------------------------------

/// What kind of item waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ItemKind {
    /// A request before it is sent.
    Request,
    /// A response before the browser gets it.
    Response,
    /// A WebSocket message from the browser.
    MessageToServer,
    /// A WebSocket message from the server.
    MessageToBrowser,
    /// A request outside the scope. It can only be forwarded or dropped.
    Outside,
}

/// One waiting item.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ItemOutput {
    /// Number in this run.
    item: u64,
    /// What it is.
    kind: ItemKind,
    /// The stored exchange that it belongs to.
    exchange: Option<ExchangeId>,
    /// When it started to wait.
    since: Timestamp,
    /// When the browser will probably give up.
    client_leaves: Timestamp,
    /// Size of its content.
    size: u64,
    /// Text that the traffic controls.
    traffic: Untrusted<ItemText>,
}

/// Where a waiting item goes.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ItemText {
    /// `http` or `https`.
    scheme: String,
    /// Host.
    host: String,
    /// Port.
    port: u16,
    /// Method of a request.
    method: Option<String>,
    /// Path and query of a request in scope, at most 2048 bytes.
    path: Option<String>,
    /// Status of a response.
    status: Option<String>,
}

fn kind_of(content: &Content) -> ItemKind {
    match content {
        Content::Request(_) => ItemKind::Request,
        Content::Response(_) => ItemKind::Response,
        Content::Message { direction, .. } => match direction {
            Direction::ToServer => ItemKind::MessageToServer,
            Direction::ToBrowser => ItemKind::MessageToBrowser,
        },
        Content::Outside { .. } => ItemKind::Outside,
    }
}

const fn scheme(target: &Target) -> &'static str {
    match target.scheme {
        Scheme::Https => "https",
        Scheme::Http => "http",
        Scheme::Tcp => "tcp",
    }
}

/// Second and third word of a first line, or the pseudo-headers with the same meaning.
fn first_words(content: &Content) -> (Option<String>, Option<String>) {
    const LONGEST: usize = 2048;
    let text = |bytes: &[u8]| {
        let short = bytes.get(..LONGEST).unwrap_or(bytes);
        String::from_utf8_lossy(short).into_owned()
    };
    let words = |bytes: &[u8]| {
        let line = bytes
            .split(|byte| *byte == b'\n')
            .next()
            .unwrap_or_default();
        let mut words = line.trim_ascii_end().split(|byte| *byte == b' ');
        (words.next().map(text), words.next().map(text))
    };
    let field = |fields: &[Field], name| {
        fields
            .iter()
            .find(|field| field.is(name))
            .map(|field| text(&field.value))
    };
    match content {
        Content::Request(Message::Http1(payload)) => words(payload.wire_bytes()),
        Content::Request(Message::Http2(request)) => (
            field(&request.fields, ":method"),
            field(&request.fields, ":path"),
        ),
        Content::Response(Reply::Http1(bytes)) => (None, words(bytes).1),
        Content::Response(Reply::Http2 { fields, .. }) => (None, field(fields, ":status")),
        Content::Outside { method } => (Some(method.clone()), None),
        Content::Message { .. } => (None, None),
    }
}

fn describe(view: &View, waiting: &Waiting) -> ItemOutput {
    let kind = kind_of(&waiting.content);
    let (first, second) = first_words(&waiting.content);
    let (path, status) = if kind == ItemKind::Response {
        (None, second)
    } else {
        (second, None)
    };
    ItemOutput {
        item: waiting.item,
        kind,
        exchange: view.exchange(waiting.exchange),
        since: waiting.since,
        client_leaves: waiting.client_leaves,
        size: size_of(&waiting.content),
        traffic: Untrusted::new(ItemText {
            scheme: scheme(&waiting.target).to_owned(),
            host: waiting.target.host.to_string(),
            port: waiting.target.port,
            method: first,
            path,
            status,
        }),
    }
}

fn size_of(content: &Content) -> u64 {
    let fields = |fields: &[Field]| {
        fields.iter().fold(0_usize, |size, field| {
            size.saturating_add(field.name.len())
                .saturating_add(field.value.len())
        })
    };
    count(match content {
        Content::Request(Message::Http1(payload)) => payload.wire_bytes().len(),
        Content::Request(Message::Http2(request)) => {
            fields(&request.fields).saturating_add(request.body.wire_bytes().len())
        }
        Content::Response(Reply::Http1(bytes)) => bytes.len(),
        Content::Response(Reply::Http2 {
            fields: head, body, ..
        }) => fields(head).saturating_add(body.len()),
        Content::Message { payload, .. } => payload.len(),
        Content::Outside { .. } => 0,
    })
}

/// Everything that waits.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct WaitingOutput {
    /// The run that the items belong to, or null while no proxy runs.
    run: Option<RunId>,
    /// The items in the order in which they arrived, at most 500.
    items: Vec<ItemOutput>,
    /// How many wait in total.
    total: u64,
}

pub(crate) struct List(pub(crate) Arc<Engine>);

impl Command for List {
    type Input = NoInput;
    type Work = ();
    type Output = WaitingOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "intercept.list",
            "Show what waits for a decision.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .person_only()
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("Show what waits for a decision."), ()))
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<WaitingOutput>, CommandError> {
        let project = self.0.project(context.caller())?.id();
        let output = match self.0.capture.view(project) {
            None => WaitingOutput {
                run: None,
                items: Vec::new(),
                total: 0,
            },
            Some(view) => {
                let waiting = view.intercept.waiting();
                WaitingOutput {
                    run: Some(view.run),
                    total: count(waiting.len()),
                    items: waiting
                        .iter()
                        .take(MAX_LISTED)
                        .map(|waiting| describe(&view, waiting))
                        .collect(),
                }
            }
        };
        Ok(Outcome::new(output, "Listed what waits."))
    }
}

/// Names one waiting item.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ItemInput {
    /// The run that the list named.
    run: RunId,
    /// Number of the item.
    item: u64,
}

/// The content of one item.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ContentOutput {
    /// What it is.
    kind: ItemKind,
    /// Whether it is HTTP/2. Its head is then one line `name: value` for each field, with an empty
    /// line before the body, and an edit has to have the same form.
    is_http2: bool,
    /// Whether the content is complete and can be edited in this form.
    is_editable: bool,
    /// The content, or its first 256 KiB when it is larger than 1 MiB.
    content: Untrusted<Bytes>,
}

pub(crate) struct Get(pub(crate) Arc<Engine>);

impl Command for Get {
    type Input = ItemInput;
    type Work = ItemInput;
    type Output = ContentOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "intercept.get",
            "Read one waiting item.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .person_only()
    }

    async fn prepare(
        &self,
        input: &ItemInput,
        _: &Caller,
    ) -> Result<(Action, ItemInput), CommandError> {
        Ok((reading("Read one waiting item."), *input))
    }

    async fn run(
        &self,
        input: ItemInput,
        context: Context,
    ) -> Result<Outcome<ContentOutput>, CommandError> {
        let view = same_run(&self.0, context.caller(), input.run)?;
        let waiting = find(&view, input.item)?;
        let form = Form::of(&waiting.content);
        let is_small = form.bytes.len() <= MAX_EDITED;
        let shown = if is_small {
            &*form.bytes
        } else {
            form.bytes.get(..SHOWN).unwrap_or_default()
        };
        let kind = kind_of(&waiting.content);
        let output = ContentOutput {
            kind,
            is_http2: form.is_http2,
            is_editable: is_small && form.is_exact && kind != ItemKind::Outside,
            content: Untrusted::new(shown.into()),
        };
        Ok(Outcome::new(output, "Read the item."))
    }
}

// -----------------------------------------------------------------------------
// The editable form
// -----------------------------------------------------------------------------

/// Content as the bytes that a person edits.
struct Form {
    bytes: Vec<u8>,
    is_http2: bool,
    /// Whether reading the bytes back gives the same content.
    is_exact: bool,
}

impl Form {
    fn of(content: &Content) -> Self {
        let plain = |bytes: &[u8]| Self {
            bytes: bytes.to_vec(),
            is_http2: false,
            is_exact: true,
        };
        match content {
            Content::Request(Message::Http1(payload)) => plain(payload.wire_bytes()),
            Content::Request(Message::Http2(request)) => {
                Self::http2(&request.fields, request.body.wire_bytes())
            }
            Content::Response(Reply::Http1(bytes)) => plain(bytes),
            Content::Response(Reply::Http2 { fields, body, .. }) => Self::http2(fields, body),
            Content::Message { payload, .. } => plain(payload),
            Content::Outside { .. } => plain(b""),
        }
    }

    fn http2(fields: &[Field], body: &[u8]) -> Self {
        let mut bytes = Vec::new();
        for field in fields {
            bytes.extend_from_slice(&field.name);
            bytes.extend_from_slice(b": ");
            bytes.extend_from_slice(&field.value);
            bytes.extend_from_slice(b"\r\n");
        }
        bytes.extend_from_slice(b"\r\n");
        bytes.extend_from_slice(body);
        // A line break inside a value, or a colon inside a name, would be read back differently.
        let is_exact =
            read_http2(&bytes).is_ok_and(|(read, rest)| read.as_slice() == fields && rest == body);
        Self {
            bytes,
            is_http2: true,
            is_exact,
        }
    }
}

/// Reads fields and body from the form of [`Form::http2`]. Lines may end with LF alone.
fn read_http2(bytes: &[u8]) -> Result<(Vec<Field>, &[u8]), CommandError> {
    let mut fields = Vec::new();
    let mut rest = bytes;
    for number in 1_u32.. {
        let end = rest
            .iter()
            .position(|byte| *byte == b'\n')
            .ok_or_else(|| invalid("An empty line has to follow the last field."))?;
        let line = rest.get(..end).unwrap_or_default();
        rest = rest.get(end.saturating_add(1)..).unwrap_or_default();
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            break;
        }
        // The names of pseudo-headers start with a colon.
        let colon = line
            .iter()
            .skip(1)
            .position(|byte| *byte == b':')
            .map(|colon| colon.saturating_add(1))
            .ok_or_else(|| invalid(format!("Line {number} has no colon after a name.")))?;
        let value = line.get(colon.saturating_add(1)..).unwrap_or_default();
        fields.push(Field::new(
            line.get(..colon).unwrap_or_default(),
            value.strip_prefix(b" ").unwrap_or(value),
        ));
    }
    Ok((fields, rest))
}

/// What is made of the new bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Purpose {
    /// They replace the waiting content.
    Edit,
    /// They are the response to a waiting request, and nothing is sent to the server.
    Answer,
}

/// The decision that puts these bytes in the place of what waits.
///
/// Lengths and everything else stay as written. Fields after the body of HTTP/2 stay as they were.
fn decision(content: &Content, purpose: Purpose, bytes: &[u8]) -> Result<Decision, CommandError> {
    let reply = |is_http2: bool, trailers: &[Field]| {
        Ok(Decision::Answer(if is_http2 {
            let (fields, body) = read_http2(bytes)?;
            Reply::Http2 {
                fields,
                body: body.to_vec(),
                trailers: trailers.to_vec(),
            }
        } else {
            Reply::Http1(bytes.to_vec())
        }))
    };
    match (content, purpose) {
        (Content::Outside { .. }, _) => Err(refused(DecideError::Outside)),
        (Content::Request(message), Purpose::Answer) => {
            reply(matches!(message, Message::Http2(_)), &[])
        }
        (Content::Request(Message::Http1(_)), Purpose::Edit) => {
            Ok(Decision::EditRequest(Message::Http1(bytes.into())))
        }
        (Content::Request(Message::Http2(old)), Purpose::Edit) => {
            let (fields, body) = read_http2(bytes)?;
            let mut new = old.clone();
            new.fields = fields;
            new.body = body.into();
            Ok(Decision::EditRequest(Message::Http2(new)))
        }
        (Content::Response(Reply::Http1(_)), Purpose::Edit) => reply(false, &[]),
        (Content::Response(Reply::Http2 { trailers, .. }), Purpose::Edit) => reply(true, trailers),
        (Content::Message { .. }, Purpose::Edit) => Ok(Decision::EditMessage(bytes.to_vec())),
        (Content::Response(_) | Content::Message { .. }, Purpose::Answer) => {
            Err(invalid("Only a waiting request can be answered."))
        }
    }
}

// -----------------------------------------------------------------------------
// Switches
// -----------------------------------------------------------------------------

/// What happens to items whose switch is turned off.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LeftOver {
    /// They go on unchanged.
    Forward,
    /// They are dropped.
    Drop,
}

/// Input of a change to the switches.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SwitchInput {
    /// Which traffic waits from now on.
    switches: SwitchSettings,
    /// What happens to items that wait and whose switch is now off. Needed when there are some.
    #[serde(default)]
    when_off: Option<LeftOver>,
    /// Traffic of these hosts never waits. The list replaces the one from before, and stays when
    /// left out.
    #[serde(default)]
    skip_hosts: Option<Vec<String>>,
}

/// What a decision did.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct DecidedOutput {
    /// Items that were decided.
    decided: u64,
    /// Items that no longer waited.
    gone: u64,
}

pub(crate) struct Set(pub(crate) Arc<Engine>);

impl Command for Set {
    type Input = SwitchInput;
    type Work = (SwitchInput, Option<Vec<Host>>);
    type Output = DecidedOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "intercept.set",
            "Choose which traffic waits for a decision.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Items that went on cannot be held again. You can switch it back.")
    }

    async fn prepare(
        &self,
        input: &SwitchInput,
        _: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let hosts = input
            .skip_hosts
            .as_ref()
            .map(|hosts| {
                if hosts.len() > MAX_HOSTS {
                    return Err(invalid(format!("Use at most {MAX_HOSTS} hosts.")));
                }
                hosts
                    .iter()
                    .map(|host| {
                        Host::parse(host)
                            .map_err(|error| invalid(format!("A host cannot be used: {error}.")))
                    })
                    .collect()
            })
            .transpose()?;
        let preview = Preview::new("Change which traffic waits for a decision.");
        Ok((
            Action::new(Effect::ChangeLocal, preview),
            (input.clone(), hosts),
        ))
    }

    async fn run(
        &self,
        (input, hosts): Self::Work,
        context: Context,
    ) -> Result<Outcome<DecidedOutput>, CommandError> {
        let view = view(&self.0, context.caller().project())?;
        let switches = input.switches;
        let is_left = |waiting: &Waiting| match kind_of(&waiting.content) {
            ItemKind::Request => !switches.requests,
            ItemKind::Response => !switches.responses,
            ItemKind::MessageToServer | ItemKind::MessageToBrowser => !switches.messages,
            ItemKind::Outside => !(switches.requests && switches.outside),
        };
        if input.when_off.is_none() && view.intercept.waiting().iter().any(is_left) {
            return Err(conflict("Some items still wait.")
                .with_next("Choose whether they are forwarded or dropped."));
        }
        if let Some(hosts) = hosts {
            view.skip_hosts(hosts);
        }
        let when_off = match input.when_off {
            Some(LeftOver::Drop) => WhenOff::Drop,
            // An item that arrived just now is only delayed when it goes on.
            Some(LeftOver::Forward) | None => WhenOff::Forward,
        };
        let decided = view.intercept.set(switches.into(), when_off);
        let output = DecidedOutput {
            decided: count(decided),
            gone: 0,
        };
        Ok(Outcome::new(output, "Changed which traffic waits."))
    }
}

// -----------------------------------------------------------------------------
// Decisions of the person
// -----------------------------------------------------------------------------

/// Names waiting items.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ItemsInput {
    /// The run that the list named.
    run: RunId,
    /// Numbers of the items.
    items: Vec<u64>,
}

/// Lets items go on, or drops them.
pub(crate) struct Release {
    pub(crate) engine: Arc<Engine>,
    pub(crate) drops: bool,
}

impl Command for Release {
    type Input = ItemsInput;
    type Work = ItemsInput;
    type Output = DecidedOutput;

    /// Write and not Send: the browser of the person sent it, and this only ends the delay. The
    /// proxy still asks the gate before anything leaves.
    fn definition(&self) -> Definition {
        let (name, summary, note) = if self.drops {
            (
                "intercept.drop",
                "Drop waiting items.",
                "What was dropped is gone. The browser can send it again.",
            )
        } else {
            (
                "intercept.forward",
                "Let waiting items go on unchanged.",
                "What went on cannot be taken back.",
            )
        };
        Definition::new(name, summary, PermissionClass::Write, Risk::Passive)
            .person_only()
            .cannot_undo(note)
    }

    async fn prepare(
        &self,
        input: &ItemsInput,
        _: &Caller,
    ) -> Result<(Action, ItemsInput), CommandError> {
        if input.items.is_empty() {
            return Err(invalid("Choose at least one item."));
        }
        let sentence = if self.drops {
            "Drop {} waiting items."
        } else {
            "Let {} waiting items go on."
        };
        let preview = Preview::with_numbers(sentence, &[count(input.items.len())]);
        Ok((Action::new(Effect::ChangeLocal, preview), input.clone()))
    }

    async fn run(
        &self,
        input: ItemsInput,
        context: Context,
    ) -> Result<Outcome<DecidedOutput>, CommandError> {
        let view = same_run(&self.engine, context.caller(), input.run)?;
        let by = decider(context.caller());
        let (mut decided, mut gone) = (0_u64, 0_u64);
        for item in input.items {
            let action = if self.drops {
                Decision::Drop
            } else {
                Decision::Forward
            };
            match view.intercept.decide(item, &by, action) {
                Ok(()) => decided = decided.saturating_add(1),
                Err(DecideError::Gone) => gone = gone.saturating_add(1),
                Err(error) => return Err(refused(error)),
            }
        }
        Ok(Outcome::new(
            DecidedOutput { decided, gone },
            "Decided about the items.",
        ))
    }
}

/// SECURITY: the actor comes from the connection. Nothing in a call can name another one.
fn decider(caller: &Caller) -> Decider {
    Decider {
        actor: caller.actor().clone(),
        kind: TestKind::Manual,
        confirmed: None,
    }
}

/// New content for one item.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeInput {
    /// The run that the list named.
    run: RunId,
    /// Number of the item.
    item: u64,
    /// The new content, in the form that `intercept.get` gave.
    content: Input,
}

/// A change that is ready to be made.
pub(crate) struct Prepared {
    run: RunId,
    item: u64,
    decision: Decision,
}

impl Prepared {
    fn new(waiting: &Waiting, input: &ChangeInput, purpose: Purpose) -> Result<Self, CommandError> {
        let bytes = input.content.read()?;
        if bytes.len() > MAX_EDITED {
            return Err(CommandError::before_send(
                ErrorCode::TooLarge,
                "The content is larger than 1 MiB.",
            ));
        }
        Ok(Self {
            run: input.run,
            item: input.item,
            decision: decision(&waiting.content, purpose, &bytes)?,
        })
    }

    fn make(
        self,
        engine: &Engine,
        caller: &Caller,
        by: &Decider,
    ) -> Result<Outcome<DecidedOutput>, CommandError> {
        same_run(engine, caller, self.run)?
            .intercept
            .decide(self.item, by, self.decision)
            .map_err(refused)?;
        let output = DecidedOutput {
            decided: 1,
            gone: 0,
        };
        Ok(Outcome::new(output, "Changed the item, and it goes on."))
    }
}

/// The address of an item after the decision, as the scope compares it.
fn address(waiting: &Waiting, decision: &Decision) -> String {
    let path = match decision {
        Decision::EditRequest(message) => first_words(&Content::Request(message.clone())).1,
        _ => None,
    };
    let path = path
        .filter(|path| path.starts_with('/'))
        .unwrap_or_else(|| "/".to_owned());
    format!("{}{path}", waiting.target)
}

/// Changes a request or message of the person's browser and sends it.
pub(crate) struct Edit(pub(crate) Arc<Engine>);

impl Command for Edit {
    type Input = ChangeInput;
    type Work = Prepared;
    type Output = DecidedOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "intercept.edit",
            "Change a waiting request or message and send it.",
            PermissionClass::Send,
            Risk::Low,
        )
        .person_only()
        .cannot_undo("What was sent cannot be taken back.")
        .max_input(MAX_INPUT)
    }

    async fn prepare(
        &self,
        input: &ChangeInput,
        caller: &Caller,
    ) -> Result<(Action, Prepared), CommandError> {
        let waiting = find(&same_run(&self.0, caller, input.run)?, input.item)?;
        if matches!(*waiting.content, Content::Response(_)) {
            return Err(invalid("A response is changed with `intercept.answer`."));
        }
        let prepared = Prepared::new(&waiting, input, Purpose::Edit)?;
        let preview = Preview::new("Send the changed content.");
        let action = Action::new(Effect::SendChange, preview)
            .target(address(&waiting, &prepared.decision))
            .requests(1);
        Ok((action, prepared))
    }

    async fn run(
        &self,
        work: Prepared,
        context: Context,
    ) -> Result<Outcome<DecidedOutput>, CommandError> {
        let caller = context.caller();
        work.make(&self.0, caller, &decider(caller))
    }
}

/// Input in Base64 needs a third more than the content.
const MAX_INPUT: usize = MAX_EDITED * 2;

/// Gives the browser another response, for a waiting request or in place of the real one.
pub(crate) struct Answer(pub(crate) Arc<Engine>);

impl Command for Answer {
    type Input = ChangeInput;
    type Work = Prepared;
    type Output = DecidedOutput;

    /// Write and not Send: it reaches the browser of the person and no target.
    fn definition(&self) -> Definition {
        Definition::new(
            "intercept.answer",
            "Give the browser this response.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("The browser has the response. Reload the page to ask again.")
        .max_input(MAX_INPUT)
    }

    async fn prepare(
        &self,
        input: &ChangeInput,
        caller: &Caller,
    ) -> Result<(Action, Prepared), CommandError> {
        let waiting = find(&same_run(&self.0, caller, input.run)?, input.item)?;
        let purpose = if matches!(*waiting.content, Content::Response(_)) {
            Purpose::Edit
        } else {
            Purpose::Answer
        };
        let prepared = Prepared::new(&waiting, input, purpose)?;
        let preview = Preview::new("Give the browser this response.");
        Ok((Action::new(Effect::ChangeLocal, preview), prepared))
    }

    async fn run(
        &self,
        work: Prepared,
        context: Context,
    ) -> Result<Outcome<DecidedOutput>, CommandError> {
        let caller = context.caller();
        work.make(&self.0, caller, &decider(caller))
    }
}

// -----------------------------------------------------------------------------
// Decisions of everyone else
// -----------------------------------------------------------------------------

/// A change that somebody other than the person proposes.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProposeInput {
    /// The run that the list named.
    run: RunId,
    /// Number of the item.
    item: u64,
    /// What the content is for.
    purpose: Purpose,
    /// The new content, at most 8 KiB of text, because the person has to see all of it.
    content: Input,
}

/// Changes an item after the person has confirmed exactly this change.
pub(crate) struct Propose(pub(crate) Arc<Engine>);

impl Command for Propose {
    type Input = ProposeInput;
    type Work = Prepared;
    type Output = DecidedOutput;

    /// SECURITY: Sensitive with [`Effect::ChangeControls`], because no rule, plan or mode can
    /// answer for the person there. The answer covers the item, its content and the new content.
    fn definition(&self) -> Definition {
        Definition::new(
            "intercept.propose",
            "Change waiting traffic of the browser after you have confirmed it.",
            PermissionClass::Sensitive,
            Risk::Medium,
        )
        .tool("intercept_propose")
        .cannot_undo("What was sent cannot be taken back.")
    }

    async fn prepare(
        &self,
        input: &ProposeInput,
        caller: &Caller,
    ) -> Result<(Action, Prepared), CommandError> {
        let waiting = find(&same_run(&self.0, caller, input.run)?, input.item)?;
        let change = ChangeInput {
            run: input.run,
            item: input.item,
            content: input.content.clone(),
        };
        let prepared = Prepared::new(&waiting, &change, input.purpose)?;
        let before = Form::of(&waiting.content).bytes;
        let after = input.content.read()?;
        // SECURITY: a person cannot confirm what the question does not show.
        let shown = |bytes: &[u8]| {
            std::str::from_utf8(bytes)
                .ok()
                .filter(|text| text.len() <= MAX_ASKED)
                .map(ToOwned::to_owned)
        };
        let new = shown(&after).ok_or_else(|| {
            invalid("The new content is not text of at most 8 KiB, so nobody could confirm it.")
        })?;
        let old = shown(&before).unwrap_or_else(|| "content that is too long to show".to_owned());
        let (sentence, label) = match (kind_of(&waiting.content), input.purpose) {
            (_, Purpose::Answer) => (
                "Give your browser this response, and send nothing to the server.",
                "Response",
            ),
            (ItemKind::Response, _) => ("Change this response for your browser.", "Response"),
            (ItemKind::Request, _) => ("Change this request of your browser.", "Request"),
            _ => ("Change this WebSocket message.", "Message"),
        };
        let difference = if input.purpose == Purpose::Answer {
            Difference::added(label, new)
        } else {
            Difference::changed(label, old, new)
        };
        let action = Action::new(Effect::ChangeControls, Preview::new(sentence))
            .target(address(&waiting, &prepared.decision))
            .difference(difference)
            .body(format!("{} {}", input.run, input.item))
            .body(before)
            .body(after);
        Ok((action, prepared))
    }

    async fn run(
        &self,
        work: Prepared,
        context: Context,
    ) -> Result<Outcome<DecidedOutput>, CommandError> {
        let caller = context.caller();
        let mut by = decider(caller);
        if !caller.is_person() {
            // SECURITY: this line is reached only after the person confirmed this very action, see
            // the definition. The queue compares item and change once more.
            by.confirmed = Some(Arc::new(Confirmed {
                item: work.item,
                action: work.decision.clone(),
            }));
        }
        work.make(&self.0, caller, &by)
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_client::Field;

    use super::{Form, read_http2};

    #[test]
    fn fields_of_http2_survive_the_editable_form() {
        let fields = [
            Field::new(":method", "GET"),
            Field::new("a", ""),
            Field::new("b", "c: d"),
            Field::new("b", " two spaces"),
        ];
        let form = Form::http2(&fields, b"line\r\n\r\nbody");
        assert!(form.is_exact);
        let (read, body) = read_http2(&form.bytes).unwrap();
        assert_eq!(
            (read.as_slice(), body),
            (&fields[..], &b"line\r\n\r\nbody"[..])
        );
        for hostile in [
            Field::new("a\r\nb", "c"),
            Field::new("a", "b\nc: d"),
            Field::new("a:b", "c"),
            Field::new("", ""),
        ] {
            assert!(!Form::http2(&[hostile], b"").is_exact);
        }
    }

    #[test]
    fn an_unclear_edit_of_http2_is_refused() {
        assert!(read_http2(b":method: GET\n").is_err());
        assert!(read_http2(b"no colon\n\n").is_err());
        assert!(read_http2(b"").is_err());
        assert_eq!(read_http2(b"a:b\n\nx").unwrap().0, [Field::new("a", "b")]);
    }
}
