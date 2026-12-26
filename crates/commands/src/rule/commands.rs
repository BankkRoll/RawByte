//! The list of rules, and ending one, as commands.

use std::{future::ready, sync::Arc};

use rawbyte_core::{
    CommandError, ErrorCode, PermissionClass, Risk, Timestamp, Untrusted,
    id::{ApprovalId, IdentityId, RunId},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Holder, RuleView, Rules, Unit, missing};
use crate::{
    Action, Caller, Command, Context, Definition, Effect, Outcome, Preview, difference::Difference,
};

/// Input without any field.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListRulesInput {}

/// The rules that apply.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ListRulesOutput {
    /// Rules, newest first.
    rules: Vec<ListedRule>,
}

/// One rule.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ListedRule {
    /// Identifier for ending it.
    id: ApprovalId,
    /// Whom it belongs to.
    holder: Holder,
    /// Run that it ends with. Without one, it lasts until a date.
    run: Option<RunId>,
    /// The rule in words.
    words: String,
    /// Targets, when it is limited to them, with secrets replaced by their labels.
    targets: Vec<Untrusted<String>>,
    /// Identity that it is limited to.
    identity: Option<IdentityId>,
    /// How much of the limit is used.
    used: u32,
    /// Largest number of requests or actions.
    limit: u32,
    /// What the limit counts.
    unit: Unit,
    /// When it was given.
    created: Timestamp,
    /// When it ends at the latest.
    until: Timestamp,
}

impl From<RuleView> for ListedRule {
    fn from(rule: RuleView) -> Self {
        Self {
            id: rule.id,
            holder: rule.holder,
            run: rule.run,
            words: rule.words,
            targets: rule
                .targets
                .into_iter()
                .map(|target| Untrusted::new(target.into_string()))
                .collect(),
            identity: rule.identity,
            used: rule.used,
            limit: rule.limit,
            unit: rule.unit,
            created: rule.created,
            until: rule.until,
        }
    }
}

/// Lists rules: all of the project for a person, and its own for any other caller.
pub struct ListRules(Arc<Rules>);

impl ListRules {
    /// Uses the rules that the executor asks.
    pub const fn new(rules: Arc<Rules>) -> Self {
        Self(rules)
    }
}

impl Command for ListRules {
    type Input = ListRulesInput;
    type Work = ();
    type Output = ListRulesOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "rule.list_allowed",
            "List what is allowed without asking again.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("allowed_rules_list")
    }

    fn prepare(
        &self,
        _: &ListRulesInput,
        _: &Caller,
    ) -> impl Future<Output = Result<(Action, ()), CommandError>> + Send {
        let preview = Preview::new("List what is allowed without asking again.");
        ready(Ok((Action::new(Effect::ReadProject, preview), ())))
    }

    fn run(
        &self,
        (): (),
        context: Context,
    ) -> impl Future<Output = Result<Outcome<ListRulesOutput>, CommandError>> + Send {
        let rules: Vec<_> = self
            .0
            .of(context.caller())
            .into_iter()
            .map(ListedRule::from)
            .collect();
        let summary = format!("{} rules apply.", rules.len());
        ready(Ok(Outcome::new(ListRulesOutput { rules }, summary)))
    }
}

/// Input of ending a rule.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevokeRuleInput {
    /// The rule, such as `apr_...`.
    rule: String,
}

/// The rule that ended.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RevokeRuleOutput {
    /// The rule.
    rule: ApprovalId,
}

/// Ends a rule. A person's call takes effect at once. For any other caller it is a change of
/// permissions like every other one, so a person confirms it.
pub struct RevokeRule(Arc<Rules>);

impl RevokeRule {
    /// Uses the rules that the executor asks.
    pub const fn new(rules: Arc<Rules>) -> Self {
        Self(rules)
    }

    fn describe(
        &self,
        input: &RevokeRuleInput,
        caller: &Caller,
    ) -> Result<(Action, ApprovalId), CommandError> {
        let id: ApprovalId = input.rule.parse().map_err(|_| {
            CommandError::before_send(
                ErrorCode::InvalidInput,
                "The rule must be an identifier such as `apr_...`.",
            )
        })?;
        let rule = self
            .0
            .of(caller)
            .into_iter()
            .find(|rule| rule.id == id)
            .ok_or_else(missing)?;
        let mut preview = Preview::new("End a rule, so that its actions ask again.");
        for target in rule.targets {
            preview = preview.detail("Target", target.into_string());
        }
        let action = Action::new(Effect::ChangeControls, preview)
            .difference(Difference::removed("Allowed without asking", rule.words))
            .tightens(true);
        Ok((action, id))
    }
}

impl Command for RevokeRule {
    type Input = RevokeRuleInput;
    type Work = ApprovalId;
    type Output = RevokeRuleOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "rule.end_allowed",
            "End a rule that allows something without asking again.",
            PermissionClass::Sensitive,
            Risk::Passive,
        )
        .tool("allowed_rule_end")
        .cannot_undo("The next action of this kind asks, and the rule can be given again there.")
    }

    fn prepare(
        &self,
        input: &RevokeRuleInput,
        caller: &Caller,
    ) -> impl Future<Output = Result<(Action, ApprovalId), CommandError>> + Send {
        ready(self.describe(input, caller))
    }

    fn run(
        &self,
        rule: ApprovalId,
        context: Context,
    ) -> impl Future<Output = Result<Outcome<RevokeRuleOutput>, CommandError>> + Send {
        let ended = self.0.end(context.caller().project(), rule);
        ready(ended.map(|()| Outcome::new(RevokeRuleOutput { rule }, "The rule ended.")))
    }
}
