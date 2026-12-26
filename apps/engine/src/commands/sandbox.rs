//! What the sandbox covers on this computer.

use rawbyte_sandbox::Cover;

use super::prelude::*;
use crate::isolated::Missing;

/// Whether outside programs can run here, and how they are held.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct StatusOutput {
    /// Name of the method. Null when the isolation is not complete, and then no outside program
    /// runs at all.
    method: Option<String>,
    /// What is held in each area, and what remains possible.
    covers: Vec<Cover>,
    /// Why nothing can run.
    problem: Option<SandboxProblem>,
}

/// Why no outside program can run.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SandboxProblem {
    /// What is missing.
    reason: String,
    /// What a person can do about it.
    fix: Option<String>,
}

pub(crate) struct Status(pub(crate) Arc<Engine>);

impl Command for Status {
    type Input = NoInput;
    type Work = ();
    type Output = StatusOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "sandbox.status",
            "Test the isolation of outside programs, and show what it covers.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("Test the isolation of outside programs."), ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<StatusOutput>, CommandError> {
        Ok(match self.0.isolated.describe().await {
            Ok(isolation) => Outcome::new(
                StatusOutput {
                    method: Some(isolation.method.to_owned()),
                    covers: isolation.covers,
                    problem: None,
                },
                "Outside programs run in isolation.",
            ),
            Err(Missing { reason, fix }) => Outcome::new(
                StatusOutput {
                    method: None,
                    covers: Vec::new(),
                    problem: Some(SandboxProblem { reason, fix }),
                },
                "No outside program can run, because the isolation is not complete.",
            ),
        })
    }
}
