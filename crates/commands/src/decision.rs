//! The table that decides whether an action may happen.
//!
//! An action matches one or more [`Situation`]s. Each has one [`Row`] with a rule per mode, and the
//! strictest rule wins. A situation without a row is refused.

use rawbyte_core::{AgentMode, CommandError, ErrorCode, PermissionClass, Risk};
use serde::Serialize;

use crate::command::{Definition, Effect, Undo};

/// Something about an action that the table has a rule for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Situation {
    /// Reads project data.
    ReadProject,
    /// Changes local data and can be undone.
    ChangeLocal,
    /// Changes local data and cannot be undone.
    ChangeLocalForGood,
    /// Sends a normal read request.
    SendRead,
    /// Sends a request that can change state on the target.
    SendChange,
    /// Uses another identity than the caller normally works as.
    OtherIdentity,
    /// Has high risk.
    HighRisk,
    /// Tests for denial of service.
    DenialOfService,
    /// Has a target outside the confirmed scope, or none that can be checked.
    OutOfScope,
    /// Shows a secret to the caller.
    RevealSecret,
    /// Changes scope, limits or permissions.
    ChangeControls,
    /// Deletes data for good.
    DeleteForGood,
}

/// What the table says about one situation in one mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// It may happen.
    Allow,
    /// It may happen while the approved plan has requests left. Otherwise a person decides.
    WithinBudget,
    /// It may happen when the approved plan includes the change. Otherwise a person decides.
    InPlan,
    /// It may happen when the approved plan names the identity. Otherwise a person decides.
    IdentityInPlan,
    /// A person decides.
    Ask,
    /// Refused until a person switches denial-of-service tests on. Then a person decides.
    BlockedByDefault,
    /// Refused.
    Blocked,
    /// Refused, because only a person may do it.
    PersonOnly,
}

/// The rules for one situation.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    /// Situation that the row covers.
    pub situation: Situation,
    /// Rule when a person acts. Acting is the decision, so nothing asks again.
    pub person: Rule,
    /// Rule in Off mode.
    pub off: Rule,
    /// Rule in Watch mode, which never sends or reveals anything.
    pub watch: Rule,
    /// Rule in Ask mode.
    pub ask: Rule,
    /// Rule in Auto in scope mode.
    pub auto_in_scope: Rule,
}

const fn row(situation: Situation, person: Rule, watch: Rule, ask: Rule, auto: Rule) -> Row {
    Row {
        situation,
        person,
        off: Rule::Blocked,
        watch,
        ask,
        auto_in_scope: auto,
    }
}

/// The decision table.
pub const TABLE: &[Row] = &{
    use Rule::{
        Allow, Ask, Blocked, BlockedByDefault, IdentityInPlan, InPlan, PersonOnly, WithinBudget,
    };
    use Situation as S;
    [
        row(S::ReadProject, Allow, Allow, Allow, Allow),
        row(S::ChangeLocal, Allow, Ask, Allow, Allow),
        row(S::ChangeLocalForGood, Allow, Ask, Ask, Ask),
        row(S::SendRead, Allow, Blocked, Ask, WithinBudget),
        row(S::SendChange, Allow, Blocked, Ask, InPlan),
        row(S::OtherIdentity, Allow, Blocked, Ask, IdentityInPlan),
        row(S::HighRisk, Allow, Blocked, Ask, Ask),
        row(
            S::DenialOfService,
            BlockedByDefault,
            Blocked,
            BlockedByDefault,
            BlockedByDefault,
        ),
        row(S::OutOfScope, Blocked, Blocked, Blocked, Blocked),
        row(S::RevealSecret, Allow, Blocked, Ask, Ask),
        row(S::ChangeControls, Allow, PersonOnly, PersonOnly, PersonOnly),
        row(S::DeleteForGood, Allow, PersonOnly, PersonOnly, PersonOnly),
    ]
};

/// Who acts, as the table sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acting {
    /// A person.
    Person,
    /// Anything else, in the mode that a person set.
    InMode(AgentMode),
}

/// Facts that some rules depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is an independent fact, not a state"
)]
pub struct Conditions {
    /// The approved plan has enough requests left.
    pub within_budget: bool,
    /// The approved plan includes this change on every target.
    pub change_in_plan: bool,
    /// The approved plan names the identity.
    pub identity_in_plan: bool,
    /// A person switched on denial-of-service tests.
    pub denial_of_service_on: bool,
}

impl Conditions {
    const BEST: Self = Self {
        within_budget: true,
        change_in_plan: true,
        identity_in_plan: true,
        denial_of_service_on: true,
    };
}

/// The answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// It may happen now.
    Allow,
    /// A person decides, for these reasons.
    Ask(Vec<Situation>),
    /// It may not happen.
    Deny(Refusal),
}

/// Why an action was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No rule covers it.
    NoRule,
    /// The mode is Off.
    Off,
    /// The rule for this situation refuses it.
    Blocked(Situation),
    /// Only a person may do it.
    PersonOnly,
}

impl Refusal {
    /// The error that a caller receives.
    pub fn error(self) -> CommandError {
        let denied =
            |reason: &'static str| CommandError::before_send(ErrorCode::PermissionDenied, reason);
        match self {
            Self::NoRule => denied("No rule allows this action."),
            Self::Off => denied("The mode is Off.").with_next("Ask a person to change the mode."),
            Self::PersonOnly => {
                denied("Only a person can do this.").with_next("Ask a person to do it in the app.")
            }
            Self::Blocked(Situation::OutOfScope) => CommandError::before_send(
                ErrorCode::OutOfScope,
                "A target is outside the confirmed scope.",
            )
            .with_next("Ask a person to review the scope."),
            Self::Blocked(Situation::DenialOfService) => {
                denied("Denial-of-service tests are blocked for this project.")
            }
            Self::Blocked(_) => denied("The current mode does not allow this action.")
                .with_next("Ask a person to change the mode."),
        }
    }
}

/// Lists every situation that an action is in.
pub(crate) fn situations(
    effect: Effect,
    undo: Undo,
    risk: Risk,
    denial_of_service: bool,
    other_identity: bool,
    out_of_scope: bool,
) -> Vec<Situation> {
    let mut found = vec![match effect {
        Effect::ReadProject => Situation::ReadProject,
        Effect::ChangeLocal => match undo {
            Undo::Supported | Undo::Reverses => Situation::ChangeLocal,
            Undo::NotNeeded | Undo::Impossible { .. } => Situation::ChangeLocalForGood,
        },
        Effect::SendRead => Situation::SendRead,
        Effect::SendChange => Situation::SendChange,
        Effect::RevealSecret { .. } => Situation::RevealSecret,
        Effect::ChangeControls => Situation::ChangeControls,
        Effect::DeleteForGood => Situation::DeleteForGood,
    }];
    for (applies, situation) in [
        (other_identity, Situation::OtherIdentity),
        (risk == Risk::High, Situation::HighRisk),
        (denial_of_service, Situation::DenialOfService),
        (out_of_scope, Situation::OutOfScope),
    ] {
        if applies {
            found.push(situation);
        }
    }
    found
}

/// Applies the table to an action.
pub fn decide(acting: Acting, situations: &[Situation], conditions: Conditions) -> Decision {
    decide_with(TABLE, acting, situations, conditions)
}

fn decide_with(
    table: &[Row],
    acting: Acting,
    situations: &[Situation],
    conditions: Conditions,
) -> Decision {
    if acting == Acting::InMode(AgentMode::Off) {
        return Decision::Deny(Refusal::Off);
    }
    if situations.is_empty() {
        return Decision::Deny(Refusal::NoRule);
    }
    let mut reasons = Vec::new();
    let mut refusal = None;
    for &situation in situations {
        let Some(row) = table.iter().find(|row| row.situation == situation) else {
            return Decision::Deny(Refusal::NoRule);
        };
        let rule = match acting {
            Acting::Person => row.person,
            Acting::InMode(AgentMode::Off) => row.off,
            Acting::InMode(AgentMode::Watch) => row.watch,
            Acting::InMode(AgentMode::Ask) => row.ask,
            Acting::InMode(AgentMode::AutoInScope) => row.auto_in_scope,
        };
        let allowed = match rule {
            Rule::Allow => true,
            Rule::WithinBudget => conditions.within_budget,
            Rule::InPlan => conditions.change_in_plan && conditions.within_budget,
            Rule::IdentityInPlan => conditions.identity_in_plan,
            Rule::Ask => false,
            Rule::BlockedByDefault if conditions.denial_of_service_on => acting == Acting::Person,
            Rule::BlockedByDefault | Rule::Blocked => {
                // Scope is the most useful reason, so it replaces a more general one.
                if refusal.is_none() || situation == Situation::OutOfScope {
                    refusal = Some(Refusal::Blocked(situation));
                }
                continue;
            }
            Rule::PersonOnly => {
                refusal = refusal.or(Some(Refusal::PersonOnly));
                continue;
            }
        };
        if !allowed {
            reasons.push(situation);
        }
    }
    match refusal {
        Some(refusal) => Decision::Deny(refusal),
        None if reasons.is_empty() => Decision::Allow,
        None => Decision::Ask(reasons),
    }
}

/// Refuses a command that this caller could not run under any conditions, before the command looks
/// at anything.
pub(crate) fn refuse_early(acting: Acting, definition: &Definition) -> Option<Refusal> {
    let mut first = None;
    for effect in Effect::ALL {
        if !effect.fits(definition.class) {
            continue;
        }
        let found = situations(effect, definition.undo, Risk::Passive, false, false, false);
        match decide(acting, &found, Conditions::BEST) {
            Decision::Deny(refusal) => first = first.or(Some(refusal)),
            Decision::Allow | Decision::Ask(_) => return None,
        }
    }
    first.or(Some(Refusal::NoRule))
}

/// Whether the record must exist before the action starts.
pub(crate) const fn records_first(class: PermissionClass) -> bool {
    matches!(
        class,
        PermissionClass::Send | PermissionClass::Sensitive | PermissionClass::Destructive
    )
}

#[cfg(test)]
mod tests;
