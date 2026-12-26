//! Limits how often one caller may ask a person.
//!
//! People who are asked too often stop reading. A caller that keeps asking for refused things is
//! therefore stopped, and only a person can let it ask again.

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::Duration,
};

use rawbyte_core::{
    Actor, CommandError, ErrorCode, Timestamp,
    id::{ProjectId, RunId},
};
use tokio::time::Instant;

use crate::{ActionHash, Caller, lock};

/// Refusals within [`WINDOW`] after which a caller may not ask any more. An allowed question in
/// between changes nothing, because a harmless one would be an easy way around the pause.
pub(crate) const MAX_DECLINES: usize = 3;

/// New questions that one caller may open within [`WINDOW`].
pub(crate) const MAX_ASKED: usize = 20;

/// Period that the limits apply to. A refused action is not asked again within it.
pub(crate) const WINDOW: Duration = Duration::from_mins(10);

type Key = (ProjectId, Actor);

#[derive(Default)]
struct Recent {
    asked: VecDeque<Instant>,
    declined: VecDeque<(Instant, Option<ActionHash>)>,
    paused: Option<Timestamp>,
}

impl Recent {
    fn forget_old(&mut self) {
        let now = Instant::now();
        let is_old = |then: Instant| now.saturating_duration_since(then) >= WINDOW;
        self.asked.retain(|asked| !is_old(*asked));
        self.declined.retain(|(when, _)| !is_old(*when));
    }
}

/// Counts questions and refusals per caller.
#[derive(Default)]
pub(crate) struct Pace(Mutex<HashMap<Key, Recent>>);

fn key(caller: &Caller) -> Key {
    (caller.project(), caller.actor().clone())
}

impl Pace {
    /// Counts one more question, or refuses it. The action is missing for a question that allows
    /// nothing.
    pub(crate) fn admit(
        &self,
        caller: &Caller,
        action: Option<ActionHash>,
    ) -> Result<(), CommandError> {
        if caller.is_person() {
            return Ok(());
        }
        let mut callers = lock(&self.0);
        let recent = callers.entry(key(caller)).or_default();
        if recent.paused.is_some() {
            return Err(paused());
        }
        recent.forget_old();
        if action.is_some() && recent.declined.iter().any(|(_, hash)| *hash == action) {
            return Err(CommandError::before_send(
                ErrorCode::ApprovalInvalid,
                "A person declined this action a short time ago.",
            )
            .with_next("Do not repeat it. Choose another approach or ask for guidance."));
        }
        if recent.asked.len() >= MAX_ASKED {
            return Err(CommandError::before_send(
                ErrorCode::LimitReached,
                "A person was asked too often in a short time.",
            )
            .with_next("Go on with work that needs no answer, and ask fewer questions later."));
        }
        recent.asked.push_back(Instant::now());
        Ok(())
    }

    /// Counts a refusal. Closing a question is one too.
    pub(crate) fn declined(&self, caller: &Caller, action: Option<ActionHash>) {
        if caller.is_person() {
            return;
        }
        let mut callers = lock(&self.0);
        let recent = callers.entry(key(caller)).or_default();
        recent.forget_old();
        recent.declined.push_back((Instant::now(), action));
        if recent.declined.len() >= MAX_DECLINES && recent.paused.is_none() {
            recent.paused = Some(Timestamp::now());
        }
    }

    /// Callers that may not ask at the moment, and since when.
    pub(crate) fn paused(&self, project: ProjectId) -> Vec<(Actor, Timestamp)> {
        let mut paused: Vec<_> = lock(&self.0)
            .iter()
            .filter(|((owner, _), _)| *owner == project)
            .filter_map(|((_, actor), recent)| Some((actor.clone(), recent.paused?)))
            .collect();
        paused.sort_unstable_by_key(|(_, since)| *since);
        paused
    }

    /// Lets a caller ask again. Returns whether it was paused.
    pub(crate) fn resume(&self, project: ProjectId, actor: &Actor) -> bool {
        lock(&self.0)
            .get_mut(&(project, actor.clone()))
            .is_some_and(|recent| {
                recent.declined.clear();
                recent.paused.take().is_some()
            })
    }

    /// Forgets the agent of a run. An outside client stays paused, because it could otherwise
    /// start a new run to go on asking.
    pub(crate) fn end_run(&self, run: RunId) {
        lock(&self.0).retain(|(_, actor), _| *actor != Actor::Agent { run });
    }

    pub(crate) fn close_project(&self, project: ProjectId) {
        lock(&self.0).retain(|(owner, _), _| *owner != project);
    }
}

fn paused() -> CommandError {
    CommandError::before_send(
        ErrorCode::PermissionDenied,
        "A person declined several times in a short time, so asking is paused.",
    )
    .with_next("Go on with work that needs no answer. Only a person can end the pause.")
}

#[cfg(test)]
mod tests {
    use rawbyte_core::{
        Actor, ErrorCode,
        id::{ClientId, ProjectId, RunId},
    };

    use super::{MAX_ASKED, MAX_DECLINES, Pace, WINDOW};
    use crate::{ActionHash, Caller};

    fn agent() -> Caller {
        Caller::new(Actor::Agent { run: RunId::new() }, ProjectId::new())
    }

    #[tokio::test(start_paused = true)]
    async fn asking_too_often_is_refused_for_a_while() {
        let pace = Pace::default();
        let caller = agent();
        for _ in 0..MAX_ASKED {
            pace.admit(&caller, None).unwrap();
        }
        assert_eq!(
            pace.admit(&caller, None).unwrap_err().code,
            ErrorCode::LimitReached
        );
        pace.admit(&agent(), None).unwrap();
        tokio::time::advance(WINDOW).await;
        pace.admit(&caller, None).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn refusals_in_a_short_time_pause_a_caller_until_a_person_resumes_it() {
        let pace = Pace::default();
        let caller = agent();
        let decline = |times| (0..times).for_each(|_| pace.declined(&caller, None));
        decline(MAX_DECLINES - 1);
        tokio::time::advance(WINDOW).await;
        decline(MAX_DECLINES - 1);
        pace.admit(&caller, None).unwrap();
        decline(1);
        assert!(pace.admit(&caller, None).is_err());
        tokio::time::advance(WINDOW * 100).await;
        assert!(pace.admit(&caller, None).is_err());
        assert_eq!(pace.paused(caller.project()).len(), 1);
        assert!(pace.resume(caller.project(), caller.actor()));
        assert!(!pace.resume(caller.project(), caller.actor()));
        pace.admit(&caller, None).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_declined_action_is_not_asked_again_for_a_while() {
        let pace = Pace::default();
        let caller = agent();
        let action = |text| Some(ActionHash::of_input(text, &serde_json::Value::Null, None));
        pace.declined(&caller, action("a"));
        let error = pace.admit(&caller, action("a")).unwrap_err();
        assert_eq!(error.code, ErrorCode::ApprovalInvalid);
        pace.admit(&caller, action("b")).unwrap();
        pace.admit(&agent(), action("a")).unwrap();
        tokio::time::advance(WINDOW).await;
        pace.admit(&caller, action("a")).unwrap();
    }

    #[tokio::test]
    async fn a_new_run_does_not_end_the_pause_of_an_outside_client() {
        let pace = Pace::default();
        let actor = Actor::McpClient {
            client: ClientId::new(),
        };
        let run = RunId::new();
        let first = Caller::new(actor.clone(), ProjectId::new()).in_run(run);
        (0..MAX_DECLINES).for_each(|_| pace.declined(&first, None));
        pace.end_run(run);
        let second = Caller::new(actor, first.project()).in_run(RunId::new());
        assert!(pace.admit(&second, None).is_err());
    }
}
