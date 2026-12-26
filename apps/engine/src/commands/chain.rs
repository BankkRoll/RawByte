//! Saved transform chains.
//!
//! A version is written once. Saving again adds a version, so whoever uses an earlier one keeps
//! exactly what it was built with.

use std::collections::BTreeMap;

use rawbyte_core::{Timestamp, id::ChainId};
use rawbyte_transform::{Limits, ParamKind, Registry};

use super::{prelude::*, transform::Argument};

/// Longest name in characters.
const LONGEST_NAME: usize = 100;

/// One step of a saved chain. A key is never part of it.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedStep {
    /// Name of the transform.
    transform: String,
    /// Parameters by name.
    params: BTreeMap<String, Argument>,
    /// Whether the step runs. A step that is off is kept but skipped.
    on: bool,
}

// Listing

/// Every saved chain.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ListOutput {
    /// Chains, the one that was saved last first.
    chains: Vec<ChainOutput>,
}

/// A saved chain with its latest version.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ChainOutput {
    /// Identifier.
    id: ChainId,
    /// Name.
    name: String,
    /// The latest version.
    version: u64,
    /// When that version was saved.
    saved_at: Timestamp,
    /// Number of steps in it.
    steps: u64,
}

pub(crate) struct List(pub(crate) Arc<Engine>);

impl Command for List {
    type Input = NoInput;
    type Work = Caller;
    type Output = ListOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "chain.list",
            "List the saved transform chains.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        _: &NoInput,
        caller: &Caller,
    ) -> Result<(Action, Caller), CommandError> {
        Ok((reading("List the saved chains."), caller.clone()))
    }

    async fn run(&self, caller: Caller, _: Context) -> Result<Outcome<ListOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let found = open
            .storage
            .read(rawbyte_store::Reader::chains)
            .await
            .map_err(|error| self.0.failed("the chains cannot be listed", &error))?;
        let summary = format!("Found {} chains.", found.len());
        let chains = found
            .into_iter()
            .map(|chain| ChainOutput {
                id: chain.id,
                name: chain.name,
                version: chain.latest.version,
                saved_at: chain.latest.saved,
                steps: chain.latest.steps,
            })
            .collect();
        Ok(Outcome::new(ListOutput { chains }, summary))
    }
}

// Versions

/// Names a chain.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct VersionsInput {
    /// The chain.
    id: ChainId,
}

/// Versions of a chain.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct VersionsOutput {
    /// Versions, the latest first.
    versions: Vec<VersionOutput>,
}

/// One version.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct VersionOutput {
    /// Number, counted from one.
    version: u64,
    /// When it was saved.
    saved_at: Timestamp,
    /// Number of steps in it.
    steps: u64,
}

pub(crate) struct Versions(pub(crate) Arc<Engine>);

impl Command for Versions {
    type Input = VersionsInput;
    type Work = (Caller, ChainId);
    type Output = VersionsOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "chain.versions",
            "List the versions of a saved transform chain.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &VersionsInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        Ok((
            reading("List the versions of a saved chain."),
            (caller.clone(), input.id),
        ))
    }

    async fn run(
        &self,
        (caller, id): Self::Work,
        _: Context,
    ) -> Result<Outcome<VersionsOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let found = open
            .storage
            .read(move |reader| reader.chain_versions(id))
            .await
            .map_err(|error| self.0.failed("the versions cannot be listed", &error))?;
        let summary = format!("Found {} versions.", found.len());
        let versions = found
            .into_iter()
            .map(|version| VersionOutput {
                version: version.version,
                saved_at: version.saved,
                steps: version.steps,
            })
            .collect();
        Ok(Outcome::new(VersionsOutput { versions }, summary))
    }
}

// Reading one

/// Names one version.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GetInput {
    /// The chain.
    id: ChainId,
    /// The version.
    version: u64,
}

/// One version with its steps.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct GetOutput {
    /// The chain.
    id: ChainId,
    /// Name that was given with this version.
    name: String,
    /// The version.
    version: u64,
    /// Steps in order. A transform may be missing in this release.
    steps: Vec<SavedStep>,
}

pub(crate) struct Get(pub(crate) Arc<Engine>);

impl Command for Get {
    type Input = GetInput;
    type Work = (Caller, ChainId, u64);
    type Output = GetOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "chain.get",
            "Read one version of a saved transform chain.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &GetInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        Ok((
            reading("Read a saved chain."),
            (caller.clone(), input.id, input.version),
        ))
    }

    async fn run(
        &self,
        (caller, id, version): Self::Work,
        _: Context,
    ) -> Result<Outcome<GetOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let found = open
            .storage
            .read(move |reader| reader.chain_version(id, version))
            .await
            .map_err(|error| self.0.failed("the chain cannot be read", &error))?;
        // A project can come from somewhere else, so its content is not trusted to be well formed.
        let steps = serde_json::from_str(&found.steps).map_err(|_| {
            CommandError::before_send(ErrorCode::Internal, "The saved chain is damaged.")
        })?;
        let output = GetOutput {
            id,
            name: found.name,
            version,
            steps,
        };
        Ok(Outcome::new(output, "The chain was read."))
    }
}

// Saving

/// Input of a save.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveInput {
    /// The chain that gets another version. Left out for a new chain.
    #[serde(default)]
    id: Option<ChainId>,
    /// Name, 1 to 100 characters.
    name: String,
    /// The latest version when the change began. Left out for a new chain.
    #[serde(default)]
    after: Option<u64>,
    /// Steps in order.
    steps: Vec<SavedStep>,
}

/// What was saved.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SaveOutput {
    /// The chain.
    id: ChainId,
    /// The new version.
    version: u64,
}

pub(crate) struct SaveWork {
    caller: Caller,
    id: Option<ChainId>,
    after: Option<u64>,
    name: String,
    count: u64,
    steps: String,
}

pub(crate) struct Save {
    engine: Arc<Engine>,
    registry: Registry,
}

impl Save {
    pub(crate) fn new(engine: Arc<Engine>) -> Self {
        Self {
            engine,
            registry: Registry::standard(),
        }
    }

    /// Checks a step and writes out the defaults, so that a later release with other defaults
    /// does not change what the chain does.
    fn complete(&self, number: usize, step: &SavedStep) -> Result<SavedStep, CommandError> {
        let number = number.saturating_add(1);
        // SECURITY: without its definition nobody can tell which parameter is a key.
        let transform = self.registry.get(&step.transform).ok_or_else(|| {
            invalid(format!(
                "Step {number}: this release has no such transform."
            ))
        })?;
        let definition = transform.definition();
        let mut given = step.params.clone();
        let mut params = BTreeMap::new();
        for param in &definition.params {
            let name = param.name.to_string();
            let value = given.remove(&name);
            if param.kind == ParamKind::Key {
                if value.is_some() {
                    return Err(invalid(format!(
                        "Step {number}: `{name}` is a key, and a saved chain never holds a key."
                    )));
                }
                continue;
            }
            let default = || param.default.as_ref().and_then(Argument::from_default);
            if let Some(value) = value.or_else(default) {
                params.insert(name, value);
            }
        }
        if !given.is_empty() {
            return Err(invalid(format!(
                "Step {number}: `{}` has no parameter of this name.",
                definition.name
            )));
        }
        Ok(SavedStep {
            transform: definition.name.to_string(),
            params,
            on: step.on,
        })
    }
}

/// Checks a name that a list shows as plain text.
pub(super) fn check_name(name: &str) -> Result<(), CommandError> {
    let length = name.chars().count();
    if (1..=LONGEST_NAME).contains(&length)
        && !name.chars().any(char::is_control)
        && !name.trim().is_empty()
    {
        Ok(())
    } else {
        Err(invalid(format!(
            "A name has 1 to {LONGEST_NAME} characters and no control characters."
        )))
    }
}

impl Command for Save {
    type Input = SaveInput;
    type Work = SaveWork;
    type Output = SaveOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "chain.save",
            "Save a transform chain, or a new version of one.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo("A saved version stays, because something may already use it.")
    }

    async fn prepare(
        &self,
        input: &SaveInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        check_name(&input.name)?;
        let most = Limits::default().max_steps;
        if input.steps.is_empty() || input.steps.len() > most {
            return Err(invalid(format!("A chain has 1 to {most} steps.")));
        }
        let steps = input
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| self.complete(index, step))
            .collect::<Result<Vec<_>, _>>()?;
        let text = serde_json::to_string(&steps).map_err(|_| {
            CommandError::before_send(ErrorCode::Internal, "The chain cannot be written.")
        })?;
        let preview = Preview::with_numbers("Save a chain with {} steps.", &[count(steps.len())])
            .detail("Name", input.name.clone());
        let work = SaveWork {
            caller: caller.clone(),
            id: input.id,
            after: input.after,
            name: input.name.clone(),
            count: count(steps.len()),
            steps: text,
        };
        Ok((Action::new(Effect::ChangeLocal, preview), work))
    }

    async fn run(&self, work: SaveWork, _: Context) -> Result<Outcome<SaveOutput>, CommandError> {
        let open = self.engine.project(&work.caller)?;
        let (id, version) = open
            .storage
            .write(move |project, _| {
                project.save_chain(
                    work.id,
                    work.after,
                    &work.name,
                    &work.steps,
                    work.count,
                    work.caller.actor(),
                )
            })
            .await
            .map_err(|error| self.engine.failed("the chain cannot be saved", &error))?;
        Ok(Outcome::new(
            SaveOutput { id, version },
            "The chain was saved.",
        ))
    }
}
