//! Encoding, decoding, hashing and the other transforms.

use std::collections::BTreeMap;

use data_encoding::BASE64;
use rawbyte_core::Untrusted;
use rawbyte_secrets::{AccessLog, AccessReason, Label};
use rawbyte_transform::{
    Access, ArgValue, Budget, Chain, Generated, Limits, ParamKind, Registry, Scopes, StepSpec,
    Value, suggest,
};

use super::{prelude::*, shapes::Bytes};
use crate::engine::blocking;

const MAX_INPUT: usize = 1024 * 1024;
/// Base64 and JSON make the message larger than the bytes in it.
const MAX_MESSAGE: usize = 2 * MAX_INPUT;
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
        if bytes.len() > MAX_INPUT {
            return Err(CommandError::before_send(
                ErrorCode::TooLarge,
                format!("The content is larger than {MAX_INPUT} bytes."),
            ));
        }
        Ok(bytes)
    }
}

// Listing

/// Every transform.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ListOutput {
    /// Transforms in order of name.
    transforms: Vec<TransformOutput>,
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
                        summary: param.summary.to_string(),
                    }
                })
                .collect(),
            inverse: definition.inverse.as_ref().map(ToString::to_string),
            lossy: definition.lossy,
            legacy: definition.legacy.as_ref().map(ToString::to_string),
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
        Ok(Outcome::new(ListOutput { transforms }, summary))
    }
}

// Running

/// Value of a parameter.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub(crate) enum Argument {
    /// A whole number.
    Integer(i64),
    /// On or off.
    Switch(bool),
    /// Text.
    Text(String),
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

/// Input of a run.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunInput {
    /// What to start with.
    input: Content,
    /// Steps in order. Each works on the output of the one before.
    steps: Vec<StepInput>,
}

/// Outputs of a run.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct RunOutput {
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

/// No step can read a secret, because no source holds one.
struct NoSecrets;

impl AccessLog for NoSecrets {
    fn record(&self, _: &Label, _: AccessReason) {}
}

pub(crate) struct Run(Registry);

impl Default for Run {
    fn default() -> Self {
        Self(Registry::standard())
    }
}

impl Command for Run {
    type Input = RunInput;
    type Work = (Vec<u8>, Chain);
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
        _: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let bytes = input.input.read()?;
        let steps = input.steps.iter().cloned().map(|step| {
            step.params
                .into_iter()
                .fold(StepSpec::new(step.transform), |spec, (name, value)| {
                    spec.with(name, value)
                })
        });
        let chain = Chain::new(steps, &self.0, &Limits::default())?;
        if chain.variables().next().is_some() {
            return Err(invalid("Variables and stored keys are not available yet."));
        }
        Ok((
            reading("Transform content on this computer."),
            (bytes, chain),
        ))
    }

    async fn run(
        &self,
        (input, chain): Self::Work,
        context: Context,
    ) -> Result<Outcome<RunOutput>, CommandError> {
        let cancel = context.cancel_token();
        let output = blocking(move || run_chain(&input, &chain, &|| cancel.is_cancelled())).await?;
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
    content: &[u8],
    chain: &Chain,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<RunOutput, CommandError> {
    let generated = Generated::at(rawbyte_core::Timestamp::now());
    let source = Scopes {
        generated: Some(&generated),
        ..Scopes::default()
    };
    let run = chain.run(
        &Value::text(content),
        &source,
        Budget::new(Limits::default()).cancelled_by(is_cancelled),
        Access {
            reason: AccessReason::Transform,
            log: &NoSecrets,
        },
    )?;
    let last = run.outputs.len().saturating_sub(1);
    let steps = run
        .outputs
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let shown = step.shown().to_bytes();
            let most = if index == last { SHOWN } else { SHOWN_BEFORE };
            let mut end = most.min(shown.len());
            // Cutting inside a character would turn readable text into Base64.
            if let Ok(text) = std::str::from_utf8(&shown) {
                end = text.floor_char_boundary(end);
            }
            StepOutput {
                transform: step.transform().to_owned(),
                size: count(shown.len()),
                cut: end < shown.len(),
                output: Untrusted::new(shown.get(..end).unwrap_or_default().into()),
            }
        })
        .collect();
    Ok(RunOutput {
        steps,
        failure: run.failure.map(|failure| Failure {
            step: count(failure.step),
            transform: failure.transform,
            reason: failure.error.to_string(),
        }),
    })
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
