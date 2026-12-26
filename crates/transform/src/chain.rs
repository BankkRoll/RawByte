//! Ordered lists of transforms.

use std::{collections::BTreeMap, fmt, sync::Arc};

use rawbyte_core::{CommandError, ErrorCode};
use rawbyte_secrets::Label;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroizing;

use crate::{
    Access, ArgValue, Args, Budget, Limits, LookupError, Origin, ParamKind, Path, Registry, Shown,
    Sink, Source, Transform, TransformError, Value,
    args::{self, Bound},
};

/// Version of the saved form. It changes when an old chain would be read differently.
const VERSION: u32 = 1;

/// One step as a person writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepSpec {
    /// Name or alias of the transform.
    pub transform: String,
    /// Parameters by name. Those left out get their default value.
    #[serde(default)]
    pub params: BTreeMap<String, ArgValue>,
}

impl StepSpec {
    /// A step that uses only default parameters.
    pub fn new(transform: impl Into<String>) -> Self {
        Self {
            transform: transform.into(),
            params: BTreeMap::new(),
        }
    }

    /// Sets a parameter.
    #[must_use]
    pub fn with(mut self, name: impl Into<String>, value: impl Into<ArgValue>) -> Self {
        self.params.insert(name.into(), value.into());
        self
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    steps: Vec<StepSpec>,
}

/// A chain cannot be built.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ChainError {
    /// There are too many steps.
    #[error("a chain has at most {limit} steps")]
    TooManySteps {
        /// Largest allowed number.
        limit: usize,
    },
    /// No transform has this name. It may belong to a pack that is not installed.
    #[error("step {}: no transform is named `{name}`", .step.saturating_add(1))]
    UnknownTransform {
        /// Step, counted from zero.
        step: usize,
        /// The name that was not found.
        name: String,
    },
    /// The transform has no such parameter.
    #[error("step {}: `{transform}` has no parameter `{name}`", .step.saturating_add(1))]
    UnknownParam {
        /// Step, counted from zero.
        step: usize,
        /// Transform name.
        transform: String,
        /// The name that was not found.
        name: String,
    },
    /// A required parameter is missing.
    #[error("step {}: `{transform}` needs the parameter `{name}`", .step.saturating_add(1))]
    MissingParam {
        /// Step, counted from zero.
        step: usize,
        /// Transform name.
        transform: String,
        /// The missing parameter.
        name: String,
    },
    /// A parameter value cannot be used.
    #[error("step {}: `{transform}`: {error}", .step.saturating_add(1))]
    InvalidParam {
        /// Step, counted from zero.
        step: usize,
        /// Transform name.
        transform: String,
        /// What is wrong.
        error: TransformError,
    },
    /// The saved form is damaged.
    #[error("the saved chain cannot be read (line {line}, column {column})")]
    Unreadable {
        /// Line of the problem.
        line: usize,
        /// Column of the problem.
        column: usize,
    },
    /// The saved form comes from a newer release.
    #[error("the saved chain has version {found}, and this release reads version {VERSION}")]
    Version {
        /// Version in the saved form.
        found: u32,
    },
}

impl From<ChainError> for CommandError {
    fn from(error: ChainError) -> Self {
        let code = match &error {
            ChainError::TooManySteps { .. } => ErrorCode::TooLarge,
            _ => ErrorCode::InvalidInput,
        };
        Self::before_send(code, error.to_string())
    }
}

#[derive(Clone)]
struct Step {
    transform: Arc<dyn Transform>,
    /// One value per parameter, in the order of the definition.
    values: Vec<ArgValue>,
}

/// A checked list of transforms, applied from first to last.
#[derive(Clone, Default)]
pub struct Chain {
    steps: Vec<Step>,
}

impl fmt::Debug for Chain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.specs()).finish()
    }
}

impl PartialEq for Chain {
    fn eq(&self, other: &Self) -> bool {
        self.specs().eq(other.specs())
    }
}

impl Chain {
    /// Checks every name and parameter.
    ///
    /// # Example
    ///
    /// ```
    /// use rawbyte_transform::{Chain, Limits, Registry, StepSpec};
    ///
    /// let steps = [StepSpec::new("url"), StepSpec::new("base64")];
    /// let chain = Chain::new(steps, &Registry::standard(), &Limits::default())?;
    /// assert_eq!(chain.len(), 2);
    /// # Ok::<(), rawbyte_transform::ChainError>(())
    /// ```
    pub fn new(
        steps: impl IntoIterator<Item = StepSpec>,
        registry: &Registry,
        limits: &Limits,
    ) -> Result<Self, ChainError> {
        let mut checked = Vec::new();
        for (index, spec) in steps.into_iter().enumerate() {
            if index >= limits.max_steps {
                return Err(ChainError::TooManySteps {
                    limit: limits.max_steps,
                });
            }
            checked.push(Step::new(index, spec, registry)?);
        }
        Ok(Self { steps: checked })
    }

    /// Number of steps.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// Whether the chain changes nothing.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// The steps with full names and every parameter written out.
    pub fn specs(&self) -> impl Iterator<Item = StepSpec> {
        self.steps.iter().map(Step::spec)
    }

    /// Variables used by parameters.
    pub fn variables(&self) -> impl Iterator<Item = &Path> {
        self.steps
            .iter()
            .flat_map(|step| &step.values)
            .filter_map(|value| match value {
                ArgValue::Variable(path) => Some(path),
                _ => None,
            })
    }

    /// Saves the chain.
    ///
    /// Default parameters are written out, so a later release with other defaults still runs the
    /// chain as it was saved. Keys are saved as variable names only.
    pub fn to_json(&self) -> String {
        let saved = Saved {
            version: VERSION,
            steps: self.specs().collect(),
        };
        // Strings, numbers and maps with string keys always serialize.
        serde_json::to_string(&saved).unwrap_or_default()
    }

    /// Reads a saved chain and checks it like [`Chain::new`].
    pub fn from_json(
        json: &[u8],
        registry: &Registry,
        limits: &Limits,
    ) -> Result<Self, ChainError> {
        #[derive(Deserialize)]
        struct OnlyVersion {
            version: u32,
        }
        let unreadable = |error: serde_json::Error| ChainError::Unreadable {
            line: error.line(),
            column: error.column(),
        };
        // The version is read on its own first, because a newer form may have unknown fields.
        let OnlyVersion { version } = serde_json::from_slice(json).map_err(unreadable)?;
        if version != VERSION {
            return Err(ChainError::Version { found: version });
        }
        let saved: Saved = serde_json::from_slice(json).map_err(unreadable)?;
        Self::new(saved.steps, registry, limits)
    }

    /// Looks up the variables that parameters use.
    pub fn bind<'s>(&self, source: &'s dyn Source) -> Result<BoundChain<'s>, BindError> {
        let mut steps = Vec::with_capacity(self.steps.len());
        for (index, step) in self.steps.iter().enumerate() {
            let params = &step.transform.definition().params;
            let mut values = Vec::with_capacity(step.values.len());
            for (param, value) in params.iter().zip(&step.values) {
                values.push(match value {
                    ArgValue::Variable(path) => {
                        let fail = |cause| BindError {
                            step: index,
                            path: path.clone(),
                            cause,
                        };
                        let found = source
                            .find(path)
                            .map_err(|error| fail(BindCause::Lookup(error)))?
                            .ok_or_else(|| fail(BindCause::Missing))?;
                        if param.kind == ParamKind::Key && found.label().is_none() {
                            return Err(fail(BindCause::NotSecret));
                        }
                        BoundValue::Looked(found)
                    }
                    fixed => BoundValue::Fixed(fixed.clone()),
                });
            }
            steps.push(BoundStep {
                transform: Arc::clone(&step.transform),
                values,
            });
        }
        Ok(BoundChain { steps })
    }

    /// Runs every step and keeps every output, for the Decoder.
    ///
    /// `source` provides the variables that parameters use.
    pub fn run(
        &self,
        input: &Value<'_>,
        source: &dyn Source,
        budget: Budget<'_>,
        access: Access<'_>,
    ) -> Result<ChainRun, BindError> {
        Ok(self.bind(source)?.run(input, budget, access))
    }
}

impl Step {
    fn new(index: usize, spec: StepSpec, registry: &Registry) -> Result<Self, ChainError> {
        let StepSpec {
            transform: name,
            mut params,
        } = spec;
        let Some(transform) = registry.get(&name) else {
            return Err(ChainError::UnknownTransform { step: index, name });
        };
        let definition = transform.definition();
        let mut values = Vec::with_capacity(definition.params.len());
        for param in &definition.params {
            let value = params
                .remove(param.name.as_ref())
                .or_else(|| param.default.clone())
                .ok_or_else(|| ChainError::MissingParam {
                    step: index,
                    transform: definition.name.to_string(),
                    name: param.name.to_string(),
                })?;
            args::check(param, &value).map_err(|error| ChainError::InvalidParam {
                step: index,
                transform: definition.name.to_string(),
                error,
            })?;
            values.push(value);
        }
        if let Some((unknown, _)) = params.pop_first() {
            return Err(ChainError::UnknownParam {
                step: index,
                transform: definition.name.to_string(),
                name: unknown,
            });
        }
        Ok(Self {
            transform: Arc::clone(transform),
            values,
        })
    }

    fn spec(&self) -> StepSpec {
        let definition = self.transform.definition();
        StepSpec {
            transform: definition.name.to_string(),
            params: definition
                .params
                .iter()
                .zip(&self.values)
                .map(|(param, value)| (param.name.to_string(), value.clone()))
                .collect(),
        }
    }
}

/// A variable used by a parameter has no usable value.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("step {}: variable `{path}` {cause}", .step.saturating_add(1))]
pub struct BindError {
    /// Step, counted from zero.
    pub step: usize,
    /// The variable.
    pub path: Path,
    /// What is wrong with it.
    pub cause: BindCause,
}

/// What is wrong with a variable used by a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum BindCause {
    /// No source has it.
    #[error("is missing")]
    Missing,
    /// A source refused it.
    #[error("cannot be used: {0}")]
    Lookup(LookupError),
    /// A key parameter names a value that is not a secret.
    #[error("is used as a key and must be stored as a secret")]
    NotSecret,
}

impl From<BindError> for CommandError {
    fn from(error: BindError) -> Self {
        Self::before_send(ErrorCode::InvalidInput, error.to_string())
    }
}

#[derive(Clone)]
enum BoundValue<'s> {
    Fixed(ArgValue),
    Looked(Value<'s>),
}

#[derive(Clone)]
struct BoundStep<'s> {
    transform: Arc<dyn Transform>,
    values: Vec<BoundValue<'s>>,
}

impl BoundStep<'_> {
    fn apply(
        &self,
        input: &[u8],
        budget: Budget<'_>,
        access: Access<'_>,
    ) -> Result<Zeroizing<Vec<u8>>, TransformError> {
        budget.check_cancelled()?;
        let limits = budget.limits();
        if input.len() > limits.max_input {
            return Err(TransformError::InputTooLarge {
                limit: limits.max_input,
            });
        }
        let values = self
            .values
            .iter()
            .map(|value| match value {
                BoundValue::Fixed(ArgValue::Integer(value)) => Bound::Integer(*value),
                BoundValue::Fixed(ArgValue::Switch(value)) => Bound::Switch(*value),
                BoundValue::Fixed(ArgValue::Text(bytes)) => {
                    Bound::Bytes(Zeroizing::new(bytes.clone()))
                }
                // `Chain::bind` replaces every variable, so this only keeps the match complete.
                BoundValue::Fixed(ArgValue::Variable(_)) => Bound::Bytes(Zeroizing::default()),
                BoundValue::Looked(value) => {
                    Bound::Bytes(value.read(access, |bytes| Zeroizing::new(bytes.to_vec())))
                }
            })
            .collect();
        let mut sink = Sink::new(budget);
        let args = Args::new(&self.transform.definition().params, values);
        self.transform.apply(&args, input, &mut sink)?;
        budget.check_cancelled()?;
        Ok(sink.into_bytes())
    }

    fn looked_up(&self) -> impl Iterator<Item = &Value<'_>> {
        self.values.iter().filter_map(|value| match value {
            BoundValue::Looked(value) => Some(value),
            BoundValue::Fixed(_) => None,
        })
    }
}

/// A chain whose variables have been looked up. No secret has been read yet.
#[derive(Clone)]
pub struct BoundChain<'s> {
    steps: Vec<BoundStep<'s>>,
}

/// A step failed. Later steps did not run.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("step {} (`{transform}`): {error}", .step.saturating_add(1))]
pub struct StepFailure {
    /// Step, counted from zero.
    pub step: usize,
    /// Transform name.
    pub transform: String,
    /// What went wrong.
    pub error: TransformError,
}

impl From<StepFailure> for CommandError {
    fn from(failure: StepFailure) -> Self {
        Self::before_send(failure.error.code(), failure.to_string())
    }
}

/// Everything a chain produced.
#[derive(Debug)]
pub struct ChainRun {
    /// Output of each step that finished, in order.
    pub outputs: Vec<StepOutput>,
    /// The step that failed, if any. Its index equals the number of outputs.
    pub failure: Option<StepFailure>,
}

/// Output of one step.
///
/// SECURITY: an output that a secret flowed into, as input or as a key, is hidden. That includes
/// hashes and signatures, because a weak secret can be guessed from them offline.
pub struct StepOutput {
    transform: String,
    bytes: Zeroizing<Vec<u8>>,
    labels: Vec<Label>,
    from_target: bool,
}

impl StepOutput {
    /// Name of the transform.
    pub fn transform(&self) -> &str {
        &self.transform
    }

    /// Number of bytes. Unlike the output itself, it is not hidden.
    pub fn size(&self) -> usize {
        self.bytes.len()
    }

    /// The output, unless a secret flowed into it.
    pub fn visible(&self) -> Option<&[u8]> {
        self.labels.is_empty().then_some(self.bytes.as_slice())
    }

    /// The output with labels in place of anything that a secret flowed into.
    pub fn shown(&self) -> Shown {
        let mut shown = Shown::default();
        if !self.labels.is_empty() {
            shown.push_labels(&self.labels);
        } else if self.from_target {
            shown.push(Origin::Target, &self.bytes);
        } else {
            shown.push(Origin::Variable, &self.bytes);
        }
        shown
    }

    /// Gives the real output to `use_output` after recording a read of every secret in it.
    pub fn reveal<R>(&self, access: Access<'_>, use_output: impl FnOnce(&[u8]) -> R) -> R {
        for label in &self.labels {
            access.log.record(label, access.reason);
        }
        use_output(&self.bytes)
    }
}

impl fmt::Debug for StepOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StepOutput")
            .field("transform", &self.transform)
            .field("shown", &self.shown())
            .finish_non_exhaustive()
    }
}

impl BoundChain<'_> {
    pub(crate) fn labels(&self) -> impl Iterator<Item = &Label> {
        self.steps
            .iter()
            .flat_map(BoundStep::looked_up)
            .filter_map(Value::label)
    }

    pub(crate) fn uses_target(&self) -> bool {
        self.steps
            .iter()
            .flat_map(BoundStep::looked_up)
            .any(Value::is_target)
    }

    /// Runs every step and keeps every output.
    pub fn run(&self, input: &Value<'_>, budget: Budget<'_>, access: Access<'_>) -> ChainRun {
        let mut run = ChainRun {
            outputs: Vec::with_capacity(self.steps.len()),
            failure: None,
        };
        let mut labels: Vec<Label> = input.label().cloned().into_iter().collect();
        let mut from_target = input.is_target();
        let mut left = budget.limits().max_total;
        for (index, step) in self.steps.iter().enumerate() {
            for value in step.looked_up() {
                from_target |= value.is_target();
                add_label(&mut labels, value.label());
            }
            let step_budget = budget.with_max_output(left);
            let result = match run.outputs.last() {
                Some(previous) => step.apply(&previous.bytes, step_budget, access),
                None => input.read(access, |bytes| step.apply(bytes, step_budget, access)),
            };
            let transform = step.transform.definition().name.to_string();
            match result {
                Ok(bytes) => {
                    left = left.saturating_sub(bytes.len());
                    run.outputs.push(StepOutput {
                        transform,
                        bytes,
                        labels: labels.clone(),
                        from_target,
                    });
                }
                Err(error) => {
                    run.failure = Some(StepFailure {
                        step: index,
                        transform,
                        error: if labels.is_empty() {
                            error
                        } else {
                            error.without_position()
                        },
                    });
                    break;
                }
            }
        }
        run
    }

    /// Runs every step and keeps only the last output.
    pub(crate) fn finish(
        &self,
        input: &Value<'_>,
        budget: Budget<'_>,
        access: Access<'_>,
    ) -> Result<Zeroizing<Vec<u8>>, StepFailure> {
        let mut current = input.read(access, |bytes| Zeroizing::new(bytes.to_vec()));
        let sealed = input.label().is_some() || self.labels().next().is_some();
        for (index, step) in self.steps.iter().enumerate() {
            current = step
                .apply(&current, budget, access)
                .map_err(|error| StepFailure {
                    step: index,
                    transform: step.transform.definition().name.to_string(),
                    error: if sealed {
                        error.without_position()
                    } else {
                        error
                    },
                })?;
        }
        Ok(current)
    }
}

pub(crate) fn add_label(labels: &mut Vec<Label>, label: Option<&Label>) {
    if let Some(label) = label
        && !labels.contains(label)
    {
        labels.push(label.clone());
    }
}
