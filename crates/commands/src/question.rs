//! Questions with choices that an agent asks the person.
//!
//! SECURITY: every word of a question comes from the agent, which may repeat text of a target. An
//! answer is only text for the agent. It has its own identifier type, its own list and its own
//! commands, and nothing in the decision path reads it, so it can never allow an action.

use std::{
    collections::HashMap,
    fmt,
    str::FromStr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rawbyte_core::{
    Actor, CommandError, ErrorCode, Timestamp,
    id::{ProjectId, RunId},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::watch,
    time::{Instant, timeout_at},
};

use crate::{
    Caller, Redacted,
    approval::{gone, person_only, unattended},
    events::{Event, Events},
    grant::deadline,
    lock,
    pace::Pace,
};

mod commands;

pub use commands::{AskPerson, AskPersonInput, CheckQuestion, CheckQuestionInput, QuestionOutput};

/// Longest time that one call waits for an answer. Many MCP clients end a call after a minute.
pub const MAX_WAIT: Duration = Duration::from_secs(45);

/// How long a question stays open.
pub const LIFETIME: Duration = Duration::from_hours(1);

/// Open questions per caller, over all of its runs.
pub const MAX_OPEN: usize = 3;

/// Choices of one question.
pub const MAX_CHOICES: usize = 6;

const MAX_QUESTION: usize = 1000;
const MAX_LABEL: usize = 100;
const MAX_EXPLANATION: usize = 300;
const MAX_ANSWER: usize = 4000;

/// Fixed line that must stand next to every question.
pub const NOTICE: &str =
    "The agent wrote this question. Your answer is only information and allows no action.";

/// Identifies a question.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
pub struct QuestionId(String);

const PREFIX: &str = "qst_";

impl QuestionId {
    fn new() -> Self {
        let unique = RunId::new().to_string();
        let value = unique.split_once('_').map_or("", |(_, value)| value);
        Self(format!("{PREFIX}{value}"))
    }
}

impl FromStr for QuestionId {
    type Err = CommandError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.strip_prefix(PREFIX)
            .filter(|rest| rest.len() == 32 && rest.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(|_| Self(text.to_owned()))
            .ok_or_else(|| {
                CommandError::before_send(
                    ErrorCode::InvalidInput,
                    "A question has an identifier such as `qst_...`.",
                )
            })
    }
}

impl TryFrom<String> for QuestionId {
    type Error = CommandError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<QuestionId> for String {
    fn from(id: QuestionId) -> Self {
        id.0
    }
}

impl fmt::Display for QuestionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One choice, as the agent wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChoiceText {
    /// Short label.
    pub label: String,
    /// What the choice means.
    #[serde(default)]
    pub explanation: Option<String>,
}

/// A question, as the agent wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The question.
    pub question: String,
    /// The choices.
    pub choices: Vec<ChoiceText>,
    /// Whether several can be chosen.
    pub several: bool,
    /// Whether the person can write an answer.
    pub free_text: bool,
}

impl Asked {
    pub(crate) fn check(&self) -> Result<(), CommandError> {
        let fits =
            |text: &str, most: usize| !text.trim().is_empty() && text.chars().count() <= most;
        let labels: Vec<_> = self.choices.iter().map(|choice| &choice.label).collect();
        let distinct = labels
            .iter()
            .enumerate()
            .all(|(index, label)| !labels.iter().take(index).any(|other| other == label));
        let problem = if !fits(&self.question, MAX_QUESTION) {
            "The question must have 1 to 1000 characters."
        } else if self.choices.len() > MAX_CHOICES {
            "A question can have at most 6 choices."
        } else if self.choices.is_empty() && !self.free_text {
            "Offer choices, free text or both."
        } else if !distinct || !labels.iter().all(|label| fits(label, MAX_LABEL)) {
            "Each choice needs its own label of 1 to 100 characters."
        } else if !self.choices.iter().all(|choice| {
            choice
                .explanation
                .as_ref()
                .is_none_or(|text| fits(text, MAX_EXPLANATION))
        }) {
            "An explanation must have 1 to 300 characters."
        } else {
            return Ok(());
        };
        Err(CommandError::before_send(ErrorCode::InvalidInput, problem))
    }
}

/// One choice as the person sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownChoice {
    /// Label written by the agent.
    pub untrusted_label: Redacted,
    /// Explanation written by the agent.
    pub untrusted_explanation: Option<Redacted>,
}

/// One open question as the person sees it. Show [`NOTICE`] with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    /// Identifies the question.
    pub id: QuestionId,
    /// Project it belongs to.
    pub project: ProjectId,
    /// Who asks.
    pub actor: Actor,
    /// Run it belongs to.
    pub run: Option<RunId>,
    /// Text written by the agent. Never show it like text of the app.
    pub untrusted_question: Redacted,
    /// Choices written by the agent.
    pub choices: Vec<ShownChoice>,
    /// Whether several can be chosen.
    pub several: bool,
    /// Whether the person can write an answer.
    pub free_text: bool,
    /// The fixed line that belongs to it.
    pub notice: &'static str,
    /// When it was asked.
    pub asked: Timestamp,
    /// When it ends without an answer.
    pub ends: Timestamp,
}

/// What a person says to a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestionAnswer {
    /// Positions of the chosen choices, starting at 0, and free text.
    Given {
        /// Chosen positions.
        chosen: Vec<usize>,
        /// Text of the person.
        text: Option<String>,
    },
    /// The person does not want to answer.
    Declined,
}

/// Where a question stands, for the agent that asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    Open,
    Answered {
        chosen: Vec<String>,
        text: Option<String>,
    },
    Declined,
    Ended,
}

struct Slot {
    question: Question,
    /// Labels as the agent wrote them, so that it recognizes its own choice.
    labels: Vec<String>,
    caller: Caller,
    ends: Instant,
    standing: watch::Sender<Standing>,
}

/// Questions of agents to the person.
#[derive(Default)]
pub struct Questions {
    slots: Mutex<HashMap<QuestionId, Slot>>,
    pace: Pace,
    events: Events,
    unattended: AtomicBool,
}

impl Questions {
    pub(crate) fn with_events(events: Events) -> Self {
        Self {
            events,
            ..Self::default()
        }
    }

    /// Open questions in a project, oldest first.
    pub fn open(&self, project: ProjectId) -> Vec<Question> {
        let now = Instant::now();
        let mut open: Vec<_> = lock(&self.slots)
            .values()
            .filter(|slot| {
                slot.question.project == project
                    && slot.ends > now
                    && *slot.standing.borrow() == Standing::Open
            })
            .map(|slot| slot.question.clone())
            .collect();
        open.sort_unstable_by(|one, two| one.id.cmp(&two.id));
        open
    }

    /// Records a person's answer.
    ///
    /// The engine must pass the actor of the connection that the answer arrived on.
    pub fn answer(
        &self,
        by: &Actor,
        id: &QuestionId,
        answer: QuestionAnswer,
    ) -> Result<(), CommandError> {
        if !by.is_person() {
            return Err(person_only());
        }
        let slots = lock(&self.slots);
        let slot = slots
            .get(id)
            .filter(|slot| slot.ends > Instant::now())
            .ok_or_else(gone)?;
        if *slot.standing.borrow() != Standing::Open {
            return Err(CommandError::before_send(
                ErrorCode::Conflict,
                "This question was already answered.",
            ));
        }
        let standing = match answer {
            QuestionAnswer::Declined => {
                self.pace.declined(&slot.caller, None);
                Standing::Declined
            }
            QuestionAnswer::Given { chosen, text } => slot.accept(&chosen, text)?,
        };
        let project = slot.question.project;
        slot.standing.send_replace(standing);
        drop(slots);
        self.events.send(Event::Questions(project));
        Ok(())
    }

    /// Lets a caller ask again after several refusals. Only a person can do this.
    pub fn resume(
        &self,
        by: &Actor,
        project: ProjectId,
        actor: &Actor,
    ) -> Result<(), CommandError> {
        if !by.is_person() {
            return Err(person_only());
        }
        if self.pace.resume(project, actor) {
            self.events.send(Event::Questions(project));
            Ok(())
        } else {
            Err(CommandError::before_send(
                ErrorCode::NotFound,
                "This caller is not paused.",
            ))
        }
    }

    /// Callers that may not ask, because a person declined several times in a short time.
    pub fn paused(&self, project: ProjectId) -> Vec<(Actor, Timestamp)> {
        self.pace.paused(project)
    }

    /// Ends the questions of a run.
    pub fn end_run(&self, run: RunId) {
        self.pace.end_run(run);
        self.remove_where(|slot| slot.caller.run() == Some(run));
    }

    /// Ends the questions of a project.
    pub fn close_project(&self, project: ProjectId) {
        self.pace.close_project(project);
        self.remove_where(|slot| slot.question.project == project);
    }

    /// Ends one question of a caller that stopped.
    pub(crate) fn withdraw(&self, id: &QuestionId) {
        self.remove_where(|slot| slot.question.id == *id);
    }

    pub(crate) fn set_attended(&self, attended: bool) {
        self.unattended.store(!attended, Ordering::SeqCst);
        if !attended {
            self.remove_where(|_| true);
        }
    }

    fn remove_where(&self, matches: impl Fn(&Slot) -> bool) {
        let mut projects = Vec::new();
        lock(&self.slots).retain(|_, slot| {
            let remove = matches(slot);
            if remove && !projects.contains(&slot.question.project) {
                projects.push(slot.question.project);
            }
            !remove
        });
        for project in projects {
            self.events.send(Event::Questions(project));
        }
    }

    /// Opens a question whose shown text has no secrets.
    pub(crate) fn ask(
        &self,
        caller: &Caller,
        question: Question,
        labels: Vec<String>,
    ) -> Result<QuestionId, CommandError> {
        if self.unattended.load(Ordering::SeqCst) {
            return Err(unattended());
        }
        let mut slots = lock(&self.slots);
        let now = Instant::now();
        slots.retain(|_, slot| slot.ends > now);
        let open = slots
            .values()
            .filter(|slot| {
                slot.question.project == question.project
                    && slot.caller.actor() == caller.actor()
                    && *slot.standing.borrow() == Standing::Open
            })
            .count();
        if open >= MAX_OPEN {
            return Err(CommandError::before_send(
                ErrorCode::LimitReached,
                "Too many questions already wait for the person.",
            )
            .with_next("Wait for the open questions."));
        }
        self.pace.admit(caller, None)?;
        let (id, project) = (question.id.clone(), question.project);
        slots.insert(
            id.clone(),
            Slot {
                question,
                labels,
                caller: caller.clone(),
                ends: deadline(LIFETIME),
                standing: watch::channel(Standing::Open).0,
            },
        );
        drop(slots);
        self.events.send(Event::Questions(project));
        Ok(id)
    }

    /// Waits until a caller's question has an answer, at most for `limit`.
    pub(crate) async fn standing(
        &self,
        caller: &Caller,
        id: &QuestionId,
        limit: Duration,
    ) -> Standing {
        let watching = lock(&self.slots)
            .get(id)
            .filter(|slot| &slot.caller == caller && slot.ends > Instant::now())
            .map(|slot| (slot.standing.subscribe(), slot.ends));
        let Some((mut standing, ends)) = watching else {
            return Standing::Ended;
        };
        let until = deadline(limit).min(ends);
        let answered = standing.wait_for(|standing| *standing != Standing::Open);
        match timeout_at(until, answered).await {
            Ok(Ok(standing)) => standing.clone(),
            Ok(Err(_)) => Standing::Ended,
            Err(_) if ends <= Instant::now() => Standing::Ended,
            Err(_) => Standing::Open,
        }
    }
}

impl Slot {
    fn accept(&self, chosen: &[usize], text: Option<String>) -> Result<Standing, CommandError> {
        let invalid =
            |reason: &'static str| CommandError::before_send(ErrorCode::InvalidInput, reason);
        let text = text.filter(|text| !text.trim().is_empty());
        if text.is_some() && !self.question.free_text {
            return Err(invalid("This question has only fixed choices."));
        }
        if text
            .as_ref()
            .is_some_and(|text| text.chars().count() > MAX_ANSWER)
        {
            return Err(invalid("The answer is too long."));
        }
        if chosen.len() > 1 && !self.question.several {
            return Err(invalid("Only one choice is possible."));
        }
        if chosen.is_empty() && text.is_none() {
            return Err(invalid("The answer is empty."));
        }
        let mut positions = chosen.to_vec();
        positions.sort_unstable();
        positions.dedup();
        let chosen = positions
            .into_iter()
            .map(|position| self.labels.get(position).cloned())
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| invalid("There is no such choice."))?;
        Ok(Standing::Answered { chosen, text })
    }
}

#[cfg(test)]
mod tests;
