//! Running commands.

use rawbyte_commands::job::{JobHandle, JobState};
use rawbyte_core::id::{ApprovalId, RunId};

use super::prelude::*;

/// Commands that run now.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ListOutput {
    /// Jobs, oldest first.
    jobs: Vec<Job>,
}

/// One running command.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Job {
    /// Identifier.
    id: RunId,
    /// Command name.
    command: String,
    /// What it is doing.
    state: JobPhase,
    /// The question that a person has to answer first.
    approval: Option<ApprovalId>,
    /// Name of the current step.
    stage: Option<String>,
    /// Finished units.
    done: Option<u64>,
    /// All units, when known.
    total: Option<u64>,
}

/// What a job is doing.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum JobPhase {
    /// Working out what would happen.
    Preparing,
    /// A person has to answer.
    WaitingForPerson,
    /// Doing the work.
    Running,
    /// Done.
    Finished,
}

impl From<&JobHandle> for Job {
    fn from(job: &JobHandle) -> Self {
        let (state, approval) = match job.state() {
            JobState::Preparing => (JobPhase::Preparing, None),
            JobState::WaitingForPerson(id) => (JobPhase::WaitingForPerson, Some(id)),
            JobState::Running => (JobPhase::Running, None),
            JobState::Finished(_) => (JobPhase::Finished, None),
        };
        let progress = job.latest_progress();
        Self {
            id: job.id(),
            command: job.command().to_owned(),
            state,
            approval,
            stage: progress.map(|progress| progress.stage.to_owned()),
            done: progress.map(|progress| progress.done),
            total: progress.and_then(|progress| progress.total),
        }
    }
}

pub(crate) struct List(pub(crate) Arc<Engine>);

impl Command for List {
    type Input = NoInput;
    type Work = ();
    type Output = ListOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "job.list",
            "List running commands.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("job_status")
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("List the running commands."), ()))
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<ListOutput>, CommandError> {
        let jobs: Vec<_> = self
            .0
            .shared
            .jobs
            .active(context.caller())
            .iter()
            .filter(|job| job.id() != context.job())
            .map(Job::from)
            .collect();
        let summary = format!("{} commands are running.", jobs.len());
        Ok(Outcome::new(ListOutput { jobs }, summary))
    }
}

/// Input of stopping a job.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CancelInput {
    /// The job.
    id: RunId,
}

/// Result of stopping a job.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct CancelOutput {
    /// The job.
    id: RunId,
}

pub(crate) struct Cancel(pub(crate) Arc<Engine>);

impl Command for Cancel {
    type Input = CancelInput;
    type Work = RunId;
    type Output = CancelOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "job.cancel",
            "Stop a running command.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .tool("job_control")
        .cannot_undo("Start the command again instead.")
    }

    async fn prepare(
        &self,
        input: &CancelInput,
        caller: &Caller,
    ) -> Result<(Action, RunId), CommandError> {
        // A job that does not exist is only reported when the command runs, because it can also
        // end between the two.
        let job = self.0.shared.jobs.find(caller, input.id);
        // A caller finds only its own jobs, and a person finds all of them.
        let effect = if job.is_ok() {
            Effect::StopOwnJob
        } else {
            Effect::ChangeLocal
        };
        let command = job.map_or("ended", |job| job.command());
        let preview = Preview::new("Stop a running command.").detail("Command", command);
        Ok((
            Action::new(effect, preview).body(input.id.to_string()),
            input.id,
        ))
    }

    async fn run(
        &self,
        id: RunId,
        context: Context,
    ) -> Result<Outcome<CancelOutput>, CommandError> {
        self.0.shared.jobs.find(context.caller(), id)?.cancel();
        Ok(Outcome::new(
            CancelOutput { id },
            "Asked the command to stop.",
        ))
    }
}
