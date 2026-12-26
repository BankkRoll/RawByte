//! The bridge between the interface and the engine process.
//!
//! The interface can make calls and hear notices. The credential, the address and the process stay
//! inside [`Engine`].

use std::{
    env, io,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use rawbyte_core::CommandError;
use rawbyte_protocol::client::{Engine, Launch, Notice, Request, Unfinished};
use serde::Deserialize;
use serde_json::value::RawValue;
use tauri::{AppHandle, Emitter, Manager, State, async_runtime};
use tokio::time::{Instant, timeout};

use crate::removal::{self, Pending};

/// The event that carries a [`Notice`] to the interface.
const NOTICE: &str = "engine";
/// A restarted app must be able to come back to running work within this time.
const LINGER: Duration = Duration::from_mins(1);
/// The person can always quit, even when the engine is stuck.
const LOOK_LIMIT: Duration = Duration::from_secs(3);
const QUIT_LIMIT: Duration = Duration::from_secs(30);
const PROGRAM: &str = if cfg!(windows) {
    "rawbyte-engine.exe"
} else {
    "rawbyte-engine"
};

/// A double click on the close button is one decision and not two.
const SECOND_CLOSE: Duration = Duration::from_secs(1);

/// How far the app is on its way to the end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Staying,
    /// It looks whether commands run.
    Looking,
    /// The interface asks the person since then.
    Asking(Instant),
    Closing,
}

impl Phase {
    /// What closing the window leads to.
    fn after_close(self, now: Instant) -> Self {
        match self {
            Self::Staying => Self::Looking,
            // The interface may be broken and show no question, and the person must get out.
            Self::Asking(since) if now.saturating_duration_since(since) >= SECOND_CLOSE => {
                Self::Closing
            }
            Self::Looking | Self::Asking(_) | Self::Closing => self,
        }
    }

    /// What the answer of the person leads to. Without a question it means nothing.
    const fn after_answer(self, quit: bool) -> Self {
        match self {
            Self::Asking(_) if quit => Self::Closing,
            Self::Asking(_) => Self::Staying,
            Self::Staying | Self::Looking | Self::Closing => self,
        }
    }
}

/// Remembers the way to the end, so that each step happens once.
#[derive(Default)]
pub(crate) struct Leaving(Mutex<Phase>);

impl Leaving {
    /// Goes to the next phase, and returns it when it is a new one.
    fn go(&self, next: impl FnOnce(Phase) -> Phase) -> Option<Phase> {
        let mut phase = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let new = next(*phase);
        let is_new = new != *phase;
        *phase = new;
        is_new.then_some(new)
    }
}

/// Starts the engine, or finds the one that a crashed app left running.
pub(crate) fn start(app: &AppHandle) -> tauri::Result<()> {
    let launch = Launch {
        program: program()?,
        data: app.path().app_local_data_dir()?.join("engine"),
        // SECURITY: not the documents folder. Windows and macOS often copy that one to a cloud
        // service, and projects hold passwords and sessions of other people.
        projects: app.path().home_dir()?.join("Rawbyte"),
        linger: LINGER,
    };
    let interface = app.clone();
    let engine = Engine::start(
        async_runtime::handle().inner(),
        launch,
        move |notice: Notice| {
            // Without a window there is nobody to tell, and a new one reads everything again.
            let _ = interface.emit_to("main", NOTICE, &notice);
        },
    );
    app.manage(engine);
    Ok(())
}

/// The engine that was installed beside this program.
///
/// SECURITY: never a name that the system searches for. Another program of that name would receive
/// the credential.
fn program() -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(PROGRAM))
}

/// Runs a command. When a person has to confirm it, the interface hears a notice with the question
/// and the ticket of this call.
#[tauri::command]
pub(crate) async fn engine_call(
    engine: State<'_, Engine>,
    removal: State<'_, Pending>,
    request: Request,
) -> Result<Box<RawValue>, CommandError> {
    let command = request.command.clone();
    let reply = engine.call(request).await?;
    removal.note(&command, reply.get());
    Ok(reply)
}

/// Stops a call of the interface by the ticket that it came with.
///
/// It reaches only calls that this app made. Work of other callers has no ticket here.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub(crate) fn engine_cancel(engine: State<'_, Engine>, ticket: u64) {
    engine.cancel(ticket);
}

/// Describes what a command would do, without doing it.
#[tauri::command]
pub(crate) async fn engine_forecast(
    engine: State<'_, Engine>,
    request: Request,
) -> Result<Box<RawValue>, CommandError> {
    engine.forecast(request).await
}

/// Whether the engine can be used, in the form of a notice.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub(crate) fn engine_state(engine: State<'_, Engine>) -> Notice {
    Notice::State(engine.state().borrow().clone())
}

/// Tries to start the engine again after it gave up.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub(crate) fn engine_retry(engine: State<'_, Engine>) {
    engine.retry();
}

/// Takes the person's answer to [`Notice::Leaving`].
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub(crate) fn quit_answer(app: AppHandle, leaving: State<'_, Leaving>, quit: bool) {
    if leaving.go(|phase| phase.after_answer(quit)) == Some(Phase::Closing) {
        close(&app);
    }
}

/// Closes the app because the person closed its window. Asks first when work is still running, and
/// a second close goes without an answer.
///
/// Only a decision of the person leads here. After a crash the engine keeps its work.
pub(crate) fn leave(app: &AppHandle) {
    let next = app
        .state::<Leaving>()
        .go(|phase| phase.after_close(Instant::now()));
    match next {
        Some(Phase::Looking) => {
            async_runtime::spawn(look(app.clone()));
        }
        Some(Phase::Closing) => close(app),
        _ => {}
    }
}

async fn look(app: AppHandle) {
    let engine = app.state::<Engine>().inner().clone();
    let running = timeout(LOOK_LIMIT, running_work(&engine))
        .await
        .unwrap_or_default();
    let is_asking = running > 0
        && app
            .emit_to("main", NOTICE, &Notice::Leaving(Unfinished { running }))
            .is_ok();
    let next = if is_asking {
        Phase::Asking(Instant::now())
    } else {
        Phase::Closing
    };
    app.state::<Leaving>().go(|_| next);
    if !is_asking {
        close(&app);
    }
}

/// Closes the engine and then the app.
fn close(app: &AppHandle) {
    let app = app.clone();
    async_runtime::spawn(async move {
        if let Some(window) = app.get_webview_window("main") {
            // Closing files can take a moment, and a window that ignores the person looks broken.
            let _ = window.hide();
        }
        let engine = app.state::<Engine>().inner().clone();
        // An engine that does not confirm ends by itself once nothing needs it.
        let has_ended = matches!(timeout(QUIT_LIMIT, engine.quit()).await, Ok(Ok(())));
        if has_ended && app.state::<Pending>().is_set() {
            if let Some(window) = app.get_webview_window("main") {
                // It would otherwise write its settings again.
                let _ = window.destroy();
            }
            let own = app.clone();
            let _ = async_runtime::spawn_blocking(move || removal::remove_settings(&own)).await;
        }
        app.exit(0);
    });
}

#[derive(Deserialize)]
struct JobReply {
    data: Jobs,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

#[derive(Deserialize)]
struct Job {
    command: String,
}

/// Counts the running commands. An engine that does not answer has no work that could be saved.
async fn running_work(engine: &Engine) -> usize {
    let Ok(input) = RawValue::from_string("{}".to_owned()) else {
        return 0;
    };
    let request = Request {
        command: "job.list".to_owned(),
        input,
        project: None,
        operation: None,
        ticket: None,
    };
    engine
        .call(request)
        .await
        .map_or(0, |reply| count_jobs(reply.get()))
}

fn count_jobs(reply: &str) -> usize {
    serde_json::from_str::<JobReply>(reply).map_or(0, |reply| {
        let is_work = |job: &&Job| job.command != "job.list";
        reply.data.jobs.iter().filter(is_work).count()
    })
}

#[cfg(test)]
mod tests {
    use tokio::time::Instant;

    use super::{Leaving, PROGRAM, Phase, SECOND_CLOSE, count_jobs, program};

    #[test]
    fn closing_twice_quits_and_an_answer_needs_a_question() {
        let start = Instant::now();
        let leaving = Leaving::default();
        assert_eq!(leaving.go(|phase| phase.after_answer(true)), None);
        let looking = leaving.go(|phase| phase.after_close(start));
        assert_eq!(looking, Some(Phase::Looking));
        assert_eq!(leaving.go(|phase| phase.after_close(start)), None);
        assert_eq!(leaving.go(|phase| phase.after_answer(true)), None);

        let asking = Phase::Asking(start);
        assert_eq!(asking.after_close(start), asking, "a double click");
        assert_eq!(asking.after_close(start + SECOND_CLOSE), Phase::Closing);
        assert_eq!(asking.after_answer(true), Phase::Closing);
        assert_eq!(asking.after_answer(false), Phase::Staying);
        assert_eq!(Phase::Closing.after_answer(false), Phase::Closing);
    }

    #[test]
    fn the_engine_is_only_looked_for_beside_the_app() {
        let program = program().unwrap();
        assert!(program.is_absolute());
        assert!(program.ends_with(PROGRAM));
        assert_eq!(program.parent(), std::env::current_exe().unwrap().parent());
    }

    #[test]
    fn listing_the_work_does_not_count_as_work() {
        let reply = |jobs: &str| format!(r#"{{"data":{{"jobs":[{jobs}]}},"summary":"x"}}"#);
        let list = r#"{"command":"job.list","state":"running"}"#;
        let scan = r#"{"command":"scan.run","state":"running"}"#;
        assert_eq!(count_jobs(&reply("")), 0);
        assert_eq!(count_jobs(&reply(list)), 0);
        assert_eq!(count_jobs(&reply(&format!("{list},{scan}"))), 1);
        assert_eq!(count_jobs("damaged"), 0);
    }
}
