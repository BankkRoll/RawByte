//! Encoding, decoding, hashing and the other transforms.

use std::collections::BTreeMap;

use data_encoding::BASE64;
use rawbyte_core::Untrusted;
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use rawbyte_transform::{
    Access, ArgValue, Budget, Chain, Generated, Limits, ParamKind, Path, Registry, Scopes,
    StepSpec, Value, Variables, suggest,
};
use serde::{Deserializer, de::Error as _};
use zeroize::Zeroizing;

use super::{prelude::*, shapes::Bytes};
use crate::{engine::blocking, kept::MAX_INPUT};

/// Most bytes in one message. A larger input arrives in pieces.
const MAX_PIECE: usize = 1024 * 1024;
/// Base64 and JSON make the message larger than the bytes in it.
const MAX_MESSAGE: usize = 2 * MAX_PIECE;
/// How much of the last output and of the ones before it is returned.
const SHOWN: usize = 256 * 1024;
const SHOWN_BEFORE: usize = 8 * 1024;

/// Bytes from the caller. Exactly one form must be given.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Content {
    /// Plain text.
    #[serde(default)]
    text: Option<String>,
    /// Any bytes as Base64.
    #[serde(default)]
    base64: Option<String>,
}

impl Content {
    pub(super) fn read(&self) -> Result<Vec<u8>, CommandError> {
        let bytes = match (&self.text, &self.base64) {
            (Some(text), None) => text.clone().into_bytes(),
            (None, Some(encoded)) => BASE64
                .decode(encoded.as_bytes())
                .map_err(|_| invalid("The Base64 text cannot be read."))?,
            _ => return Err(invalid("Give either `text` or `base64`.")),
        };
        if bytes.len() > MAX_PIECE {
            return Err(CommandError::before_send(
                ErrorCode::TooLarge,
                format!("The content is larger than {MAX_PIECE} bytes."),
            )
            .with_next("Send it in pieces with `transform.hold`."));
        }
        Ok(bytes)
    }
}

// Holding a large input

/// One piece of an input.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct HoldInput {
    /// What the first piece returned. Left out for the first piece.
    #[serde(default)]
    held: Option<u64>,
    /// Size of all pieces before this one.
    at: u64,
    /// The piece, at most 1 MiB.
    piece: Content,
}

/// An input that is held for ten minutes after its last use.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct HoldOutput {
    /// Name of the input for `transform.run`.
    held: u64,
    /// Size of all pieces together.
    size: u64,
}

pub(crate) struct Hold(pub(crate) Arc<Engine>);

impl Command for Hold {
    type Input = HoldInput;
    type Work = (Caller, Option<u64>, u64, Vec<u8>);
    type Output = HoldOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "transform.hold",
            "Keep a piece of a large input in memory for a run.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .max_input(MAX_MESSAGE)
    }

    async fn prepare(
        &self,
        input: &HoldInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let work = (caller.clone(), input.held, input.at, input.piece.read()?);
        Ok((reading("Keep an input in memory."), work))
    }

    async fn run(
        &self,
        (caller, held, at, piece): Self::Work,
        _: Context,
    ) -> Result<Outcome<HoldOutput>, CommandError> {
        let (held, size) = self.0.kept.add_piece(&caller, held, at, piece)?;
        let output = HoldOutput {
            held,
            size: count(size),
        };
        Ok(Outcome::new(output, "The input is held."))
    }
}

// Listing

/// Every transform.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ListOutput {
    /// Transforms in order of name.
    transforms: Vec<TransformOutput>,
    /// Whether `transform.run` accepts keys from a person.
    keys: bool,
    /// Largest input of a run in bytes.
    max_input: u64,
    /// Most steps of a run.
    max_steps: u64,
}

/// One transform.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct TransformOutput {
    /// Stable name.
    name: String,
    /// Shorter names that mean the same.
    aliases: Vec<String>,
    /// Library group.
    group: String,
    /// Short explanation.
    summary: String,
    /// `any_bytes`, `text` or `format`.
    accepts: String,
    /// Parameters in order.
    params: Vec<ParamOutput>,
    /// Transform that undoes this one.
    inverse: Option<String>,
    /// Whether the exact input can be lost.
    lossy: bool,
    /// Why it is only for analyzing existing systems.
    legacy: Option<String>,
    /// Whether the result is one reading of several.
    is_guess: bool,
}

/// One parameter.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ParamOutput {
    /// Name.
    name: String,
    /// `text`, `integer`, `switch`, `choice` or `key`.
    kind: String,
    /// Allowed words of a choice.
    options: Vec<String>,
    /// Smallest value of an integer.
    min: Option<i64>,
    /// Largest value of an integer.
    max: Option<i64>,
    /// Whether it must be given.
    required: bool,
    /// What is used when none is given.
    default: Option<Argument>,
    /// Short explanation.
    summary: String,
}

fn json_name(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

impl From<&rawbyte_transform::Definition> for TransformOutput {
    fn from(definition: &rawbyte_transform::Definition) -> Self {
        Self {
            name: definition.name.to_string(),
            aliases: definition.aliases.iter().map(ToString::to_string).collect(),
            group: json_name(definition.group),
            summary: definition.summary.to_string(),
            accepts: json_name(definition.accepts),
            params: definition
                .params
                .iter()
                .map(|param| {
                    let (kind, options, min, max) = match &param.kind {
                        ParamKind::Text => ("text", Vec::new(), None, None),
                        ParamKind::Integer { min, max } => {
                            ("integer", Vec::new(), Some(*min), Some(*max))
                        }
                        ParamKind::Switch => ("switch", Vec::new(), None, None),
                        ParamKind::Choice { options } => (
                            "choice",
                            options.iter().map(ToString::to_string).collect(),
                            None,
                            None,
                        ),
                        ParamKind::Key => ("key", Vec::new(), None, None),
                    };
                    ParamOutput {
                        name: param.name.to_string(),
                        kind: kind.to_owned(),
                        options,
                        min,
                        max,
                        required: param.default.is_none(),
                        default: param.default.as_ref().and_then(Argument::from_default),
                        summary: param.summary.to_string(),
                    }
                })
                .collect(),
            inverse: definition.inverse.as_ref().map(ToString::to_string),
            lossy: definition.lossy,
            legacy: definition.legacy.as_ref().map(ToString::to_string),
            is_guess: definition.is_guess,
        }
    }
}

pub(crate) struct List(Registry);

impl Default for List {
    fn default() -> Self {
        Self(Registry::standard())
    }
}

impl Command for List {
    type Input = NoInput;
    type Work = ();
    type Output = ListOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "transform.list",
            "List every transform with its parameters.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("List the transforms."), ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<ListOutput>, CommandError> {
        let transforms: Vec<_> = self.0.definitions().map(TransformOutput::from).collect();
        let summary = format!("Found {} transforms.", transforms.len());
        let output = ListOutput {
            transforms,
            keys: true,
            max_input: count(MAX_INPUT),
            max_steps: count(Limits::default().max_steps),
        };
        Ok(Outcome::new(output, summary))
    }
}

// Running

/// Value of a parameter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub(crate) enum Argument {
    /// A whole number.
    Integer(i64),
    /// On or off.
    Switch(bool),
    /// Text.
    Text(String),
}

impl Argument {
    /// The default of a parameter. A variable has no fixed value, and no default is one.
    pub(super) fn from_default(value: &ArgValue) -> Option<Self> {
        Some(match value {
            ArgValue::Integer(number) => Self::Integer(*number),
            ArgValue::Switch(on) => Self::Switch(*on),
            ArgValue::Text(bytes) => Self::Text(String::from_utf8(bytes.clone()).ok()?),
            ArgValue::Variable(_) => return None,
        })
    }
}

impl From<Argument> for ArgValue {
    fn from(argument: Argument) -> Self {
        match argument {
            Argument::Integer(number) => Self::Integer(number),
            Argument::Switch(on) => Self::Switch(on),
            Argument::Text(text) => Self::Text(text.into_bytes()),
        }
    }
}

/// One step.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct StepInput {
    /// Name or alias of the transform.
    transform: String,
    /// Parameters by name.
    #[serde(default)]
    params: BTreeMap<String, Argument>,
}

/// A key for one step.
///
/// SECURITY: it has no `Debug` that shows the value, and it is read by [`read_keys`] only.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct KeyInput {
    /// Step, counted from zero.
    step: u64,
    /// Name of the key parameter.
    name: String,
    /// The key as text. The transform says how it is written.
    #[schemars(with = "String")]
    #[serde(deserialize_with = "read_key")]
    value: Zeroizing<String>,
}

impl std::fmt::Debug for KeyInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyInput").finish_non_exhaustive()
    }
}

fn read_key<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Zeroizing<String>, D::Error> {
    String::deserialize(deserializer).map(Zeroizing::new)
}

/// SECURITY: a message about a value of the wrong type repeats the value, which may be the key.
fn read_keys<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<KeyInput>, D::Error> {
    Vec::deserialize(deserializer).map_err(|_| {
        D::Error::custom("`keys` holds a step, the name of its parameter and the key as text")
    })
}

/// What a run starts with. Exactly one form must be given.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunSource {
    /// Plain text.
    #[serde(default)]
    text: Option<String>,
    /// Any bytes as Base64.
    #[serde(default)]
    base64: Option<String>,
    /// An input from `transform.hold`.
    #[serde(default)]
    held: Option<u64>,
}

/// Input of a run.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunInput {
    /// What to start with.
    input: RunSource,
    /// Steps in order. Each works on the output of the one before.
    steps: Vec<StepInput>,
    /// Keys for this run. Only a person can give them, and they are never stored.
    #[serde(default, deserialize_with = "read_keys")]
    keys: Vec<KeyInput>,
}

/// Outputs of a run.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct RunOutput {
    /// Name of the run for `transform.read`. Missing when its outputs are too large to be held.
    run: Option<u64>,
    /// Output of each step that finished.
    steps: Vec<StepOutput>,
    /// The step that failed. Later ones did not run.
    failure: Option<Failure>,
}

/// Output of one step.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct StepOutput {
    /// Full name of the transform.
    transform: String,
    /// Size of the output.
    size: u64,
    /// Whether only the start is returned: 256 KiB of the last step, 8 KiB of the others.
    cut: bool,
    /// The output.
    output: Untrusted<Bytes>,
}

/// A failed step.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Failure {
    /// Step, counted from zero.
    step: u64,
    /// Transform.
    transform: String,
    /// What went wrong.
    reason: String,
}

/// The only secrets of a run are the keys that the same person typed for it, so a read of one
/// tells nobody anything new.
struct TypedKeys;

impl AccessLog for TypedKeys {
    fn record(&self, _: &Label, _: AccessReason) {}
}

/// Gives an output to `use_output`: the real one for a person, and labels in its place for
/// everyone else when a secret flowed into it.
pub(super) fn with_output<R>(
    output: &rawbyte_transform::StepOutput,
    caller: &Caller,
    use_output: impl FnOnce(&[u8]) -> R,
) -> R {
    if caller.is_person() {
        let access = Access {
            reason: AccessReason::RevealToPerson,
            log: &TypedKeys,
        };
        output.reveal(access, use_output)
    } else if let Some(bytes) = output.visible() {
        use_output(bytes)
    } else {
        use_output(&output.shown().to_bytes())
    }
}

/// What a run starts with, wherever it was.
enum Start {
    Given(Vec<u8>),
    Held(Arc<Zeroizing<Vec<u8>>>),
}

impl Start {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Given(bytes) => bytes,
            Self::Held(bytes) => bytes,
        }
    }
}

pub(crate) struct RunWork {
    caller: Caller,
    start: Start,
    chain: Chain,
    keys: Variables,
}

pub(crate) struct Run {
    engine: Arc<Engine>,
    registry: Registry,
}

impl Run {
    pub(crate) fn new(engine: Arc<Engine>) -> Self {
        Self {
            engine,
            registry: Registry::standard(),
        }
    }

    /// Puts each key behind the name of a variable, and the name into the step that needs it.
    fn bind_keys(
        &self,
        keys: &[KeyInput],
        steps: &mut [StepSpec],
    ) -> Result<Variables, CommandError> {
        let mut variables = Variables::new();
        for (index, key) in keys.iter().enumerate() {
            let step = usize::try_from(key.step)
                .ok()
                .and_then(|step| steps.get_mut(step))
                .ok_or_else(|| invalid("A key names a step that does not exist."))?;
            let takes_it = self.registry.get(&step.transform).is_some_and(|transform| {
                let params = &transform.definition().params;
                params
                    .iter()
                    .any(|param| param.name == key.name && param.kind == ParamKind::Key)
            });
            if !takes_it {
                return Err(invalid("A key names a parameter that takes no key."));
            }
            if step.params.contains_key(&key.name) {
                return Err(invalid("A parameter has two keys."));
            }
            let broken = || CommandError::before_send(ErrorCode::Internal, "The key was not used.");
            let field = format!("k{index}");
            let path: Path = format!("key.{field}").parse().map_err(|_| broken())?;
            let label = Label::new("key", &field).map_err(|_| broken())?;
            step.params.insert(key.name.clone(), path.clone().into());
            variables.set_secret(path, Secret::new(label, key.value.as_bytes().to_vec()));
        }
        Ok(variables)
    }
}

impl Command for Run {
    type Input = RunInput;
    type Work = RunWork;
    type Output = RunOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "transform.run",
            "Run content through one or more transforms.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("transform_apply")
        .max_input(MAX_MESSAGE)
    }

    async fn prepare(
        &self,
        input: &RunInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        // SECURITY: everyone else would have to know the key, and a tool call is written down.
        if !input.keys.is_empty() && !caller.is_person() {
            return Err(CommandError::before_send(
                ErrorCode::PermissionDenied,
                "Only a person can give a key.",
            ));
        }
        let RunSource { text, base64, held } = &input.input;
        let start = match (held, text, base64) {
            (Some(held), None, None) => Start::Held(self.engine.kept.input(caller, *held)?),
            (Some(_), _, _) => return Err(invalid("Give one form of the input.")),
            (None, ..) => Start::Given(
                Content {
                    text: text.clone(),
                    base64: base64.clone(),
                }
                .read()?,
            ),
        };
        let mut steps: Vec<_> = input
            .steps
            .iter()
            .cloned()
            .map(|step| {
                step.params
                    .into_iter()
                    .fold(StepSpec::new(step.transform), |spec, (name, value)| {
                        spec.with(name, value)
                    })
            })
            .collect();
        let keys = self.bind_keys(&input.keys, &mut steps)?;
        let chain = Chain::new(steps, &self.registry, &Limits::default())?;
        let work = RunWork {
            caller: caller.clone(),
            start,
            chain,
            keys,
        };
        Ok((reading("Transform content on this computer."), work))
    }

    async fn run(
        &self,
        work: Self::Work,
        context: Context,
    ) -> Result<Outcome<RunOutput>, CommandError> {
        let cancel = context.cancel_token();
        let engine = Arc::clone(&self.engine);
        let output = blocking(move || run_chain(&engine, &work, &|| cancel.is_cancelled())).await?;
        if context.is_cancelled() {
            return Err(CommandError::before_send(
                ErrorCode::Cancelled,
                "The transforms were stopped.",
            ));
        }
        let summary = if output.failure.is_some() {
            "A step failed."
        } else {
            "Every step finished."
        };
        Ok(Outcome::new(output, summary))
    }
}

fn run_chain(
    engine: &Engine,
    work: &RunWork,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<RunOutput, CommandError> {
    let generated = Generated::at(rawbyte_core::Timestamp::now());
    let source = Scopes {
        step: Some(&work.keys),
        generated: Some(&generated),
        ..Scopes::default()
    };
    let run = work.chain.run(
        &Value::text(work.start.bytes()),
        &source,
        Budget::new(Limits::default()).cancelled_by(is_cancelled),
        Access {
            reason: AccessReason::Transform,
            log: &TypedKeys,
        },
    )?;
    let last = run.outputs.len().saturating_sub(1);
    let steps = run
        .outputs
        .iter()
        .enumerate()
        .map(|(index, step)| {
            with_output(step, &work.caller, |shown| {
                let most = if index == last { SHOWN } else { SHOWN_BEFORE };
                let mut end = most.min(shown.len());
                // Cutting inside a character would turn readable text into Base64.
                if let Ok(text) = std::str::from_utf8(shown) {
                    end = text.floor_char_boundary(end);
                }
                StepOutput {
                    transform: step.transform().to_owned(),
                    size: count(shown.len()),
                    cut: end < shown.len(),
                    output: Untrusted::new(shown.get(..end).unwrap_or_default().into()),
                }
            })
        })
        .collect();
    Ok(RunOutput {
        steps,
        failure: run.failure.map(|failure| Failure {
            step: count(failure.step),
            transform: failure.transform,
            reason: failure.error.to_string(),
        }),
        run: engine.kept.add_run(&work.caller, run.outputs),
    })
}

// Reading a whole output

/// Input of a read.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadInput {
    /// Name of the run.
    run: u64,
    /// Step, counted from zero.
    step: u64,
    /// First byte.
    offset: u64,
    /// Number of bytes, at most 1 MiB.
    length: u64,
}

/// A range of an output.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ReadOutput {
    /// Size of the whole output.
    size: u64,
    /// The range. It is shorter than asked for at the end of the output.
    output: Untrusted<Bytes>,
}

pub(crate) struct Read(pub(crate) Arc<Engine>);

impl Command for Read {
    type Input = ReadInput;
    type Work = (Caller, ReadInput);
    type Output = ReadOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "transform.read",
            "Read a range of the output of an earlier run.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &ReadInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        if input.length > count(MAX_PIECE) {
            return Err(CommandError::before_send(
                ErrorCode::TooLarge,
                format!("At most {MAX_PIECE} bytes can be read at once."),
            ));
        }
        Ok((reading("Read an output."), (caller.clone(), *input)))
    }

    async fn run(
        &self,
        (caller, input): Self::Work,
        _: Context,
    ) -> Result<Outcome<ReadOutput>, CommandError> {
        let outputs = self.0.kept.run(&caller, input.run)?;
        let step = usize::try_from(input.step)
            .ok()
            .and_then(|step| outputs.get(step))
            .ok_or_else(|| {
                CommandError::before_send(ErrorCode::NotFound, "The run has no such step.")
            })?;
        let output = with_output(step, &caller, |shown| {
            let place = |at: u64| usize::try_from(at).unwrap_or(usize::MAX).min(shown.len());
            let range = place(input.offset)..place(input.offset.saturating_add(input.length));
            ReadOutput {
                size: count(shown.len()),
                output: Untrusted::new(shown.get(range).unwrap_or_default().into()),
            }
        });
        Ok(Outcome::new(output, "The range was read."))
    }
}

// Suggesting

/// Input of the suggestions.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SuggestInput {
    /// What to look at.
    input: Content,
}

/// Transforms that may fit.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SuggestOutput {
    /// Suggestions, best first.
    suggestions: Vec<SuggestionOutput>,
}

/// One suggestion.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SuggestionOutput {
    /// Name of the transform.
    transform: String,
    /// `low`, `medium` or `high`.
    confidence: String,
    /// What was noticed.
    reason: String,
}

pub(crate) struct Suggest;

impl Command for Suggest {
    type Input = SuggestInput;
    type Work = Vec<u8>;
    type Output = SuggestOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "transform.suggest",
            "Suggest transforms that can decode content.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .max_input(MAX_MESSAGE)
    }

    async fn prepare(
        &self,
        input: &SuggestInput,
        _: &Caller,
    ) -> Result<(Action, Vec<u8>), CommandError> {
        Ok((reading("Look for a known encoding."), input.input.read()?))
    }

    async fn run(
        &self,
        input: Vec<u8>,
        _: Context,
    ) -> Result<Outcome<SuggestOutput>, CommandError> {
        let suggestions: Vec<_> = blocking(move || Ok(suggest(&input)))
            .await?
            .into_iter()
            .map(|suggestion| SuggestionOutput {
                transform: suggestion.transform.to_owned(),
                confidence: json_name(suggestion.confidence),
                reason: suggestion.reason.to_owned(),
            })
            .collect();
        let summary = format!("Found {} suggestions.", suggestions.len());
        Ok(Outcome::new(SuggestOutput { suggestions }, summary))
    }
}
