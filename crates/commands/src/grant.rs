//! Permissions that a person gave for one run: an approved plan, and exact actions.
//!
//! They live in memory only. After a restart nothing is granted.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
    time::Duration,
};

use rawbyte_core::{
    Actor, CommandError, ErrorCode,
    id::{IdentityId, ProjectId, RunId},
};
use tokio::time::Instant;

use crate::{
    caller::Holder,
    command::{Action, Effect},
    fingerprint::ActionHash,
    lock,
};

/// Requests a plan covers before it must be looked at again.
pub const DEFAULT_PLAN_REQUESTS: u32 = 250;

/// Longest life of anything granted for a run.
pub const RUN_LIFETIME: Duration = Duration::from_hours(2);

/// A state-changing action that a plan includes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlannedChange {
    /// Command name.
    pub command: String,
    /// Exact target, written as the command writes it.
    pub target: String,
}

/// What a person approved for one run.
///
/// It only matters in Auto in scope mode. High-risk actions ask even when a plan lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Requests the run may send.
    pub requests: u32,
    /// Other identities the run may use.
    pub identities: BTreeSet<IdentityId>,
    /// State-changing actions the run may take.
    pub changes: BTreeSet<PlannedChange>,
}

struct Approved {
    plan: Plan,
    left: u32,
    ends: Instant,
    /// Tells a refund for an older plan apart from this one.
    version: u64,
}

#[derive(Default)]
struct RunGrants {
    plan: Option<Approved>,
    exact: HashMap<ActionHash, Instant>,
}

#[derive(Default)]
struct State {
    runs: HashMap<Holder, RunGrants>,
    versions: u64,
}

/// Every permission that is currently granted.
#[derive(Default)]
pub struct Grants(Mutex<State>);

/// How an approved plan relates to one action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Coverage {
    pub(crate) within_budget: bool,
    pub(crate) change: bool,
    pub(crate) identity: bool,
}

impl Grants {
    /// Approves a plan for one run and replaces the previous one. Only a person can do this.
    pub fn approve_plan(
        &self,
        by: &Actor,
        holder: Holder,
        plan: Plan,
        lifetime: Duration,
    ) -> Result<(), CommandError> {
        if !by.is_person() {
            return Err(CommandError::before_send(
                ErrorCode::PermissionDenied,
                "Only a person can approve a plan.",
            ));
        }
        let mut state = lock(&self.0);
        state.versions = state.versions.wrapping_add(1);
        let version = state.versions;
        state.runs.entry(holder).or_default().plan = Some(Approved {
            left: plan.requests,
            plan,
            ends: deadline(lifetime.min(RUN_LIFETIME)),
            version,
        });
        Ok(())
    }

    /// Requests that the approved plan still covers.
    pub fn requests_left(&self, holder: &Holder) -> u32 {
        lock(&self.0)
            .runs
            .get(holder)
            .and_then(RunGrants::live_plan)
            .map_or(0, |approved| approved.left)
    }

    /// Ends everything granted to a run.
    pub fn end_run(&self, run: RunId) {
        lock(&self.0).runs.retain(|holder, _| holder.run != run);
    }

    /// Ends everything granted in a project.
    pub fn close_project(&self, project: ProjectId) {
        lock(&self.0)
            .runs
            .retain(|holder, _| holder.project != project);
    }

    pub(crate) fn coverage(
        &self,
        holder: Option<&Holder>,
        command: &str,
        action: &Action,
    ) -> Coverage {
        let state = lock(&self.0);
        let Some(approved) = holder
            .and_then(|holder| state.runs.get(holder))
            .and_then(RunGrants::live_plan)
        else {
            return Coverage::default();
        };
        Coverage {
            within_budget: action.requests <= approved.left,
            change: !action.targets.is_empty()
                && action.targets.iter().all(|target| {
                    approved
                        .plan
                        .changes
                        .iter()
                        .any(|change| change.command == command && &change.target == target)
                }),
            identity: action
                .identity
                .is_some_and(|identity| approved.plan.identities.contains(&identity)),
        }
    }

    /// Takes requests out of the budget, or returns `None` when too few are left. The check and the
    /// subtraction happen under one lock, so callers at the same moment cannot spend a request
    /// twice.
    pub(crate) fn reserve(
        self: &Arc<Self>,
        holder: &Holder,
        action: &Action,
    ) -> Option<Reservation> {
        debug_assert!(matches!(
            action.effect,
            Effect::SendRead | Effect::SendChange
        ));
        let mut state = lock(&self.0);
        let approved = state
            .runs
            .get_mut(holder)?
            .plan
            .as_mut()
            .filter(|approved| approved.ends > Instant::now())?;
        approved.left = approved.left.checked_sub(action.requests)?;
        Some(Reservation {
            grants: Arc::clone(self),
            holder: holder.clone(),
            version: approved.version,
            requests: action.requests,
        })
    }

    pub(crate) fn allow_exact(&self, holder: Holder, hash: ActionHash) {
        let mut state = lock(&self.0);
        let exact = &mut state.runs.entry(holder).or_default().exact;
        let now = Instant::now();
        exact.retain(|_, ends| *ends > now);
        exact.insert(hash, deadline(RUN_LIFETIME));
    }

    pub(crate) fn has_exact(&self, holder: Option<&Holder>, hash: ActionHash) -> bool {
        holder
            .and_then(|holder| lock(&self.0).runs.get(holder)?.exact.get(&hash).copied())
            .is_some_and(|ends| ends > Instant::now())
    }

    fn refund(&self, holder: &Holder, version: u64, requests: u32) {
        if let Some(approved) = lock(&self.0)
            .runs
            .get_mut(holder)
            .and_then(|grants| grants.plan.as_mut())
            .filter(|approved| approved.version == version)
        {
            approved.left = approved.left.saturating_add(requests);
        }
    }
}

impl RunGrants {
    fn live_plan(&self) -> Option<&Approved> {
        self.plan
            .as_ref()
            .filter(|approved| approved.ends > Instant::now())
    }
}

/// Requests taken out of a budget. They return to it unless the action starts.
pub(crate) struct Reservation {
    grants: Arc<Grants>,
    holder: Holder,
    version: u64,
    requests: u32,
}

impl Reservation {
    pub(crate) fn spend(mut self) {
        self.requests = 0;
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if self.requests > 0 {
            self.grants
                .refund(&self.holder, self.version, self.requests);
        }
    }
}

/// A moment in the future on a clock that nobody can set back. A duration beyond its range ends
/// now, which is the safe side.
pub(crate) fn deadline(after: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(after).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use rawbyte_core::{
        Actor, ErrorCode,
        id::{IdentityId, ProjectId, RunId},
    };
    use serde_json::Value;

    use super::{Grants, Plan, PlannedChange, RUN_LIFETIME};
    use crate::{
        caller::Holder,
        command::{Action, Effect, Preview},
        fingerprint::ActionHash,
    };

    fn holder() -> Holder {
        let run = RunId::new();
        Holder {
            project: ProjectId::new(),
            run,
            actor: Actor::Agent { run },
        }
    }

    fn send(target: &str) -> Action {
        Action::new(Effect::SendChange, Preview::new("Send.")).target(target)
    }

    fn plan(requests: u32) -> Plan {
        Plan {
            requests,
            ..Plan::default()
        }
    }

    #[tokio::test]
    async fn only_a_person_can_approve_a_plan() {
        let grants = Grants::default();
        let holder = holder();
        let error = grants
            .approve_plan(&holder.actor, holder.clone(), plan(5), RUN_LIFETIME)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::PermissionDenied);
        assert_eq!(grants.requests_left(&holder), 0);
    }

    #[tokio::test]
    async fn a_plan_covers_only_what_it_names() {
        let grants = Grants::default();
        let holder = holder();
        let identity = IdentityId::new();
        let planned = Plan {
            requests: 2,
            identities: [identity].into(),
            changes: [PlannedChange {
                command: "test.send".into(),
                target: "a".into(),
            }]
            .into(),
        };
        grants
            .approve_plan(&Actor::User, holder.clone(), planned, RUN_LIFETIME)
            .unwrap();
        let cover =
            |command: &str, action: &Action| grants.coverage(Some(&holder), command, action);

        assert!(cover("test.send", &send("a")).change);
        assert!(!cover("test.other", &send("a")).change);
        assert!(!cover("test.send", &send("a").target("b")).change);
        assert!(cover("test.send", &send("a").identity(identity)).identity);
        assert!(!cover("test.send", &send("a").identity(IdentityId::new())).identity);
        assert!(cover("test.send", &send("a").requests(2)).within_budget);
        assert!(!cover("test.send", &send("a").requests(3)).within_budget);
        assert_eq!(
            grants.coverage(None, "test.send", &send("a")),
            super::Coverage::default()
        );
    }

    #[tokio::test]
    async fn unused_requests_return_to_the_same_plan_only() {
        let grants = Arc::new(Grants::default());
        let holder = holder();
        let approve = |requests| {
            grants
                .approve_plan(&Actor::User, holder.clone(), plan(requests), RUN_LIFETIME)
                .unwrap();
        };
        approve(3);
        let action = send("a").requests(2);
        drop(grants.reserve(&holder, &action).unwrap());
        assert_eq!(grants.requests_left(&holder), 3);
        grants.reserve(&holder, &action).unwrap().spend();
        assert_eq!(grants.requests_left(&holder), 1);
        assert!(grants.reserve(&holder, &action).is_none());

        approve(3);
        let old = grants.reserve(&holder, &action).unwrap();
        approve(3);
        drop(old);
        assert_eq!(grants.requests_left(&holder), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn grants_end_with_time_run_and_project() {
        let hash = ActionHash::of_input("a.b", &Value::Null);
        let give = || {
            let grants = Grants::default();
            let holder = holder();
            grants.allow_exact(holder.clone(), hash);
            grants
                .approve_plan(&Actor::User, holder.clone(), plan(1), Duration::MAX)
                .unwrap();
            assert!(grants.has_exact(Some(&holder), hash));
            assert_eq!(grants.requests_left(&holder), 1);
            (grants, holder)
        };
        let ended = |grants: &Grants, holder: &Holder| {
            !grants.has_exact(Some(holder), hash) && grants.requests_left(holder) == 0
        };

        let (grants, holder) = give();
        grants.end_run(RunId::new());
        grants.close_project(ProjectId::new());
        assert!(!ended(&grants, &holder));
        grants.end_run(holder.run);
        assert!(ended(&grants, &holder));

        let (grants, holder) = give();
        grants.close_project(holder.project);
        assert!(ended(&grants, &holder));

        let (grants, holder) = give();
        tokio::time::advance(RUN_LIFETIME).await;
        assert!(ended(&grants, &holder));
    }

    #[tokio::test]
    async fn another_actor_in_the_same_run_has_nothing() {
        let grants = Grants::default();
        let holder = holder();
        let hash = ActionHash::of_input("a.b", &Value::Null);
        grants.allow_exact(holder.clone(), hash);
        let other = Holder {
            actor: Actor::Script { name: "x".into() },
            ..holder
        };
        assert!(!grants.has_exact(Some(&other), hash));
        assert!(!grants.has_exact(None, hash));
    }
}
