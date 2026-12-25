//! Running calls: identity, progress, cancellation and result.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use rawbyte_core::{
    CommandError, ErrorCode, RetrySafety, SentState,
    id::{ActionId, ApprovalId, ProjectId, RunId},
};
use serde::Serialize;
use tokio::sync::{broadcast, watch};
use tokio_util::sync::CancellationToken;

use crate::{Caller, Response, lock};

/// Progress events kept for a slow listener. Older ones are dropped, so a listener that stops
/// reading can neither fill memory nor slow the job down.
const QUEUE: usize = 64;

/// Jobs that one caller may have at the same time.
const MAX_ACTIVE: usize = 256;

/// Finished jobs that can still be looked up.
const MAX_FINISHED: usize = 256;

/// How far a job is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    /// Counts up by one, so a gap shows that events were dropped.
    pub sequence: u64,
    /// Fixed name of the current step.
    pub stage: &'static str,
    /// Finished units.
    pub done: u64,
    /// All units, when known.
    pub total: Option<u64>,
}

/// What a job is doing.
#[derive(Clone, Debug)]
pub enum JobState {
    /// Working out what would happen.
    Preparing,
    /// A person has to answer.
    WaitingForPerson(ApprovalId),
    /// Doing the work.
    Running,
    /// Done, with its result.
    Finished(Arc<Result<Response, CommandError>>),
}

pub(crate) struct Job {
    id: RunId,
    action: ActionId,
    command: &'static str,
    caller: Caller,
    cancel: CancellationToken,
    state: watch::Sender<JobState>,
    latest: watch::Sender<Option<Progress>>,
    events: broadcast::Sender<Progress>,
    forced: AtomicBool,
}

impl Job {
    pub(crate) const fn id(&self) -> RunId {
        self.id
    }

    pub(crate) const fn action(&self) -> ActionId {
        self.action
    }

    pub(crate) const fn caller(&self) -> &Caller {
        &self.caller
    }

    pub(crate) const fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }

    pub(crate) fn enter(&self, state: JobState) {
        self.state.send_replace(state);
    }

    pub(crate) fn mark_forced(&self) {
        self.forced.store(true, Ordering::Relaxed);
    }

    fn is_finished(&self) -> bool {
        matches!(*self.state.borrow(), JobState::Finished(_))
    }
}

/// A running or finished call that its owner can watch and stop.
#[derive(Clone)]
pub struct JobHandle(Arc<Job>);

impl JobHandle {
    pub(crate) const fn new(job: Arc<Job>) -> Self {
        Self(job)
    }

    /// Identifies the job.
    pub fn id(&self) -> RunId {
        self.0.id
    }

    /// Name of the command.
    pub fn command(&self) -> &'static str {
        self.0.command
    }

    /// What the job is doing now.
    pub fn state(&self) -> JobState {
        self.0.state.borrow().clone()
    }

    /// Last reported progress.
    pub fn latest_progress(&self) -> Option<Progress> {
        *self.0.latest.borrow()
    }

    /// Listens to progress from now on.
    pub fn progress(&self) -> ProgressEvents {
        ProgressEvents {
            events: self.0.events.subscribe(),
            state: self.0.state.subscribe(),
        }
    }

    /// Asks the job to stop. It is always allowed and safe to repeat.
    pub fn cancel(&self) {
        self.0.cancel.cancel();
    }

    /// Whether the command ignored a request to stop and had to be dropped.
    pub fn was_forced(&self) -> bool {
        self.0.forced.load(Ordering::Relaxed)
    }

    /// Waits for the result.
    pub async fn result(&self) -> Result<Response, CommandError> {
        let mut state = self.0.state.subscribe();
        let finished = state
            .wait_for(|state| matches!(state, JobState::Finished(_)))
            .await;
        match finished.as_deref() {
            Ok(JobState::Finished(result)) => result.as_ref().clone(),
            _ => Err(lost()),
        }
    }

    /// Waits until the job is past preparing.
    #[cfg(any(test, feature = "contract"))]
    pub(crate) async fn started(&self) {
        let mut state = self.0.state.subscribe();
        let _ = state
            .wait_for(|state| matches!(state, JobState::Running | JobState::Finished(_)))
            .await;
    }
}

/// The task that ran the job disappeared, so nobody knows how far it got.
pub(crate) fn lost() -> CommandError {
    CommandError {
        code: ErrorCode::Internal,
        reason: "The engine stopped working on this command.".into(),
        sent: SentState::Unknown,
        retry: RetrySafety::Unsafe,
        next: Some("Check the activity record before trying again.".into()),
    }
}

/// One item from a progress listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressUpdate {
    /// A new event.
    Event(Progress),
    /// The listener was too slow and this many events were dropped.
    Missed(u64),
}

/// Progress of one job.
pub struct ProgressEvents {
    events: broadcast::Receiver<Progress>,
    state: watch::Receiver<JobState>,
}

impl ProgressEvents {
    /// Waits for the next event. Returns `None` when the job is finished and nothing is left.
    ///
    /// Dropping the future loses no event.
    pub async fn next(&mut self) -> Option<ProgressUpdate> {
        let finished = self
            .state
            .wait_for(|state| matches!(state, JobState::Finished(_)));
        let received = tokio::select! {
            biased;
            received = self.events.recv() => received,
            _ = finished => return None,
        };
        match received {
            Ok(event) => Some(ProgressUpdate::Event(event)),
            Err(broadcast::error::RecvError::Lagged(count)) => Some(ProgressUpdate::Missed(count)),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    }
}

/// What a running command can see and do.
pub struct Context {
    job: Arc<Job>,
    cancel: CancellationToken,
}

impl Context {
    pub(crate) const fn new(job: Arc<Job>, cancel: CancellationToken) -> Self {
        Self { job, cancel }
    }

    /// Who called.
    pub fn caller(&self) -> &Caller {
        &self.job.caller
    }

    /// Identifies this call as a job.
    pub fn job(&self) -> RunId {
        self.job.id
    }

    /// Identifies this call in the activity record.
    pub fn action(&self) -> ActionId {
        self.job.action
    }

    /// Completes when the command should stop, because someone cancelled it or its time is over.
    pub async fn cancelled(&self) {
        self.cancel.cancelled().await;
    }

    /// Whether the command should stop.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Token for passing to work that must stop with this command.
    pub fn cancel_token(&self) -> CancellationToken {
        self.cancel.child_token()
    }

    /// Reports progress. It never waits.
    ///
    /// The stage is fixed text, so progress can carry neither a secret nor target content.
    pub fn progress(&self, stage: &'static str, done: u64, total: Option<u64>) {
        let mut event = None;
        self.job.latest.send_modify(|latest| {
            let sequence = latest.map_or(1, |last| last.sequence.saturating_add(1));
            *latest = Some(Progress {
                sequence,
                stage,
                done,
                total,
            });
            event = *latest;
        });
        if let Some(event) = event {
            // Without a listener there is nobody to tell.
            let _ = self.job.events.send(event);
        }
    }
}

#[derive(Default)]
struct State {
    all: HashMap<RunId, Arc<Job>>,
    finished: VecDeque<RunId>,
}

/// Running jobs and the last finished ones.
#[derive(Default)]
pub struct Jobs(Mutex<State>);

impl Jobs {
    /// Finds a job that this caller started. A person can find every job in the project.
    pub fn find(&self, caller: &Caller, id: RunId) -> Result<JobHandle, CommandError> {
        lock(&self.0)
            .all
            .get(&id)
            .filter(|job| caller.controls(&job.caller))
            .map(|job| JobHandle(Arc::clone(job)))
            .ok_or_else(|| CommandError::before_send(ErrorCode::NotFound, "There is no such job."))
    }

    /// Running jobs that this caller can control, oldest first.
    pub fn active(&self, caller: &Caller) -> Vec<JobHandle> {
        let mut active: Vec<_> = lock(&self.0)
            .all
            .values()
            .filter(|job| caller.controls(&job.caller) && !job.is_finished())
            .map(|job| JobHandle(Arc::clone(job)))
            .collect();
        active.sort_unstable_by_key(JobHandle::id);
        active
    }

    /// Stops every job that belongs to a run.
    pub fn cancel_run(&self, run: RunId) {
        self.cancel_where(|job| job.caller.run() == Some(run));
    }

    /// Stops every job in a project.
    pub fn cancel_project(&self, project: ProjectId) {
        self.cancel_where(|job| job.caller.project() == project);
    }

    fn cancel_where(&self, matches: impl Fn(&Job) -> bool) {
        for job in lock(&self.0).all.values().filter(|job| matches(job)) {
            job.cancel.cancel();
        }
    }

    pub(crate) fn create(
        &self,
        command: &'static str,
        caller: Caller,
        cancel: CancellationToken,
    ) -> Result<Arc<Job>, CommandError> {
        let mut state = lock(&self.0);
        let active = state
            .all
            .values()
            .filter(|job| job.caller.actor() == caller.actor() && !job.is_finished())
            .count();
        if active >= MAX_ACTIVE {
            return Err(CommandError::before_send(
                ErrorCode::LimitReached,
                "Too many commands are running.",
            )
            .with_next("Wait for a running command or stop one."));
        }
        let job = Arc::new(Job {
            id: RunId::new(),
            action: ActionId::new(),
            command,
            caller,
            cancel,
            state: watch::channel(JobState::Preparing).0,
            latest: watch::channel(None).0,
            events: broadcast::channel(QUEUE).0,
            forced: AtomicBool::new(false),
        });
        state.all.insert(job.id, Arc::clone(&job));
        Ok(job)
    }

    pub(crate) fn finish(&self, job: &Job, result: Result<Response, CommandError>) {
        let mut state = lock(&self.0);
        job.enter(JobState::Finished(Arc::new(result)));
        state.finished.push_back(job.id);
        if state.finished.len() > MAX_FINISHED
            && let Some(oldest) = state.finished.pop_front()
        {
            state.all.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rawbyte_core::{Actor, ErrorCode, id::ProjectId, id::RunId};
    use tokio_util::sync::CancellationToken;

    use super::{Context, Jobs, MAX_ACTIVE, MAX_FINISHED, ProgressUpdate, QUEUE, lost};
    use crate::Caller;

    fn caller() -> Caller {
        Caller::new(Actor::Agent { run: RunId::new() }, ProjectId::new())
    }

    #[tokio::test]
    async fn a_slow_listener_loses_old_events_and_is_told() {
        let jobs = Jobs::default();
        let owner = caller();
        let token = CancellationToken::new();
        let job = jobs.create("a.b", owner.clone(), token.clone()).unwrap();
        let handle = jobs.find(&owner, job.id()).unwrap();
        let mut events = handle.progress();
        let context = Context::new(Arc::clone(&job), token);
        let sent = QUEUE as u64 + 10;
        for done in 1..=sent {
            context.progress("Sending", done, Some(sent));
        }
        jobs.finish(&job, Err(lost()));

        assert_eq!(events.next().await, Some(ProgressUpdate::Missed(10)));
        let mut received = Vec::new();
        while let Some(ProgressUpdate::Event(event)) = events.next().await {
            received.push(event.sequence);
        }
        assert_eq!(received, (11..=sent).collect::<Vec<_>>());
        assert_eq!(handle.latest_progress().unwrap().done, sent);
        assert_eq!(events.next().await, None);
    }

    #[test]
    fn other_callers_cannot_find_a_job() {
        let jobs = Jobs::default();
        let owner = caller();
        let job = jobs
            .create("a.b", owner.clone(), CancellationToken::new())
            .unwrap();
        assert!(jobs.find(&owner, job.id()).is_ok());
        assert!(
            jobs.find(&Caller::new(Actor::User, owner.project()), job.id())
                .is_ok()
        );
        let stranger = Caller::new(Actor::Agent { run: RunId::new() }, owner.project());
        let hidden = jobs.find(&stranger, job.id()).err().unwrap();
        assert_eq!(hidden, jobs.find(&owner, RunId::new()).err().unwrap());
        assert_eq!(hidden.code, ErrorCode::NotFound);
        assert!(jobs.active(&stranger).is_empty());
    }

    #[test]
    fn active_and_finished_jobs_are_bounded() {
        let jobs = Jobs::default();
        let owner = caller();
        let create = || jobs.create("a.b", owner.clone(), CancellationToken::new());
        let running: Vec<_> = (0..MAX_ACTIVE).map(|_| create().unwrap()).collect();
        assert_eq!(create().err().unwrap().code, ErrorCode::LimitReached);
        assert!(
            jobs.create("a.b", caller(), CancellationToken::new())
                .is_ok()
        );

        for job in &running {
            jobs.finish(job, Err(lost()));
        }
        let extra = create().unwrap();
        jobs.finish(&extra, Err(lost()));
        assert_eq!(super::lock(&jobs.0).finished.len(), MAX_FINISHED);
        assert!(jobs.find(&owner, running[0].id()).is_err());
        assert!(jobs.find(&owner, extra.id()).is_ok());
    }

    #[test]
    fn ending_a_run_or_project_cancels_its_jobs() {
        let jobs = Jobs::default();
        let (one, two) = (caller(), caller());
        let first = jobs
            .create("a.b", one.clone(), CancellationToken::new())
            .unwrap();
        let second = jobs
            .create("a.b", two.clone(), CancellationToken::new())
            .unwrap();
        jobs.cancel_run(one.run().unwrap());
        assert!(first.cancel_token().is_cancelled());
        assert!(!second.cancel_token().is_cancelled());
        jobs.cancel_project(two.project());
        assert!(second.cancel_token().is_cancelled());
    }
}
