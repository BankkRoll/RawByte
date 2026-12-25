//! Questions that a person has to answer.

use rawbyte_commands::approval::{ApprovalRequest, Choice};
use rawbyte_core::{
    Actor, Timestamp, Untrusted,
    id::{ApprovalId, RunId},
};

use super::prelude::*;

/// Every open question.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ListOutput {
    /// Questions, oldest first.
    approvals: Vec<Question>,
}

/// One question.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Question {
    /// Identifier for the answer.
    id: ApprovalId,
    /// Who wants to act.
    actor: Actor,
    /// Run that the action belongs to.
    run: Option<RunId>,
    /// Command name.
    command: String,
    /// The command's own description of the action.
    sentence: String,
    /// Note that the action cannot be reversed.
    undo_note: Option<String>,
    /// Values that a target or an agent may control.
    details: Vec<Detail>,
    /// Exact targets.
    targets: Vec<Untrusted<String>>,
    /// Exact type of the secret that would be revealed.
    secret: Option<String>,
    /// Number of requests.
    requests: u32,
    /// Risk of the action.
    risk: Risk,
    /// Why it needs an answer.
    reasons: Vec<String>,
    /// Whether the answer can cover the rest of the run.
    offers_run: bool,
    /// When it was asked.
    asked: Timestamp,
}

/// One value below the question.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Detail {
    /// Label from the command.
    label: String,
    /// The value.
    value: Untrusted<String>,
}

impl From<ApprovalRequest> for Question {
    fn from(request: ApprovalRequest) -> Self {
        let action = request.action;
        Self {
            id: request.id,
            actor: request.actor,
            run: request.run,
            command: action.command.to_owned(),
            sentence: action.sentence.as_str().to_owned(),
            undo_note: action.undo_note,
            details: action
                .details
                .into_iter()
                .map(|detail| Detail {
                    label: detail.label.to_owned(),
                    value: Untrusted::new(detail.untrusted_content.as_str().to_owned()),
                })
                .collect(),
            targets: action
                .targets
                .iter()
                .map(|target| Untrusted::new(target.as_str().to_owned()))
                .collect(),
            secret: action.secret_kind.map(str::to_owned),
            requests: action.requests,
            risk: action.risk,
            reasons: request
                .reasons
                .iter()
                .filter_map(|reason| serde_json::to_value(reason).ok())
                .filter_map(|reason| Some(reason.as_str()?.to_owned()))
                .collect(),
            offers_run: request.offers_run,
            asked: request.asked,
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
            "approval.list",
            "List actions that wait for an answer.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .person_only()
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("List the actions that wait for an answer."), ()))
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<ListOutput>, CommandError> {
        let open = self
            .0
            .shared
            .approvals
            .open(self.0.own(context.caller()).project());
        let approvals: Vec<_> = open.into_iter().map(Question::from).collect();
        let summary = format!("{} actions wait for an answer.", approvals.len());
        Ok(Outcome::new(ListOutput { approvals }, summary))
    }
}

/// The answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ChoiceInput {
    /// Allow this action one time.
    Once,
    /// Allow this exact action until the run ends.
    ThisRun,
    /// Refuse.
    Deny,
}

/// Input of an answer.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnswerInput {
    /// The question.
    id: ApprovalId,
    /// The answer.
    choice: ChoiceInput,
}

/// The recorded answer.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct AnswerOutput {
    /// The question.
    id: ApprovalId,
    /// The answer.
    choice: ChoiceInput,
}

pub(crate) struct Answer(pub(crate) Arc<Engine>);

impl Command for Answer {
    type Input = AnswerInput;
    type Work = AnswerOutput;
    type Output = AnswerOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "approval.answer",
            "Allow or refuse an action that waits for an answer.",
            PermissionClass::Sensitive,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("An action that was allowed may already have happened.")
    }

    async fn prepare(
        &self,
        input: &AnswerInput,
        caller: &Caller,
    ) -> Result<(Action, AnswerOutput), CommandError> {
        let question = self
            .0
            .shared
            .approvals
            .open(self.0.own(caller).project())
            .into_iter()
            .find(|request| request.id == input.id)
            .ok_or_else(|| {
                CommandError::before_send(
                    ErrorCode::ApprovalInvalid,
                    "This question was answered, has ended or belongs to another project.",
                )
            })?;
        let sentence = match input.choice {
            ChoiceInput::Once => "Allow an action one time.",
            ChoiceInput::ThisRun => "Allow an action until its run ends.",
            ChoiceInput::Deny => "Refuse an action.",
        };
        let preview = Preview::new(sentence)
            .detail("Command", question.action.command)
            .detail("Action", question.action.sentence.as_str());
        let output = AnswerOutput {
            id: input.id,
            choice: input.choice,
        };
        Ok((
            Action::new(Effect::ChangeControls, preview).body(input.id.to_string()),
            output,
        ))
    }

    async fn run(
        &self,
        output: AnswerOutput,
        context: Context,
    ) -> Result<Outcome<AnswerOutput>, CommandError> {
        let (choice, summary) = match output.choice {
            ChoiceInput::Once => (Choice::Once, "Allowed the action one time."),
            ChoiceInput::ThisRun => (Choice::ThisRun, "Allowed the action for this run."),
            ChoiceInput::Deny => (Choice::Deny, "Refused the action."),
        };
        self.0
            .shared
            .approvals
            .answer(context.caller().actor(), output.id, choice)?;
        Ok(Outcome::new(output, summary))
    }
}
