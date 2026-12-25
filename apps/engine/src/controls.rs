//! The one place that can change what the gate allows.
//!
//! SECURITY: [`Control`] can widen scope, raise limits and resume traffic. It never leaves this
//! module. Everything else gets the few functions below, and each one that loosens something needs
//! the actor of the connection that asked.
//!
//! No part of the engine listens on a network port yet. One that does must be given its port by a
//! function here that calls [`Control::protect_port`] before the listener accepts anything, so
//! that a target can never make Rawbyte send requests to itself.

use std::{
    io,
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

use rawbyte_core::{Actor, Timestamp, id::ProjectId};
use rawbyte_gate::{
    Control, Explanation, Gate, Limits, NotAPerson, Query, ResumeError, Scope, Setup, StartState,
    StopStore, Stopped, SystemResolver, Target,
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
    /// Project whose scope the gate enforces, with that scope.
    active: Mutex<Option<(ProjectId, Scope)>>,
}

impl Controls {
    /// Starts the gate with an empty scope. It needs a Tokio runtime.
    pub(crate) fn start(folder: &Path) -> Result<Self, rawbyte_gate::gate::NoRuntime> {
        let (gate, control) = Gate::start(Setup {
            scope: Scope::default(),
            limits: Limits::default(),
            resolver: Box::new(SystemResolver),
            store: Box::new(StopFile(SavedFlag::new(folder.join("stopped")))),
        })?;
        Ok(Self {
            gate,
            control,
            active: Mutex::new(None),
        })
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

    /// Closes every connection to a target now, and keeps new ones closed.
    pub(crate) fn stop(&self) -> Stopped {
        self.gate.stop()
    }

    /// Allows traffic again.
    pub(crate) fn resume(&self, actor: &Actor) -> Result<(), ResumeError> {
        self.control.resume(actor)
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
