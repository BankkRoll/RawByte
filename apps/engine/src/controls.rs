//! The one place that can change what the gate allows.
//!
//! SECURITY: [`Control`] can widen scope, raise limits and resume traffic. It never leaves this
//! module. Everything else gets the few functions below, and each one that loosens something needs
//! the actor of the connection that asked.
//!
//! The proxy gets [`Gate`] and [`Browsing`], which exists once and protects the port of the listener
//! before it accepts anything, so that a target can never make Rawbyte send requests to itself.

use std::{
    io,
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use rawbyte_commands::rule::Place;

use rawbyte_core::{Actor, Timestamp, id::ProjectId};
use rawbyte_gate::{
    Browsing, Control, Explanation, Gate, Limits, NotAPerson, Query, ResumeError, Scope, Setup,
    StartState, StopStore, Stopped, SystemResolver, Target,
};
use rawbyte_store::SavedFlag;

struct StopFile(SavedFlag);

impl StopStore for StopFile {
    fn load(&self) -> io::Result<Option<bool>> {
        self.0.load()
    }

    fn save(&self, stopped: bool) -> io::Result<()> {
        self.0.save(stopped)
    }
}

pub(crate) struct Controls {
    gate: Gate,
    control: Control,
    /// The right to browse for the person. Only the proxy uses it.
    browsing: Arc<Browsing>,
    /// Project whose scope the gate enforces, with that scope.
    active: Mutex<Option<(ProjectId, Scope)>>,
    /// Counts every stop, so that a decision to resume never undoes a later one.
    stops: AtomicU64,
}

/// The gate could not be started.
#[derive(Debug)]
pub(crate) struct NoGate;

/// Why traffic stays stopped.
#[derive(Debug)]
pub(crate) enum StaysStopped {
    /// Someone stopped it again after the person decided to resume.
    StoppedAgain,
    /// The gate refused.
    Gate(ResumeError),
}

impl Controls {
    /// Starts the gate with an empty scope. It needs a Tokio runtime.
    pub(crate) fn start(folder: &Path) -> Result<Self, NoGate> {
        let (gate, control) = Gate::start(Setup {
            scope: Scope::default(),
            limits: Limits::default(),
            resolver: Box::new(SystemResolver),
            store: Box::new(StopFile(SavedFlag::new(folder.join("stopped")))),
        })
        .map_err(|_| NoGate)?;
        let browsing = Arc::new(control.take_browsing().ok_or(NoGate)?);
        Ok(Self {
            gate,
            control,
            browsing,
            active: Mutex::new(None),
            stops: AtomicU64::new(0),
        })
    }

    /// Opens connections in scope. It cannot change what is allowed.
    pub(crate) const fn gate(&self) -> &Gate {
        &self.gate
    }

    /// Opens connections for the browser of the person.
    ///
    /// SECURITY: give it to the proxy and to nothing else. It leaves the scope.
    pub(crate) const fn browsing(&self) -> &Arc<Browsing> {
        &self.browsing
    }

    fn active(&self) -> MutexGuard<'_, Option<(ProjectId, Scope)>> {
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Enforces the scope and limits of a project from now on. Returns how many connections were
    /// closed because the new scope does not allow them.
    pub(crate) fn apply(
        &self,
        actor: &Actor,
        project: ProjectId,
        scope: Scope,
        limits: Limits,
    ) -> Result<usize, NotAPerson> {
        let mut active = self.active();
        self.control.set_limits(actor, limits)?;
        let closed = self.control.set_scope(actor, scope.clone())?;
        *active = Some((project, scope));
        Ok(closed)
    }

    /// Allows nothing until another project is applied.
    pub(crate) fn clear(&self) {
        let mut active = self.active();
        // Only the engine's own shutdown and close paths come here, and an empty scope can only
        // tighten.
        let _ = self.control.set_scope(&Actor::User, Scope::default());
        *active = None;
    }

    /// Whether the scope of this project allows a URL. Anything unclear is not allowed.
    pub(crate) fn in_scope(&self, project: ProjectId, url: &str) -> bool {
        let Ok((target, path)) = Target::from_url(url) else {
            return false;
        };
        self.active().as_ref().is_some_and(|(active, scope)| {
            *active == project
                && scope
                    .check_request(&target, &path, Timestamp::now())
                    .into_result()
                    .is_ok()
        })
    }

    /// Scheme, host and port of a URL as the gate compares them.
    pub(crate) fn place(url: &str) -> Option<Place> {
        let (target, _) = Target::from_url(url).ok()?;
        target.to_string().parse().ok()
    }

    /// Closes every connection to a target now, and keeps new ones closed.
    pub(crate) fn stop(&self) -> Stopped {
        // Counted first, so that a resume that runs at the same time sees it or comes earlier.
        self.stops.fetch_add(1, Ordering::SeqCst);
        self.gate.stop()
    }

    /// How often traffic was stopped since the start.
    pub(crate) fn stops(&self) -> u64 {
        self.stops.load(Ordering::SeqCst)
    }

    /// Allows traffic again, unless it was stopped after the person decided. `stops` is the
    /// count at that time.
    pub(crate) fn resume(&self, actor: &Actor, stops: u64) -> Result<(), StaysStopped> {
        if self.stops() != stops {
            return Err(StaysStopped::StoppedAgain);
        }
        self.control.resume(actor).map_err(StaysStopped::Gate)?;
        if self.stops() != stops {
            // A stop came while the gate resumed. Which of the two was last is unknown.
            let _ = self.gate.stop();
            return Err(StaysStopped::StoppedAgain);
        }
        Ok(())
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.gate.is_stopped()
    }

    /// Whether traffic was stopped at the start only because the saved state could not be read.
    pub(crate) fn has_unreadable_state(&self) -> bool {
        matches!(self.control.start_state(), StartState::Unreadable(_))
    }

    pub(crate) fn open_connections(&self) -> usize {
        self.gate.open_connections()
    }

    pub(crate) fn used_requests(&self) -> u64 {
        self.gate.used_requests()
    }

    pub(crate) fn has_reduced_checks(&self) -> bool {
        self.gate.has_reduced_checks()
    }

    pub(crate) async fn explain(&self, query: &Query) -> Explanation {
        self.gate.explain(query).await
    }

    /// Tries to connect the way a tool would, for tests of the rules above.
    #[cfg(test)]
    pub(crate) async fn try_connect(&self, url: &str) -> Result<(), rawbyte_gate::GateError> {
        let (target, _) =
            Target::from_url(url).map_err(|_| rawbyte_gate::GateError::WrongConnection)?;
        self.gate
            .connect(&target, rawbyte_gate::TestKind::Manual)
            .await
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_core::Actor;

    use super::{Controls, StaysStopped};

    #[tokio::test]
    async fn a_stop_after_the_decision_wins() {
        let folder = crate::testing::Folder::new();
        let controls = Controls::start(folder.path()).unwrap();
        let _ = controls.stop();
        let decided = controls.stops();
        let _ = controls.stop();
        let result = controls.resume(&Actor::User, decided);
        assert!(matches!(result, Err(StaysStopped::StoppedAgain)));
        assert!(controls.is_stopped());
        controls.resume(&Actor::User, controls.stops()).unwrap();
        assert!(!controls.is_stopped());
    }
}
