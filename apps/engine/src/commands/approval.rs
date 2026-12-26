//! Questions to the person: listing them, reading one, and answering it.
//!
//! SECURITY: the interface draws every question, so these commands are the only way to an answer.
//! They are for the person alone: an agent, a script, a pack or an outside client gets nothing. The
//! engine writes the question, and a fingerprint ties each permission to one question, one choice
//! and the exact words that were shown. Whoever takes over the page of the interface acts as the
//! person and can answer too, so nothing here protects against that.

use data_encoding::HEXLOWER;
use rawbyte_commands::{
    Part, Redacted, Value,
    approval::{self, ApprovalRequest, Choice, Fingerprint},
    rule::Unit,
};
use rawbyte_core::{
    Actor, Timestamp,
    id::{ApprovalId, IdentityId, RunId},
};

use super::prelude::*;

/// The question is not open any more.
fn ended() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalInvalid,
        "This question was answered, has ended or belongs to another project.",
    )
}

/// Every open confirmation.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ListOutput {
    /// Confirmations, oldest first.
    approvals: Vec<OpenQuestion>,
}

/// One confirmation in the list.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct OpenQuestion {
    /// Identifier for the answer.
    id: ApprovalId,
    /// Who wants to act.
    actor: Actor,
    /// Run that the action belongs to.
    run: Option<RunId>,
    /// The action.
    action: Description,
    /// Rows of the decision table that ask.
    reasons: Vec<String>,
    /// What "allow all of this kind" would allow. Missing when only one time is possible.
    rule: Option<OfferedRule>,
    /// Calls that wait for this answer.
    waiting: u64,
    /// Whether a person already allowed an earlier version, which has changed since then.
    renewed: bool,
    /// When it was asked.
    asked: Timestamp,
    /// When it ends without an answer.
    ends: Timestamp,
}

/// The rules that "allow all of this kind" can give.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct OfferedRule {
    /// The rule in words when it lasts until the run ends. Missing when the caller has no run.
    for_run: Option<String>,
    /// The rule in words when it lasts until a date. Missing when that is not possible.
    until_date: Option<String>,
    /// Latest date that can be chosen.
    latest_date: Timestamp,
    /// Largest number of requests or actions.
    limit: u32,
    /// What the limit counts.
    unit: Unit,
    /// Requests that a single action may send.
    most_requests: u32,
    /// Identity that the rule is limited to.
    identity: Option<IdentityId>,
}

/// One action in plain language. Secrets are replaced by their labels.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Description {
    /// Command name.
    command: String,
    /// Stable name of what the action does, such as `send_read`.
    effect: String,
    /// The command's own description of this action.
    sentence: String,
    /// Note that the action cannot be reversed.
    undo_note: Option<String>,
    /// What would change.
    differences: Vec<ShownDifference>,
    /// What to notice first.
    cautions: Vec<ShownCaution>,
    /// Statement that the person makes by allowing it.
    statement: Option<String>,
    /// Values that a target or an agent may control.
    details: Vec<ShownDetail>,
    /// First exact targets, which a target or an agent may control.
    targets: Vec<String>,
    /// Number of all targets.
    target_count: u64,
    /// Identity whose session is used.
    identity: Option<IdentityId>,
    /// Exact type of the secret that would be revealed.
    secret_kind: Option<String>,
    /// Number of requests.
    requests: u32,
    /// Risk of the action.
    risk: Risk,
    /// Whether it only takes away something that was allowed.
    tightens: bool,
}

/// One value before and after a change. A target or an agent may control both.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShownDifference {
    /// Fixed label from the command.
    label: String,
    /// Value now. Missing when it is added.
    before: Option<String>,
    /// Value afterwards. Missing when it is removed.
    after: Option<String>,
    /// What a new scope rule would open.
    meaning: Option<String>,
}

/// Something to notice before allowing an action.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShownCaution {
    /// Stable name.
    kind: String,
    /// Fixed sentence.
    text: String,
}

/// One value below the sentence.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShownDetail {
    /// Fixed label from the command.
    label: String,
    /// Value that a target or an agent may control.
    untrusted_content: String,
    /// Characters that are left out in the middle of a long value.
    not_shown: u64,
}

/// The stable name of a value that the command layer writes as one word.
fn name(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

impl From<approval::Description> for Description {
    fn from(action: approval::Description) -> Self {
        let text = |text: Redacted| text.as_str().to_owned();
        Self {
            command: action.command.to_owned(),
            effect: action.effect.to_owned(),
            sentence: text(action.sentence),
            undo_note: action.undo_note,
            differences: action
                .differences
                .into_iter()
                .map(|difference| ShownDifference {
                    label: difference.label.to_owned(),
                    before: difference.before.map(text),
                    after: difference.after.map(text),
                    meaning: difference.meaning.map(text),
                })
                .collect(),
            cautions: action
                .cautions
                .iter()
                .map(|caution| ShownCaution {
                    kind: name(&caution.kind),
                    text: caution.text.to_owned(),
                })
                .collect(),
            statement: action.statement.map(str::to_owned),
            details: action
                .details
                .into_iter()
                .map(|detail| ShownDetail {
                    label: detail.label.to_owned(),
                    untrusted_content: text(detail.untrusted_content),
                    not_shown: count(detail.not_shown),
                })
                .collect(),
            targets: action.targets.into_iter().map(text).collect(),
            target_count: count(action.target_count),
            identity: action.identity,
            secret_kind: action.secret_kind.map(str::to_owned),
            requests: action.requests,
            risk: action.risk,
            tightens: action.tightens,
        }
    }
}

impl From<ApprovalRequest> for OpenQuestion {
    fn from(request: ApprovalRequest) -> Self {
        Self {
            id: request.id,
            actor: request.actor,
            run: request.run,
            action: request.action.into(),
            reasons: request.reasons.iter().map(name).collect(),
            rule: request.rule.map(|rule| OfferedRule {
                for_run: rule.for_run,
                until_date: rule.until_date,
                latest_date: rule.latest_date,
                limit: rule.limit,
                unit: rule.unit,
                most_requests: rule.most_requests,
                identity: rule.identity,
            }),
            waiting: count(request.waiting),
            renewed: request.renewed,
            asked: request.asked,
            ends: request.ends,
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
        let open = self.0.shared.approvals.open(context.caller().project());
        let approvals: Vec<_> = open.into_iter().map(OpenQuestion::from).collect();
        let summary = format!("{} actions wait for an answer.", approvals.len());
        Ok(Outcome::new(ListOutput { approvals }, summary))
    }
}

/// How much the person allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Allowance {
    /// This action, one time.
    Once,
    /// All of this kind until the run ends.
    ThisRun,
    /// All of this kind in the project until this time.
    ProjectUntil(Timestamp),
}

impl From<Allowance> for Choice {
    fn from(allowance: Allowance) -> Self {
        match allowance {
            Allowance::Once => Self::Once,
            Allowance::ThisRun => Self::ThisRun,
            Allowance::ProjectUntil(until) => Self::ProjectUntil(until),
        }
    }
}

/// Input of reading a question.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct QuestionInput {
    /// The question.
    id: ApprovalId,
    /// What allowing it would mean. Each choice has words of its own.
    choice: Allowance,
}

/// A question as the person reads it. Nothing is left out: an action that is too large to be shown
/// is refused before there is a question.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct QuestionOutput {
    /// The question.
    id: ApprovalId,
    /// What allowing it means.
    choice: Allowance,
    /// Who asks for what kind of thing, in words of the engine.
    heading: String,
    /// What would happen, in words of the engine.
    sentence: String,
    /// Whether it deserves more care than usual.
    is_high_risk: bool,
    /// What to notice first, with the most important one at the start.
    cautions: Vec<String>,
    /// What the engine itself knows about it, such as the number of requests.
    facts: Vec<Fact>,
    /// What would change.
    changes: Vec<ChangeLine>,
    /// Text of others, such as targets or the name of a client. Never show it among the facts.
    contents: Vec<Fact>,
    /// What "all of this kind" covers. Missing when only this one action is allowed.
    rule: Option<String>,
    /// Further sentences of the engine, such as that it cannot be undone.
    notes: Vec<String>,
    /// What the person states by allowing it.
    pledge: Option<String>,
    /// Label of the button that allows.
    allow: String,
    /// Label of the button that refuses.
    refuse: String,
    /// Until when it can be answered.
    ends: Timestamp,
    /// Goes back with the answer, so that it counts for exactly these words and this choice.
    fingerprint: String,
}

/// One labeled value.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Fact {
    /// Label in words of the engine.
    label: String,
    /// The value. An empty list is an empty value.
    value: Vec<TextPart>,
}

/// One value before and after.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ChangeLine {
    /// Label in words of the engine.
    label: String,
    /// The value now. Missing when there is none.
    before: Option<Vec<TextPart>>,
    /// The value afterwards. Missing when it is removed.
    after: Option<Vec<TextPart>>,
    /// What the new value opens.
    opens: Option<Vec<TextPart>>,
}

/// A piece of a value. Show it as plain text and never as markup.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub(crate) enum TextPart {
    /// Text without hidden characters.
    Text(String),
    /// A hidden character, or one that changes the direction, written as a code. Mark it, because a
    /// value can contain an imitation of it.
    Code(String),
    /// A moment, for the time zone of the person.
    Time(Timestamp),
}

fn parts(value: Value) -> Vec<TextPart> {
    let part = |part| match part {
        Part::Text(text) => TextPart::Text(text),
        Part::Code(code) => TextPart::Code(code),
        Part::Time(time) => TextPart::Time(time),
    };
    value.into_iter().map(part).collect()
}

impl From<approval::Fact> for Fact {
    fn from(fact: approval::Fact) -> Self {
        Self {
            label: fact.label.to_owned(),
            value: parts(fact.value),
        }
    }
}

impl QuestionOutput {
    fn new(id: ApprovalId, choice: Allowance, asked: approval::Asked) -> Self {
        let owned = str::to_owned;
        let question = asked.question;
        let change = |change: approval::Change| ChangeLine {
            label: change.label.to_owned(),
            before: change.before.map(parts),
            after: change.after.map(parts),
            opens: change.opens.map(parts),
        };
        Self {
            id,
            choice,
            heading: question.heading.to_owned(),
            sentence: question.sentence,
            is_high_risk: question.is_high_risk,
            cautions: question.cautions.into_iter().map(owned).collect(),
            facts: question.facts.into_iter().map(Fact::from).collect(),
            changes: question.changes.into_iter().map(change).collect(),
            contents: question.contents.into_iter().map(Fact::from).collect(),
            rule: question.rule,
            notes: question.notes,
            pledge: question.pledge.map(owned),
            allow: question.allow.to_owned(),
            refuse: question.refuse.to_owned(),
            ends: question.ends,
            fingerprint: HEXLOWER.encode(&asked.fingerprint.to_bytes()),
        }
    }
}

/// Finds an open question of the caller's project.
fn find(engine: &Engine, caller: &Caller, id: ApprovalId) -> Result<ApprovalRequest, CommandError> {
    let open = engine.shared.approvals.open(caller.project());
    let mut open = open.into_iter();
    open.find(|request| request.id == id).ok_or_else(ended)
}

pub(crate) struct Read(pub(crate) Arc<Engine>);

impl Command for Read {
    type Input = QuestionInput;
    type Work = QuestionInput;
    type Output = QuestionOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "approval.question",
            "Read a question in the words that the person answers.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .person_only()
    }

    async fn prepare(
        &self,
        input: &QuestionInput,
        _: &Caller,
    ) -> Result<(Action, QuestionInput), CommandError> {
        let input = QuestionInput {
            id: input.id,
            choice: input.choice,
        };
        Ok((reading("Read a question that waits for an answer."), input))
    }

    async fn run(
        &self,
        input: QuestionInput,
        context: Context,
    ) -> Result<Outcome<QuestionOutput>, CommandError> {
        find(&self.0, context.caller(), input.id)?;
        let approvals = &self.0.shared.approvals;
        let asked = approvals.question(input.id, input.choice.into())?;
        let output = QuestionOutput::new(input.id, input.choice, asked);
        Ok(Outcome::new(output, "Read the question."))
    }
}

/// The answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ChoiceInput {
    /// Allow this action one time.
    Once,
    /// Allow all of this kind until the run ends, in the words of the question.
    ThisRun,
    /// Allow all of this kind in the project until this time, in the words of the question.
    ProjectUntil(Timestamp),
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
    /// Fingerprint of the question that the person read for this choice. Only a refusal needs none.
    #[serde(default)]
    fingerprint: Option<String>,
    /// Tells the caller what to do instead. Only a refusal can have one.
    #[serde(default)]
    message: Option<String>,
}

/// The recorded answer.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct AnswerOutput {
    /// The question.
    id: ApprovalId,
    /// The answer.
    choice: ChoiceInput,
}

/// Reads a fingerprint as [`QuestionOutput`] wrote it.
fn read_fingerprint(text: &str) -> Result<Fingerprint, CommandError> {
    HEXLOWER
        .decode(text.as_bytes())
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .map(Fingerprint::from_bytes)
        .ok_or_else(|| invalid("The fingerprint is not one of a question."))
}

pub(crate) struct Answer(pub(crate) Arc<Engine>);

impl Command for Answer {
    type Input = AnswerInput;
    type Work = (AnswerOutput, approval::Answer);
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
    ) -> Result<(Action, Self::Work), CommandError> {
        let question = find(&self.0, caller, input.id)?;
        let (choice, sentence) = match input.choice {
            ChoiceInput::Once => (Choice::Once, "Allow an action one time."),
            ChoiceInput::ThisRun => (
                Choice::ThisRun,
                "Allow all actions of a kind until the run ends.",
            ),
            ChoiceInput::ProjectUntil(until) => (
                Choice::ProjectUntil(until),
                "Allow all actions of a kind in this project until a date.",
            ),
            ChoiceInput::Deny => (Choice::Deny, "Refuse an action."),
        };
        let mut answer = approval::Answer::new(choice);
        match &input.fingerprint {
            Some(fingerprint) => answer = answer.to(read_fingerprint(fingerprint)?),
            None if choice == Choice::Deny => {}
            // SECURITY: without it nobody knows which words the person read.
            None => {
                return Err(invalid(
                    "An answer that allows needs the fingerprint of its question.",
                )
                .with_next("Read the question first."));
            }
        }
        if let Some(message) = &input.message {
            answer = answer.message(message);
        }
        let preview = Preview::new(sentence)
            .detail("Command", question.action.command)
            .detail("Action", question.action.sentence.as_str());
        let output = AnswerOutput {
            id: input.id,
            choice: input.choice,
        };
        let action = Action::new(Effect::AnswerPerson, preview)
            .body(input.id.to_string())
            .tightens(choice == Choice::Deny);
        Ok((action, (output, answer)))
    }

    async fn run(
        &self,
        (output, answer): Self::Work,
        context: Context,
    ) -> Result<Outcome<AnswerOutput>, CommandError> {
        let summary = match output.choice {
            ChoiceInput::Once => "Allowed the action one time.",
            ChoiceInput::ThisRun => "Allowed all actions of this kind for this run.",
            ChoiceInput::ProjectUntil(_) => "Allowed all actions of this kind until the date.",
            ChoiceInput::Deny => "Refused the action.",
        };
        self.0
            .shared
            .approvals
            .answer(context.caller().actor(), output.id, answer)?;
        Ok(Outcome::new(output, summary))
    }
}

/// How many rules ended.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct EndedRules {
    /// Rules that allowed something without asking and are gone.
    ended: u64,
}

/// Ends every rule of the project, so that everything asks again.
pub(crate) struct EndAll(pub(crate) Arc<Engine>);

impl Command for EndAll {
    type Input = NoInput;
    type Work = ();
    type Output = EndedRules;

    fn definition(&self) -> Definition {
        Definition::new(
            "rule.end_all_allowed",
            "End every rule that allows something without asking again.",
            PermissionClass::Sensitive,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("The next action of each kind asks, and its rule can be given again there.")
    }

    async fn prepare(&self, _: &NoInput, caller: &Caller) -> Result<(Action, ()), CommandError> {
        let rules = self.0.shared.rules.list(caller.project()).len();
        let preview = Preview::new("End every rule, so that all actions ask again.");
        let action = Action::new(Effect::ChangeControls, preview)
            .difference(Difference::removed(
                "Rules that allow something",
                rules.to_string(),
            ))
            .tightens(true);
        Ok((action, ()))
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<EndedRules>, CommandError> {
        let (rules, caller) = (&self.0.shared.rules, context.caller());
        let mut ended = 0_usize;
        for rule in rules.list(caller.project()) {
            // One that just ended by itself is no failure.
            if rules
                .revoke(caller.actor(), caller.project(), rule.id)
                .is_ok()
            {
                ended = ended.saturating_add(1);
            }
        }
        let output = EndedRules {
            ended: count(ended),
        };
        Ok(Outcome::new(output, format!("Ended {ended} rules.")))
    }
}
