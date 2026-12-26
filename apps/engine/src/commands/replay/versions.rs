//! What was sent before.

use rawbyte_core::id::{ReplayBranchId, ReplayTabId, ReplayVersionId};

use super::prelude::*;
use crate::{commands::chain::check_name, replay::draft::Draft};

/// Versions of one page.
const PAGE: u32 = 500;

/// Input of a list of versions.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct VersionsInput {
    /// The request.
    tab: ReplayTabId,
    /// Where the last page ended.
    #[serde(default)]
    cursor: Option<String>,
}

/// One page of versions.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct VersionsOutput {
    /// Versions in the order of sending.
    versions: Vec<ReplayVersionOutput>,
    /// Every branch of the request.
    branches: Vec<BranchOutput>,
}

pub(crate) struct List(pub(crate) Arc<Engine>);

impl Command for List {
    type Input = VersionsInput;
    type Work = (Caller, ReplayTabId, u64);
    type Output = VersionsOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.versions",
            "List what was sent for a request of Replay.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &VersionsInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let after = input
            .cursor
            .as_deref()
            .map_or(Ok(0), str::parse)
            .map_err(|_| invalid("The page marker does not belong to this list."))?;
        Ok((
            reading("List the versions of a request."),
            (caller.clone(), input.tab, after),
        ))
    }

    async fn run(
        &self,
        (caller, tab, after): Self::Work,
        _: Context,
    ) -> Result<Outcome<VersionsOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let (found, branches) = open
            .storage
            .read(move |reader| {
                let versions = reader.replay_versions(tab, after, PAGE.saturating_add(1))?;
                Ok((versions, reader.replay_branches(tab)?))
            })
            .await
            .map_err(|error| self.0.failed("the versions cannot be listed", &error))?;
        let page = usize::try_from(PAGE).unwrap_or(usize::MAX);
        let has_more = found.len() > page;
        let versions: Vec<_> = found
            .into_iter()
            .take(page)
            .map(ReplayVersionOutput::read)
            .collect();
        let last = versions.last().map(|version| version.number);
        let summary = format!("Found {} versions on this page.", versions.len());
        let branches = branches.into_iter().map(Into::into).collect();
        let outcome = Outcome::new(VersionsOutput { versions, branches }, summary);
        Ok(match last.filter(|_| has_more) {
            Some(number) => outcome.next_cursor(number.to_string()),
            None => outcome,
        })
    }
}

/// Names a version.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct VersionInput {
    /// The version.
    id: ReplayVersionId,
}

/// What was written for a version.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct VersionDraftOutput {
    /// The draft, with its variables as variables.
    draft: Untrusted<Draft>,
}

pub(crate) struct Get(pub(crate) Arc<Engine>);

impl Command for Get {
    type Input = VersionInput;
    type Work = (Caller, ReplayVersionId);
    type Output = VersionDraftOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.version_get",
            "Read what was written for a version of a request.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &VersionInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        Ok((
            reading("Read a version of a request."),
            (caller.clone(), input.id),
        ))
    }

    async fn run(
        &self,
        (caller, id): Self::Work,
        _: Context,
    ) -> Result<Outcome<VersionDraftOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let text = open
            .storage
            .read(move |reader| reader.replay_version_draft(id))
            .await
            .map_err(|error| self.0.failed("the version cannot be read", &error))?;
        let draft = Untrusted::new(Draft::read(&text)?);
        Ok(Outcome::new(
            VersionDraftOutput { draft },
            "The version was read.",
        ))
    }
}

/// A name for a version.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NameVersionInput {
    /// The version.
    id: ReplayVersionId,
    /// Name of 1 to 100 characters, or null for none.
    name: Option<String>,
}

/// One version.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct OneVersionOutput {
    /// The version.
    version: ReplayVersionOutput,
}

pub(crate) struct Name(pub(crate) Arc<Engine>);

impl Command for Name {
    type Input = NameVersionInput;
    type Work = (Caller, ReplayVersionId, Option<String>);
    type Output = OneVersionOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.version_name",
            "Name a version of a request.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo(NOT_DELETED)
    }

    async fn prepare(
        &self,
        input: &NameVersionInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        if let Some(name) = &input.name {
            check_name(name)?;
        }
        let action = changing("Name a version of a request.");
        Ok((action, (caller.clone(), input.id, input.name.clone())))
    }

    async fn run(
        &self,
        (caller, id, name): Self::Work,
        _: Context,
    ) -> Result<Outcome<OneVersionOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let version = open
            .storage
            .write(move |project, reader| {
                project.name_replay_version(id, name.as_deref(), caller.actor())?;
                reader.replay_version(id)
            })
            .await
            .map_err(|error| self.0.failed("the version cannot be named", &error))?;
        let version = ReplayVersionOutput::read(version);
        Ok(Outcome::new(
            OneVersionOutput { version },
            "The version was named.",
        ))
    }
}

/// A name for a branch.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NameBranchInput {
    /// The branch.
    id: ReplayBranchId,
    /// Name of 1 to 100 characters. No other branch of the request may have it.
    name: String,
}

/// One branch.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct OneBranchOutput {
    /// The branch.
    branch: BranchOutput,
}

pub(crate) struct NameBranch(pub(crate) Arc<Engine>);

impl Command for NameBranch {
    type Input = NameBranchInput;
    type Work = (Caller, ReplayBranchId, String);
    type Output = OneBranchOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.branch_name",
            "Name a branch of versions.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo(NOT_DELETED)
    }

    async fn prepare(
        &self,
        input: &NameBranchInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        check_name(&input.name)?;
        let action = changing("Name a branch of versions.");
        Ok((action, (caller.clone(), input.id, input.name.clone())))
    }

    async fn run(
        &self,
        (caller, id, name): Self::Work,
        _: Context,
    ) -> Result<Outcome<OneBranchOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let branch = open
            .storage
            .write(move |project, reader| {
                project.name_replay_branch(id, &name, caller.actor())?;
                reader.replay_branch(id)
            })
            .await
            .map_err(|error| self.0.failed("the branch cannot be named", &error))?;
        let branch = branch.into();
        Ok(Outcome::new(
            OneBranchOutput { branch },
            "The branch was named.",
        ))
    }
}
