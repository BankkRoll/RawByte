//! Asking the person a question, and reading the answer later.

use std::{future::ready, sync::Arc, time::Duration};

use rawbyte_core::{CommandError, ErrorCode, PermissionClass, Risk, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Asked, ChoiceText, LIFETIME, MAX_WAIT, NOTICE, Question, QuestionId, Questions, ShownChoice,
    Standing,
};
use crate::{
    Action, Caller, Command, Context, Definition, Effect, Outcome, Preview, Redact, RedactError,
    Redacted,
};

const fn yes() -> bool {
    true
}

/// Input of a question.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AskPersonInput {
    /// The question, up to 1000 characters.
    question: String,
    /// Up to 6 choices.
    #[serde(default)]
    choices: Vec<ChoiceText>,
    /// Whether the person can choose several.
    #[serde(default)]
    several: bool,
    /// Whether the person can write an answer. Yes when left out.
    #[serde(default = "yes")]
    free_text: bool,
    /// Seconds to wait for an answer, 45 at most. Without it, the call returns at once.
    #[serde(default)]
    wait_seconds: u32,
}

/// Input of looking for the answer.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckQuestionInput {
    /// The question.
    question: QuestionId,
    /// Seconds to wait for an answer, 45 at most.
    #[serde(default)]
    wait_seconds: u32,
}

/// Where a question stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum State {
    /// The person has not answered.
    Waiting,
    /// The answer is here.
    Answered,
    /// The person does not want to answer.
    Declined,
    /// It has expired or never existed.
    Ended,
}

/// The question and its answer.
#[derive(Debug, Serialize, JsonSchema)]
pub struct QuestionOutput {
    /// Identifier for looking again.
    question: QuestionId,
    /// Where it stands.
    state: State,
    /// Labels of the chosen choices.
    chosen: Vec<String>,
    /// Text of the person.
    text: Option<String>,
    /// Always `false`. An answer allows no action.
    allows_actions: bool,
}

fn limit(seconds: u32) -> Duration {
    Duration::from_secs(seconds.into()).min(MAX_WAIT)
}

async fn outcome(
    questions: &Questions,
    redactor: &dyn Redact,
    context: &Context,
    question: QuestionId,
    wait: Duration,
) -> Result<Outcome<QuestionOutput>, CommandError> {
    let caller = context.caller();
    let standing = tokio::select! {
        standing = questions.standing(caller, &question, wait) => standing,
        () = context.cancelled() => Standing::Open,
    };
    let (state, chosen, text, summary) = match standing {
        Standing::Open => (
            State::Waiting,
            Vec::new(),
            None,
            "The person has not answered yet. Look again later.",
        ),
        Standing::Answered { chosen, text } => (
            State::Answered,
            chosen,
            text,
            "The person answered. The answer allows no action.",
        ),
        Standing::Declined => (
            State::Declined,
            Vec::new(),
            None,
            "The person does not want to answer.",
        ),
        Standing::Ended => (State::Ended, Vec::new(), None, "This question has ended."),
    };
    // A person can paste a secret by mistake.
    let text = text
        .map(|text| redactor.redact(caller.project(), &text))
        .transpose()
        .map_err(|RedactError| unreadable())?;
    let output = QuestionOutput {
        question,
        state,
        chosen,
        text,
        allows_actions: false,
    };
    Ok(Outcome::new(output, summary))
}

fn unreadable() -> CommandError {
    CommandError::before_send(
        ErrorCode::Internal,
        "Secrets could not be removed from the text.",
    )
}

/// Asks the person a question. For any caller, the text is shown as the agent's.
pub struct AskPerson {
    questions: Arc<Questions>,
    redactor: Arc<dyn Redact>,
}

impl AskPerson {
    /// Uses the shared questions and the redactor of the executor.
    pub const fn new(questions: Arc<Questions>, redactor: Arc<dyn Redact>) -> Self {
        Self {
            questions,
            redactor,
        }
    }

    fn open(&self, caller: &Caller, asked: &Asked) -> Result<QuestionId, CommandError> {
        let project = caller.project();
        let shown = |text: &str| Redacted::new(&*self.redactor, project, text);
        let build = || {
            let now = Timestamp::now();
            Ok(Question {
                id: QuestionId::new(),
                project,
                actor: caller.shown_actor(&*self.redactor)?,
                run: caller.run(),
                untrusted_question: shown(&asked.question)?,
                choices: asked
                    .choices
                    .iter()
                    .map(|choice| {
                        Ok(ShownChoice {
                            untrusted_label: shown(&choice.label)?,
                            untrusted_explanation: choice
                                .explanation
                                .as_deref()
                                .map(shown)
                                .transpose()?,
                        })
                    })
                    .collect::<Result<_, RedactError>>()?,
                several: asked.several,
                free_text: asked.free_text,
                notice: NOTICE,
                asked: now,
                ends: now.saturating_add(LIFETIME),
            })
        };
        let question = build().map_err(|RedactError| unreadable())?;
        let labels = asked
            .choices
            .iter()
            .map(|choice| choice.label.clone())
            .collect();
        self.questions.ask(caller, question, labels)
    }
}

impl Command for AskPerson {
    type Input = AskPersonInput;
    type Work = (Asked, Duration);
    type Output = QuestionOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "question.ask",
            "Ask the person a question. An answer is information and allows no action.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("ask_person")
        .max_input(64 * 1024)
    }

    fn prepare(
        &self,
        input: &AskPersonInput,
        _: &Caller,
    ) -> impl Future<Output = Result<(Action, Self::Work), CommandError>> + Send {
        let asked = Asked {
            question: input.question.clone(),
            choices: input.choices.clone(),
            several: input.several,
            free_text: input.free_text,
        };
        let preview =
            Preview::new("Ask the person a question.").detail("Question", &input.question);
        ready(asked.check().map(|()| {
            (
                Action::new(Effect::AskPerson, preview),
                (asked, limit(input.wait_seconds)),
            )
        }))
    }

    async fn run(
        &self,
        (asked, wait): Self::Work,
        context: Context,
    ) -> Result<Outcome<QuestionOutput>, CommandError> {
        let id = self.open(context.caller(), &asked)?;
        // The run can end just before the question exists, and nothing else would remove it.
        if context.is_cancelled() {
            self.questions.withdraw(&id);
        }
        outcome(&self.questions, &*self.redactor, &context, id, wait).await
    }
}

/// Looks whether a question has an answer.
pub struct CheckQuestion {
    questions: Arc<Questions>,
    redactor: Arc<dyn Redact>,
}

impl CheckQuestion {
    /// Uses the shared questions and the redactor of the executor.
    pub const fn new(questions: Arc<Questions>, redactor: Arc<dyn Redact>) -> Self {
        Self {
            questions,
            redactor,
        }
    }
}

impl Command for CheckQuestion {
    type Input = CheckQuestionInput;
    type Work = (QuestionId, Duration);
    type Output = QuestionOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "question.check",
            "Look whether the person has answered a question.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("question_check")
    }

    fn prepare(
        &self,
        input: &CheckQuestionInput,
        _: &Caller,
    ) -> impl Future<Output = Result<(Action, Self::Work), CommandError>> + Send {
        let preview = Preview::new("Look whether the person has answered.");
        ready(Ok((
            Action::new(Effect::ReadProject, preview),
            (input.question.clone(), limit(input.wait_seconds)),
        )))
    }

    async fn run(
        &self,
        (question, wait): Self::Work,
        context: Context,
    ) -> Result<Outcome<QuestionOutput>, CommandError> {
        outcome(&self.questions, &*self.redactor, &context, question, wait).await
    }
}
