//! Rules that a person gives with "allow all of this kind".
//!
//! The engine derives a rule from one real action and shows it in words before the person agrees.
//! A caller cannot suggest one. A rule covers an action only when all of this holds:
//!
//! 1. The caller is the same, and the run has not ended or the date has not passed.
//! 2. The command, variant and identity are the same.
//! 3. The place, target or whole action is the same, depending on the [`Breadth`] of the rule.
//! 4. The action has no reason to ask that the first one did not have, and no higher risk.
//! 5. The limit is not used up.
//!
//! The decision table comes first: a rule only answers what the table would ask. It cannot open
//! what is blocked, and nothing covers a change of controls or a deletion for good.

use std::{
    collections::{BTreeSet, HashMap},
    str::FromStr,
    sync::{Arc, Mutex},
    time::Duration,
};

use rawbyte_core::{
    Actor, CommandError, ErrorCode, PermissionClass, Risk, Timestamp,
    id::{ApprovalId, ClientId, IdentityId, ProjectId, RunId},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use crate::{
    ActionHash, Caller, Redacted,
    command::{Action, Definition},
    decision::{Breadth, Situation, widest_rule},
    difference::risk_word,
    events::{Event, Events},
    grant::{RUN_LIFETIME, deadline},
    lock,
};

mod commands;

pub use commands::{
    ListRules, ListRulesInput, ListRulesOutput, ListedRule, RevokeRule, RevokeRuleInput,
    RevokeRuleOutput,
};

/// Longest life of a rule that outlasts its run.
pub const PROJECT_LIFETIME: Duration = Duration::from_hours(30 * 24);

/// Rules that one project may have. More could not be reviewed by a person.
const MAX_RULES: usize = 200;

/// Places or targets that one rule may name.
const MAX_PLACES: usize = 5;

/// Requests that a rule for places allows, unless a single action needs more.
const PLACE_REQUESTS: u32 = 250;

const MAX_PLACE: usize = 300;
const MAX_VARIANT: usize = 32;

/// Scheme, host and port of a target, in the one normal form that the gate uses.
///
/// SECURITY: rules compare this text, so two spellings of one host must give the same place. Only
/// characters of a normalized host are accepted, which also makes it safe inside a sentence.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Place(String);

impl FromStr for Place {
    type Err = CommandError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let valid = || {
            let (scheme, rest) = text.split_once("://")?;
            let (host, port) = rest.rsplit_once(':')?;
            let scheme_fits = !scheme.is_empty() && scheme.bytes().all(|b| b.is_ascii_lowercase());
            let inside = host
                .strip_prefix('[')
                .and_then(|host| host.strip_suffix(']'));
            let host_fits = match inside {
                Some(address) => address.parse::<std::net::Ipv6Addr>().is_ok(),
                None => {
                    !host.is_empty()
                        && !host.starts_with('.')
                        && !host.ends_with('.')
                        && host.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._".contains(&b)
                        })
                }
            };
            let port_fits = port
                .parse::<u16>()
                .is_ok_and(|number| number > 0 && number.to_string() == port);
            (scheme_fits && host_fits && port_fits).then_some(())
        };
        if text.len() <= MAX_PLACE && valid().is_some() {
            Ok(Self(text.to_owned()))
        } else {
            Err(CommandError::before_send(
                ErrorCode::InvalidInput,
                "A place has the form `https://host:443`, in lowercase and with a port.",
            ))
        }
    }
}

impl Place {
    /// The normal form.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Place {
    type Error = CommandError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Place> for String {
    fn from(place: Place) -> Self {
        place.0
    }
}

/// Whom a rule belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Holder {
    /// The built-in agent.
    Agent,
    /// One paired outside client.
    McpClient {
        /// The client.
        client: ClientId,
    },
    /// A script.
    Script {
        /// Its name.
        name: String,
    },
    /// A pack.
    Pack {
        /// Its name.
        name: String,
    },
}

impl Holder {
    fn of(actor: &Actor) -> Option<Self> {
        Some(match actor {
            Actor::User => return None,
            Actor::Agent { .. } => Self::Agent,
            Actor::McpClient { client } => Self::McpClient { client: *client },
            Actor::Script { name } => Self::Script { name: name.clone() },
            Actor::Pack { name } => Self::Pack { name: name.clone() },
        })
    }

    /// A script or pack can change behind its name, so it gets nothing that outlasts the run.
    const fn may_outlast_run(&self) -> bool {
        matches!(self, Self::Agent | Self::McpClient { .. })
    }

    const fn words(&self) -> &'static str {
        match self {
            Self::Agent => "the built-in agent",
            Self::McpClient { .. } => "this connected client",
            Self::Script { .. } => "this script",
            Self::Pack { .. } => "this pack",
        }
    }
}

/// What the limit of a rule counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Requests to the target.
    Requests,
    /// Times that the command runs.
    Actions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pattern {
    Action(ActionHash),
    Targets(BTreeSet<String>),
    Places(BTreeSet<Place>),
    Command,
}

impl Pattern {
    const fn breadth(&self) -> Breadth {
        match self {
            Self::Action(_) => Breadth::SameAction,
            Self::Targets(_) => Breadth::SameTarget,
            Self::Places(_) => Breadth::SamePlace,
            Self::Command => Breadth::SameCommand,
        }
    }
}

/// Everything about a rule except who has it and for how long.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Draft {
    command: String,
    pattern: Pattern,
    variant: Option<String>,
    identity: Option<IdentityId>,
    max_risk: Risk,
    situations: BTreeSet<Situation>,
    /// Requests that one action may send.
    most_requests: u32,
    limit: u32,
    unit: Unit,
    beyond_run: bool,
    /// Targets without secrets, for display. The pattern holds the exact ones.
    shown_targets: Vec<Redacted>,
}

/// One action, as far as rules look at it.
pub(crate) struct Facts<'a> {
    pub(crate) definition: &'a Definition,
    pub(crate) action: &'a Action,
    pub(crate) hash: ActionHash,
    pub(crate) situations: &'a [Situation],
    /// Normal form of every target, or `None` when one has none.
    pub(crate) places: Option<BTreeSet<Place>>,
}

impl Facts<'_> {
    fn breadth(&self) -> (Breadth, bool) {
        let (breadth, beyond) = widest_rule(self.situations);
        if self.definition.class == PermissionClass::Destructive {
            (breadth.min(Breadth::SameAction), false)
        } else {
            (breadth, beyond)
        }
    }

    fn cost(&self, unit: Unit) -> u32 {
        match unit {
            Unit::Requests => self.action.requests.max(1),
            Unit::Actions => 1,
        }
    }

    /// The widest rule that the table permits for this action. Whatever cannot be stated exactly
    /// becomes the narrowest rule. `shown` are the targets without secrets.
    pub(crate) fn draft(&self, shown: &[Redacted]) -> Option<Draft> {
        let (breadth, beyond_run) = self.breadth();
        let variant = &self.action.variant;
        let variant_fits = variant.as_deref().is_none_or(is_variant);
        let wide = match breadth {
            Breadth::Never => return None,
            Breadth::SameAction => None,
            Breadth::SameTarget => (variant.is_some()
                && (1..=MAX_PLACES).contains(&self.action.targets.len()))
            .then(|| Pattern::Targets(self.action.targets.iter().cloned().collect())),
            Breadth::SamePlace => self
                .places
                .clone()
                .filter(|places| (1..=MAX_PLACES).contains(&places.len()))
                .map(Pattern::Places),
            Breadth::SameCommand => Some(Pattern::Command),
        }
        .filter(|_| variant_fits);
        let is_wide = wide.is_some();
        let pattern = wide.unwrap_or(Pattern::Action(self.hash));
        let shown_targets = match pattern {
            Pattern::Targets(_) => shown.to_vec(),
            Pattern::Action(_) | Pattern::Places(_) | Pattern::Command => Vec::new(),
        };
        let (unit, usual) = match pattern {
            Pattern::Action(_) => (Unit::Actions, 10),
            Pattern::Command => (Unit::Actions, 25),
            Pattern::Targets(_) => (Unit::Requests, 50),
            Pattern::Places(_) => (Unit::Requests, PLACE_REQUESTS),
        };
        Some(Draft {
            command: self.definition.name.to_owned(),
            pattern,
            variant: variant.clone().filter(|_| is_wide),
            identity: self.action.identity,
            max_risk: self.action.risk,
            situations: self.situations.iter().copied().collect(),
            most_requests: self.action.requests,
            limit: self.cost(unit).max(usual),
            unit,
            beyond_run: beyond_run && is_wide,
            shown_targets,
        })
    }
}

impl Draft {
    fn covers(&self, facts: &Facts<'_>) -> bool {
        let action = facts.action;
        let same = match &self.pattern {
            Pattern::Action(hash) => *hash == facts.hash,
            Pattern::Targets(targets) => {
                !action.targets.is_empty()
                    && action.targets.iter().all(|target| targets.contains(target))
            }
            Pattern::Places(places) => facts
                .places
                .as_ref()
                .is_some_and(|found| !found.is_empty() && found.is_subset(places)),
            Pattern::Command => true,
        };
        same && self.command == facts.definition.name
            && self.pattern.breadth() <= facts.breadth().0
            && (matches!(self.pattern, Pattern::Action(_)) || self.variant == action.variant)
            && self.identity == action.identity
            && action.risk <= self.max_risk
            && action.requests <= self.most_requests
            && facts
                .situations
                .iter()
                .all(|situation| self.situations.contains(situation))
    }

    /// The rule in words.
    ///
    /// SECURITY: a person agrees to this sentence. It is made of fixed text, numbers and values
    /// whose characters were checked. Target text is shown apart from it.
    pub(crate) fn words(&self, holder: &Holder, ends: Ends) -> String {
        let command = &self.command;
        let variant = self
            .variant
            .as_ref()
            .map_or_else(String::new, |variant| format!(" ({variant})"));
        let what = match &self.pattern {
            Pattern::Action(_) => format!("Exactly this `{command}` action, with nothing changed,"),
            Pattern::Targets(_) => {
                format!(
                    "Every `{command}`{variant} request to exactly the targets shown, with any content,"
                )
            }
            Pattern::Places(places) => {
                let places: Vec<_> = places.iter().map(|place| place.0.as_str()).collect();
                format!(
                    "Read requests with `{command}`{variant} to {}",
                    places.join(", ")
                )
            }
            Pattern::Command => format!("Every `{command}` action on any item"),
        };
        let risk = if matches!(self.pattern, Pattern::Action(_)) {
            String::new()
        } else {
            format!(", up to {} risk", risk_word(self.max_risk))
        };
        let who = holder.words();
        let until = match ends {
            Ends::Run => "until this run ends, for two hours at most",
            Ends::Date => "in this project until the date shown",
        };
        let limit = self.limit;
        let unit = match self.unit {
            Unit::Requests => "requests",
            Unit::Actions => "times",
        };
        format!("{what} by {who}{risk}, {until}, at most {limit} {unit}.")
    }
}

/// When a rule ends, for its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ends {
    Run,
    Date,
}

/// The rule that "allow all of this kind" would give, shown beside the button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OfferedRule {
    /// The rule in words when it lasts for this run. `None` when the caller has no run.
    pub for_run: Option<String>,
    /// The rule in words when it lasts until a date. `None` when that is not possible.
    pub until_date: Option<String>,
    /// Latest date that can be chosen.
    pub latest_date: Timestamp,
    /// Largest number of requests or actions.
    pub limit: u32,
    /// What the limit counts.
    pub unit: Unit,
    /// Requests that a single action may send.
    pub most_requests: u32,
    /// Identity that the rule is limited to.
    pub identity: Option<IdentityId>,
}

impl OfferedRule {
    pub(crate) fn new(draft: &Draft, caller: &Caller) -> Option<Self> {
        let holder = Holder::of(caller.actor())?;
        let offered = Self {
            for_run: caller.run().map(|_| draft.words(&holder, Ends::Run)),
            until_date: (draft.beyond_run && holder.may_outlast_run())
                .then(|| draft.words(&holder, Ends::Date)),
            latest_date: Timestamp::now().saturating_add(PROJECT_LIFETIME),
            limit: draft.limit,
            unit: draft.unit,
            most_requests: draft.most_requests,
            identity: draft.identity,
        };
        (offered.for_run.is_some() || offered.until_date.is_some()).then_some(offered)
    }
}

/// How long a new rule lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    Run(RunId),
    Until(Timestamp),
}

struct Rule {
    id: ApprovalId,
    project: ProjectId,
    holder: Holder,
    /// Set when the rule ends with a run.
    run: Option<RunId>,
    draft: Draft,
    used: u32,
    created: Timestamp,
    /// End on the wall clock, for display and storage.
    until: Timestamp,
    /// End on a clock that nobody can set back.
    ends: Instant,
}

impl Rule {
    fn is_live(&self) -> bool {
        self.ends > Instant::now() && (self.run.is_some() || self.until > Timestamp::now())
    }

    fn belongs_to(&self, caller: &Caller) -> bool {
        self.project == caller.project()
            && Holder::of(caller.actor()).as_ref() == Some(&self.holder)
            && self.run.is_none_or(|run| caller.run() == Some(run))
    }

    fn view(&self) -> RuleView {
        let ends = if self.run.is_some() {
            Ends::Run
        } else {
            Ends::Date
        };
        RuleView {
            id: self.id,
            holder: self.holder.clone(),
            run: self.run,
            words: self.draft.words(&self.holder, ends),
            targets: self.draft.shown_targets.clone(),
            identity: self.draft.identity,
            used: self.used,
            limit: self.draft.limit,
            unit: self.draft.unit,
            created: self.created,
            until: self.until,
        }
    }
}

/// One rule as a person sees it in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RuleView {
    /// Identifier, which is also the approval that made the rule.
    pub id: ApprovalId,
    /// Whom it belongs to.
    pub holder: Holder,
    /// Run that it ends with. `None` when it lasts until a date.
    pub run: Option<RunId>,
    /// The rule in words.
    pub words: String,
    /// Targets, when it is limited to them. They can hold text of an agent or target. Secrets are
    /// replaced by their labels.
    pub targets: Vec<Redacted>,
    /// Identity that it is limited to.
    pub identity: Option<IdentityId>,
    /// How much of the limit is used.
    pub used: u32,
    /// Largest number of requests or actions.
    pub limit: u32,
    /// What the limit counts.
    pub unit: Unit,
    /// When it was given.
    pub created: Timestamp,
    /// When it ends at the latest.
    pub until: Timestamp,
}

/// A rule that outlasts the run, in the form that the engine keeps.
///
/// SECURITY: keep it where a project folder cannot bring its own, beside the confirmed scope.
/// Somebody else's project must not arrive with permissions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredRule {
    id: ApprovalId,
    holder: Holder,
    command: String,
    places: BTreeSet<Place>,
    variant: Option<String>,
    identity: Option<IdentityId>,
    max_risk: Risk,
    most_requests: u32,
    limit: u32,
    used: u32,
    created: Timestamp,
    until: Timestamp,
}

/// Every rule that exists.
#[derive(Default)]
pub struct Rules {
    all: Mutex<HashMap<ApprovalId, Rule>>,
    events: Events,
}

impl Rules {
    pub(crate) fn with_events(events: Events) -> Self {
        Self {
            all: Mutex::default(),
            events,
        }
    }

    /// Live rules of a project, newest first.
    pub fn list(&self, project: ProjectId) -> Vec<RuleView> {
        self.views(|rule| rule.project == project)
    }

    /// Live rules that apply to a caller, newest first. A person sees all of the project.
    pub fn of(&self, caller: &Caller) -> Vec<RuleView> {
        if caller.is_person() {
            self.list(caller.project())
        } else {
            self.views(|rule| rule.belongs_to(caller))
        }
    }

    fn views(&self, matches: impl Fn(&Rule) -> bool) -> Vec<RuleView> {
        let mut views: Vec<_> = lock(&self.all)
            .values()
            .filter(|rule| rule.is_live() && matches(rule))
            .map(Rule::view)
            .collect();
        views.sort_unstable_by_key(|view| std::cmp::Reverse(view.id));
        views
    }

    /// Ends a rule at once, also for an action that waits to start. Only a person can do this.
    pub fn revoke(
        &self,
        by: &Actor,
        project: ProjectId,
        id: ApprovalId,
    ) -> Result<(), CommandError> {
        if !by.is_person() {
            return Err(CommandError::before_send(
                ErrorCode::PermissionDenied,
                "Only a person can end a rule.",
            ));
        }
        self.end(project, id)
    }

    /// Ends a rule after the executor decided that it may.
    fn end(&self, project: ProjectId, id: ApprovalId) -> Result<(), CommandError> {
        let mut all = lock(&self.all);
        if all.get(&id).is_none_or(|rule| rule.project != project) {
            return Err(missing());
        }
        all.remove(&id);
        drop(all);
        self.events.send(Event::Rules(project));
        Ok(())
    }

    /// Ends every rule of an outside client, for example when its pairing ends.
    pub fn forget_client(&self, client: ClientId) {
        let holder = Holder::McpClient { client };
        let mut projects = BTreeSet::new();
        lock(&self.all).retain(|_, rule| {
            let keep = rule.holder != holder;
            if !keep {
                projects.insert(rule.project);
            }
            keep
        });
        for project in projects {
            self.events.send(Event::Rules(project));
        }
    }

    /// Ends the rules that were given for a run.
    pub fn end_run(&self, run: RunId) {
        lock(&self.all).retain(|_, rule| rule.run != Some(run));
    }

    /// Forgets every rule of a project that is being closed. No event follows, because the stored
    /// rules stay valid for the next time.
    pub fn close_project(&self, project: ProjectId) {
        lock(&self.all).retain(|_, rule| rule.project != project);
    }

    /// Rules to keep for the next start. Read them after each [`Event::Rules`].
    pub fn stored(&self, project: ProjectId) -> Vec<StoredRule> {
        let mut stored: Vec<_> = lock(&self.all)
            .values()
            .filter(|rule| rule.project == project && rule.run.is_none() && rule.is_live())
            .filter_map(|rule| {
                let Pattern::Places(places) = &rule.draft.pattern else {
                    return None;
                };
                Some(StoredRule {
                    id: rule.id,
                    holder: rule.holder.clone(),
                    command: rule.draft.command.clone(),
                    places: places.clone(),
                    variant: rule.draft.variant.clone(),
                    identity: rule.draft.identity,
                    max_risk: rule.draft.max_risk,
                    most_requests: rule.draft.most_requests,
                    limit: rule.draft.limit,
                    used: rule.used,
                    created: rule.created,
                    until: rule.until,
                })
            })
            .collect();
        stored.sort_unstable_by_key(|rule| rule.id);
        stored
    }

    /// Brings back stored rules when a project opens. One that is over, damaged or wider than a
    /// person can give is dropped. Returns how many were accepted.
    pub fn restore(&self, project: ProjectId, stored: Vec<StoredRule>) -> usize {
        let now = Timestamp::now();
        let mut all = lock(&self.all);
        let mut accepted: usize = 0;
        for rule in stored.into_iter().take(MAX_RULES) {
            let left = rule.until.as_millis().saturating_sub(now.as_millis());
            // A clock that was set back would prolong the rule.
            let fits = rule.created <= now
                && left > 0
                && rule.until <= rule.created.saturating_add(PROJECT_LIFETIME)
                && rule.holder.may_outlast_run()
                && (1..=MAX_PLACES).contains(&rule.places.len())
                && rule.max_risk < Risk::High
                && rule.limit <= rule.most_requests.max(PLACE_REQUESTS)
                && rule.variant.as_deref().is_none_or(is_variant)
                && rule
                    .command
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b"._".contains(&b))
                && !all.contains_key(&rule.id);
            if !fits {
                continue;
            }
            accepted = accepted.saturating_add(1);
            all.insert(
                rule.id,
                Rule {
                    id: rule.id,
                    project,
                    holder: rule.holder,
                    run: None,
                    draft: Draft {
                        command: rule.command,
                        pattern: Pattern::Places(rule.places),
                        variant: rule.variant,
                        identity: rule.identity,
                        max_risk: rule.max_risk,
                        situations: [Situation::SendRead].into(),
                        most_requests: rule.most_requests,
                        limit: rule.limit,
                        unit: Unit::Requests,
                        beyond_run: true,
                        shown_targets: Vec::new(),
                    },
                    used: rule.used,
                    created: rule.created,
                    until: rule.until,
                    ends: deadline(Duration::from_millis(left.unsigned_abs())),
                },
            );
        }
        accepted
    }

    /// Adds a rule after a person's answer, and returns its words.
    pub(crate) fn add(
        &self,
        id: ApprovalId,
        caller: &Caller,
        draft: Draft,
        reach: Reach,
    ) -> Result<String, CommandError> {
        let holder = Holder::of(caller.actor()).ok_or_else(missing)?;
        let created = Timestamp::now();
        let (run, until) = match reach {
            Reach::Run(run) => (Some(run), created.saturating_add(RUN_LIFETIME)),
            Reach::Until(until) => (None, until),
        };
        let left = until.as_millis().saturating_sub(created.as_millis());
        let rule = Rule {
            id,
            project: caller.project(),
            holder,
            run,
            draft,
            used: 0,
            created,
            until,
            ends: deadline(Duration::from_millis(u64::try_from(left).unwrap_or(0))),
        };
        let words = rule.view().words;
        let mut all = lock(&self.all);
        all.retain(|_, rule| rule.is_live());
        let count = all
            .values()
            .filter(|rule| rule.project == caller.project())
            .count();
        if count >= MAX_RULES {
            return Err(CommandError::before_send(
                ErrorCode::LimitReached,
                "The project has too many rules.",
            )
            .with_next("A person can end some of them."));
        }
        all.insert(id, rule);
        drop(all);
        self.events.send(Event::Rules(caller.project()));
        Ok(words)
    }

    /// Uses a rule that covers the action. Check and count happen under one lock, so callers at
    /// the same moment cannot exceed the limit.
    pub(crate) fn take(self: &Arc<Self>, caller: &Caller, facts: &Facts<'_>) -> Option<RuleUse> {
        let mut all = lock(&self.all);
        let rule = all
            .values_mut()
            .filter(|rule| rule.is_live() && rule.belongs_to(caller) && rule.draft.covers(facts))
            .find(|rule| {
                rule.used
                    .checked_add(facts.cost(rule.draft.unit))
                    .is_some_and(|used| used <= rule.draft.limit)
            })?;
        let cost = facts.cost(rule.draft.unit);
        rule.used = rule.used.saturating_add(cost);
        Some(RuleUse {
            rules: Arc::clone(self),
            project: rule.project,
            id: rule.id,
            cost,
        })
    }
}

/// Whether a variant can stand in the words of a rule without changing their meaning.
fn is_variant(text: &str) -> bool {
    (1..=MAX_VARIANT).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

fn missing() -> CommandError {
    CommandError::before_send(
        ErrorCode::NotFound,
        "There is no such rule, or it has ended.",
    )
}

/// A part of a rule's limit that one action took. It returns unless the action starts.
pub(crate) struct RuleUse {
    rules: Arc<Rules>,
    project: ProjectId,
    id: ApprovalId,
    cost: u32,
}

impl RuleUse {
    pub(crate) const fn id(&self) -> ApprovalId {
        self.id
    }

    /// Whether the rule still exists. A person can end it at any moment.
    pub(crate) fn is_live(&self) -> bool {
        lock(&self.rules.all)
            .get(&self.id)
            .is_some_and(Rule::is_live)
    }

    pub(crate) fn spend(mut self) {
        self.cost = 0;
        self.rules.events.send(Event::Rules(self.project));
    }
}

impl Drop for RuleUse {
    fn drop(&mut self) {
        if self.cost > 0
            && let Some(rule) = lock(&self.rules.all).get_mut(&self.id)
        {
            rule.used = rule.used.saturating_sub(self.cost);
        }
    }
}

#[cfg(test)]
mod tests;
