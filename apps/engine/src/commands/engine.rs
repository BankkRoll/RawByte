//! The engine itself: status, the stop switch and the end.

use rawbyte_core::id::ProjectId;
use rawbyte_gate::ResumeError;
use rawbyte_protocol::PROTOCOL;

use super::{prelude::*, shapes::RecordCheck};
use crate::controls::StaysStopped;

/// What the engine is doing.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct StatusOutput {
    /// Engine version.
    version: String,
    /// Protocol version.
    protocol: u32,
    /// Whether target traffic is stopped.
    stopped: bool,
    /// Whether traffic was stopped at the start because the saved state could not be read.
    stop_state_unreadable: bool,
    /// The open project.
    project: Option<OpenedProject>,
    /// Open connections to targets.
    open_connections: u64,
    /// Requests counted against the budget since the engine started.
    used_requests: u64,
    /// Whether a proxy looks up names itself, so that addresses cannot be checked.
    reduced_checks: bool,
    /// Record of actions outside projects.
    record: RecordCheck,
}

/// The open project in short.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct OpenedProject {
    /// Identifier.
    id: ProjectId,
    /// Name.
    name: String,
}

pub(crate) struct Status(pub(crate) Arc<Engine>);

impl Command for Status {
    type Input = NoInput;
    type Work = ();
    type Output = StatusOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "engine.status",
            "Show whether traffic is stopped and which project is open.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("Show the state of the engine."), ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<StatusOutput>, CommandError> {
        let controls = &self.0.controls;
        let stopped = controls.is_stopped();
        let output = StatusOutput {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            protocol: PROTOCOL,
            stopped,
            stop_state_unreadable: controls.has_unreadable_state(),
            project: self.0.current().map(|open| OpenedProject {
                id: open.id(),
                name: open.name(),
            }),
            open_connections: count(controls.open_connections()),
            used_requests: controls.used_requests(),
            reduced_checks: controls.has_reduced_checks(),
            record: self.0.installation.state().into(),
        };
        let summary = if stopped {
            "Target traffic is stopped."
        } else {
            "Target traffic is allowed within scope."
        };
        Ok(Outcome::new(output, summary))
    }
}

/// Result of a change to the stop switch.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SwitchOutput {
    /// Whether target traffic is stopped now.
    stopped: bool,
    /// Connections that were closed.
    closed: u64,
}

pub(crate) struct Stop(pub(crate) Arc<Engine>);

impl Command for Stop {
    type Input = NoInput;
    type Work = ();
    type Output = SwitchOutput;

    /// A Write command and not a Sensitive one: it must also work when the disk is full and no
    /// record can be written first.
    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.stop",
            "Stop all target traffic and the capture now.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo("Closed connections stay closed. A person can resume traffic.")
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        let preview = Preview::new(
            "Close every connection to a target, end the capture and outside programs, and refuse new \
             ones.",
        );
        let action = Action::new(Effect::ChangeLocal, preview).tightens(true);
        Ok((action, ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<SwitchOutput>, CommandError> {
        // It runs right here and not on another thread, because it must not wait for a free one.
        let stopped = self.0.controls.stop();
        self.0.isolated.stop();
        // What was asked before the stop must not be allowed by a click after it.
        self.0.shared.approvals.close_all();
        self.0.shared.approvals.forget_answers();
        // Every connection is closed by now. This also closes the port and completes the records.
        self.0.stop_capture().await;
        let outcome = Outcome::new(
            SwitchOutput {
                stopped: true,
                closed: count(stopped.closed),
            },
            "Target traffic is stopped.",
        );
        Ok(match stopped.saved {
            Ok(()) => outcome,
            Err(error) => {
                self.0.log.write("the stop switch was not saved", &error);
                outcome.warning(
                    "Traffic is stopped, but this could not be saved. After a restart it is \
                     allowed again.",
                )
            }
        })
    }
}

pub(crate) struct Resume(pub(crate) Arc<Engine>);

impl Command for Resume {
    type Input = NoInput;
    /// How often traffic had been stopped when the person looked.
    type Work = u64;
    type Output = SwitchOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.resume",
            "Allow target traffic within scope again.",
            PermissionClass::Sensitive,
            Risk::Passive,
        )
        .tool("traffic_resume")
        .cannot_undo("Traffic that was sent cannot be taken back. You can stop it again.")
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, u64), CommandError> {
        // Read before the state, so that a stop in between makes the answer invalid.
        let stops = self.0.controls.stops();
        let now = if self.0.controls.is_stopped() {
            "stopped"
        } else {
            "allowed within scope"
        };
        let preview = Preview::new("Allow connections to targets in scope again.");
        let action = Action::new(Effect::ChangeControls, preview)
            .difference(Difference::changed(
                "Target traffic",
                now,
                "allowed within scope",
            ))
            .body(stops.to_string());
        Ok((action, stops))
    }

    async fn run(&self, stops: u64, _: Context) -> Result<Outcome<SwitchOutput>, CommandError> {
        self.0
            .controls
            .resume(&CONFIRMED_BY, stops)
            .map_err(|error| {
                let code = match &error {
                    StaysStopped::Gate(ResumeError::NotAPerson(_)) => ErrorCode::PermissionDenied,
                    StaysStopped::StoppedAgain | StaysStopped::Gate(ResumeError::StoppedAgain) => {
                        ErrorCode::Conflict
                    }
                    StaysStopped::Gate(ResumeError::NotSaved(cause)) => {
                        self.0.log.write("the stop switch was not saved", cause);
                        ErrorCode::Internal
                    }
                };
                CommandError::before_send(code, "Traffic stays stopped.")
                    .with_next("Try again, or check that the disk is not full.")
            })?;
        let output = SwitchOutput {
            stopped: false,
            closed: 0,
        };
        Ok(Outcome::new(
            output,
            "Target traffic is allowed within scope.",
        ))
    }
}

/// Result of quitting.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct QuitOutput {
    /// Whether the engine is closing.
    closing: bool,
}

pub(crate) struct Quit(pub(crate) Arc<Engine>);

impl Command for Quit {
    type Input = NoInput;
    type Work = ();
    type Output = QuitOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "engine.quit",
            "Stop everything and close the engine.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Running work ends. Starting Rawbyte again starts a new engine.")
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        let preview = Preview::new("Stop running work, close the project and end the engine.");
        Ok((Action::new(Effect::ChangeLocal, preview), ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<QuitOutput>, CommandError> {
        // The shutdown waits for running commands, so this result still reaches the app.
        self.0.quit.cancel();
        Ok(Outcome::new(
            QuitOutput { closing: true },
            "The engine is closing.",
        ))
    }
}
