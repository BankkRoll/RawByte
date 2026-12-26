//! What a person reads before an answer, as typed fields.
//!
//! The app draws each field in a place of its own, so a value cannot pass for a sentence of the
//! engine. Nothing is ever left out or cut: what is too large is refused before anybody is asked,
//! for a person as well.

use std::fmt;

use rawbyte_core::{Actor, CommandError, ErrorCode, Risk, Timestamp, id::ApprovalId};
use serde::Serialize;

use super::{ApprovalRequest, Choice};
use crate::{
    ActionHash,
    difference::risk_word,
    rule::{OfferedRule, Unit},
    size::json_size,
    text::{Part, Redacted, Value},
};

/// Changes and contents that one question may have together.
pub const MAX_VALUES: usize = 500;

/// Characters of one value.
pub const MAX_VALUE: usize = 16_000;

/// Size of the whole question as JSON, in bytes.
pub const MAX_QUESTION: usize = 128 * 1024;

/// Everything that belongs to one answer. Show every field and add nothing.
///
/// Only [`contents`](Self::contents) and the values of [`changes`](Self::changes) can hold text of
/// an agent, script, outside program or target. All of it is plain text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    /// Who asks.
    pub heading: &'static str,
    /// What would happen.
    pub sentence: String,
    /// The action has the highest risk.
    pub is_high_risk: bool,
    /// What to notice first, the most important first.
    pub cautions: Vec<&'static str>,
    /// What the engine knows about the action and the rule.
    pub facts: Vec<Fact>,
    /// What would change.
    pub changes: Vec<Change>,
    /// Who asks by name, the targets and other values. Draw them apart from the facts.
    pub contents: Vec<Fact>,
    /// What the answer allows from now on. `None` when it allows only this one action.
    pub rule: Option<String>,
    /// Further sentences, such as that the action cannot be undone.
    pub notes: Vec<String>,
    /// What the person states by allowing it.
    pub pledge: Option<&'static str>,
    /// Label of the button that allows. It must not have the focus.
    pub allow: &'static str,
    /// Label of the button that refuses.
    pub refuse: &'static str,
    /// When the question ends without an answer.
    pub ends: Timestamp,
}

/// A value with its label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fact {
    /// Fixed label.
    pub label: &'static str,
    /// The value.
    pub value: Value,
}

/// One value before and after the action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    /// Fixed label.
    pub label: &'static str,
    /// Value now. `None` when it is added.
    pub before: Option<Value>,
    /// Value afterwards. `None` when it is removed.
    pub after: Option<Value>,
    /// What a new scope rule would open. It names hosts from the rule.
    pub opens: Option<Value>,
}

impl Fact {
    fn text(label: &'static str, text: impl Into<String>) -> Self {
        Self {
            label,
            value: vec![Part::Text(text.into())],
        }
    }
}

/// A question, and the fingerprint for the answer that it asks for.
#[derive(Clone, Debug)]
pub struct Asked {
    /// What the person reads.
    pub question: Question,
    /// Send it back with the answer.
    pub fingerprint: Fingerprint,
}

/// Ties an answer to one confirmation, its action, one choice and the exact question that was shown.
///
/// It stops an answer to an old or different question. It does not show where an answer came from,
/// because the page that shows the question knows it. Comparing two takes the same time wherever
/// they differ.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint(blake3::Hash);

impl Fingerprint {
    pub(super) fn new(
        key: &[u8; 32],
        id: ApprovalId,
        hash: ActionHash,
        choice: Choice,
        question: &Question,
    ) -> Result<Self, CommandError> {
        let shown = serde_json::to_string(question).map_err(|_| {
            CommandError::before_send(ErrorCode::Internal, "The question could not be described.")
        })?;
        Ok(Self(hash.question(key, id, choice, &shown)))
    }

    /// Reads a fingerprint that came back with an answer.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(blake3::Hash::from_bytes(bytes))
    }

    /// The bytes to send with the question.
    pub const fn to_bytes(self) -> [u8; 32] {
        *self.0.as_bytes()
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fingerprint")
    }
}

impl ApprovalRequest {
    /// What the person reads, for exactly one answer.
    ///
    /// Use [`super::Approvals::question`] to ask, because the answer needs its fingerprint.
    /// Fails for a choice that the confirmation does not offer, and when the action is too large to
    /// be shown whole.
    pub fn question(&self, choice: Choice) -> Result<Question, CommandError> {
        self.offers(choice)?;
        self.build(choice)
    }

    /// Refuses an action that no question could show whole, for every answer that it offers.
    ///
    /// SECURITY: it applies to a person too. Nobody can confirm what the question does not say.
    pub(crate) fn fits(&self) -> Result<(), CommandError> {
        self.build(Choice::Once)?;
        if let Some(rule) = &self.rule {
            if rule.for_run.is_some() {
                self.build(Choice::ThisRun)?;
            }
            if rule.until_date.is_some() {
                self.build(Choice::ProjectUntil(rule.latest_date))?;
            }
        }
        Ok(())
    }

    fn build(&self, choice: Choice) -> Result<Question, CommandError> {
        let action = &self.action;
        let rule = self.rule_for(choice)?;
        let is_whole = action.targets.len() == action.target_count
            && action.details.iter().all(|detail| detail.not_shown == 0);
        let values = action
            .differences
            .len()
            .saturating_add(action.targets.len())
            .saturating_add(action.details.len());
        if !is_whole || values > MAX_VALUES || !self.values().all(is_short) {
            return Err(too_large());
        }
        let mut notes: Vec<String> = Vec::new();
        if self.renewed {
            notes.push("It has changed since you allowed it.".to_owned());
        }
        notes.extend(action.undo_note.clone());
        if rule.is_some() {
            notes.push(
                "To end this permission earlier, open the list of allowed actions in Rawbyte."
                    .to_owned(),
            );
        }
        notes.push("If you did not expect this, refuse it.".to_owned());
        let mut facts = self.facts();
        if let Some((rule, _)) = rule {
            facts.extend(rule_facts(rule, choice));
        }
        let question = Question {
            heading: self.heading(rule.is_some()),
            sentence: action.sentence.as_str().to_owned(),
            is_high_risk: action.risk == Risk::High,
            cautions: action.cautions.iter().map(|caution| caution.text).collect(),
            facts,
            changes: action
                .differences
                .iter()
                .map(|difference| Change {
                    label: difference.label,
                    before: difference.before.as_ref().map(Redacted::parts),
                    after: difference.after.as_ref().map(Redacted::parts),
                    opens: difference.meaning.as_ref().map(Redacted::parts),
                })
                .collect(),
            contents: self.contents(),
            rule: rule.map(|(_, words)| words.to_owned()),
            notes,
            pledge: action.statement,
            allow: if rule.is_some() {
                "Allow all of this kind"
            } else {
                "Allow once"
            },
            refuse: "Refuse",
            ends: self.ends,
        };
        if json_size(&question, MAX_QUESTION).is_none() {
            return Err(too_large());
        }
        Ok(question)
    }

    /// The rule that the choice would make, with its words.
    fn rule_for(&self, choice: Choice) -> Result<Option<(&OfferedRule, &str)>, CommandError> {
        let words = |of: fn(&OfferedRule) -> Option<&str>| {
            self.rule
                .as_ref()
                .and_then(|rule| Some((rule, of(rule)?)))
                .map(Some)
                .ok_or_else(|| {
                    CommandError::before_send(
                        ErrorCode::InvalidInput,
                        "This action cannot be allowed in this way.",
                    )
                })
        };
        match choice {
            Choice::Deny => Err(CommandError::before_send(
                ErrorCode::InvalidInput,
                "Refusing needs no question.",
            )),
            Choice::Once => Ok(None),
            Choice::ThisRun => words(|rule| rule.for_run.as_deref()),
            Choice::ProjectUntil(_) => words(|rule| rule.until_date.as_deref()),
        }
    }

    /// Every value that someone else may have written, or that repeats one.
    fn values(&self) -> impl Iterator<Item = &Redacted> {
        let action = &self.action;
        action
            .differences
            .iter()
            .flat_map(|change| [&change.before, &change.after, &change.meaning])
            .flatten()
            .chain(&action.targets)
            .chain(
                action
                    .details
                    .iter()
                    .map(|detail| &detail.untrusted_content),
            )
    }

    fn facts(&self) -> Vec<Fact> {
        let action = &self.action;
        [
            action
                .secret_kind
                .map(|kind| Fact::text("Type of secret", kind)),
            Some(Fact::text("Risk", risk_word(action.risk))),
            (action.requests > 0).then(|| Fact::text("Requests", action.requests.to_string())),
            action
                .identity
                .map(|identity| Fact::text("Identity", identity.to_string())),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn contents(&self) -> Vec<Fact> {
        let action = &self.action;
        let who = match &self.actor {
            Actor::McpClient { client } => Some(Fact::text("Program", client.to_string())),
            Actor::Script { name } => Some(Fact {
                label: "Script",
                value: Redacted::parts_of(name),
            }),
            Actor::Pack { name } => Some(Fact {
                label: "Pack",
                value: Redacted::parts_of(name),
            }),
            Actor::User | Actor::Agent { .. } => None,
        };
        let targets = action.targets.iter().map(|target| Fact {
            label: "Target",
            value: target.parts(),
        });
        let details = action.details.iter().map(|detail| Fact {
            label: detail.label,
            value: detail.untrusted_content.parts(),
        });
        who.into_iter().chain(targets).chain(details).collect()
    }

    const fn heading(&self, all_of_kind: bool) -> &'static str {
        match (&self.actor, all_of_kind) {
            (Actor::User, _) => "You asked for this",
            (Actor::Agent { .. }, false) => "The built-in agent asks for this",
            (Actor::Agent { .. }, true) => {
                "The built-in agent would do this without asking you again"
            }
            (Actor::McpClient { .. }, false) => "A connected outside program asks for this",
            (Actor::McpClient { .. }, true) => {
                "A connected outside program would do this without asking you again"
            }
            (Actor::Script { .. }, false) => "A script asks for this",
            (Actor::Script { .. }, true) => "A script would do this without asking you again",
            (Actor::Pack { .. }, false) => "A pack asks for this",
            (Actor::Pack { .. }, true) => "A pack would do this without asking you again",
        }
    }
}

/// How often and how long a rule allows something.
fn rule_facts(rule: &OfferedRule, choice: Choice) -> Vec<Fact> {
    let mut facts = match rule.unit {
        Unit::Requests => vec![
            Fact::text("Requests in total, at most", rule.limit.to_string()),
            Fact::text(
                "Requests in one action, at most",
                rule.most_requests.to_string(),
            ),
        ],
        Unit::Actions => vec![Fact::text("Times, at most", rule.limit.to_string())],
    };
    facts.push(match choice {
        Choice::ProjectUntil(until) => Fact {
            label: "Ends",
            value: vec![Part::Time(until)],
        },
        _ => Fact::text("Ends", "with this run, after two hours at the latest"),
    });
    facts
}

fn is_short(value: &Redacted) -> bool {
    value.as_str().chars().nth(MAX_VALUE).is_none()
}

fn too_large() -> CommandError {
    CommandError::before_send(
        ErrorCode::InvalidInput,
        "This is too large for a person to check at once.",
    )
    .with_next("Ask for it in smaller parts.")
}

#[cfg(test)]
mod tests;
