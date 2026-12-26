//! The way for a caller to follow up a confirmation without repeating its call.

use std::{future::ready, sync::Arc, time::Duration};

use rawbyte_core::{CommandError, PermissionClass, Risk, id::ApprovalId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Approvals;
use crate::{
    Action, Caller, Command, Context, Definition, Effect, Outcome, Preview, question::MAX_WAIT,
};

/// Input of waiting for a person.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitInput {
    /// The approval that the waiting call returned.
    approval: ApprovalId,
    /// Seconds to wait for an answer, 45 at most. Without it, the state is returned at once.
    #[serde(default)]
    wait_seconds: u32,
}

/// Where a confirmation stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitState {
    /// The person has not answered.
    Waiting,
    /// Allowed. The caller repeats its call now, with the same input and this approval.
    Allowed,
    /// Refused. Repeating the call returns the person's message.
    Refused,
    /// It was used, has expired or never existed.
    Ended,
}

/// Result of waiting for a person.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WaitOutput {
    /// Where the confirmation stands.
    state: WaitState,
}

/// Tells a caller whether a person has answered. It cannot answer.
pub struct WaitForPerson(Arc<Approvals>);

impl WaitForPerson {
    /// Uses the confirmations of the executor.
    pub const fn new(approvals: Arc<Approvals>) -> Self {
        Self(approvals)
    }
}

impl Command for WaitForPerson {
    type Input = WaitInput;
    type Work = (ApprovalId, Duration);
    type Output = WaitOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "approval.wait",
            "Wait until the person has confirmed or refused an action in Rawbyte.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("confirmation_wait")
    }

    fn prepare(
        &self,
        input: &WaitInput,
        _: &Caller,
    ) -> impl Future<Output = Result<(Action, Self::Work), CommandError>> + Send {
        let wait = Duration::from_secs(input.wait_seconds.into()).min(MAX_WAIT);
        let preview = Preview::new("Look whether a person has answered.");
        ready(Ok((
            Action::new(Effect::ReadProject, preview),
            (input.approval, wait),
        )))
    }

    async fn run(
        &self,
        (approval, wait): Self::Work,
        context: Context,
    ) -> Result<Outcome<WaitOutput>, CommandError> {
        let state = tokio::select! {
            state = self.0.state(context.caller(), approval, wait) => state,
            () = context.cancelled() => WaitState::Waiting,
        };
        let summary = match state {
            WaitState::Waiting => "The person has not answered yet. Rawbyte shows the question.",
            WaitState::Allowed => "Allowed. Repeat the call with the same input and this approval.",
            WaitState::Refused => "The person refused.",
            WaitState::Ended => "This confirmation has ended.",
        };
        Ok(Outcome::new(WaitOutput { state }, summary))
    }
}
