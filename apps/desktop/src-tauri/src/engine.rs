//! The bridge between the interface and the engine process.
//!
//! The interface can make calls and hear notices. The credential, the address and the process stay
//! inside [`Engine`].

use std::{
    env, io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use rawbyte_core::CommandError;
use rawbyte_protocol::client::{Engine, Launch, Notice, Request};
use serde::Deserialize;
use serde_json::value::RawValue;
use tauri::{AppHandle, Emitter, Manager, State, async_runtime};
use tokio::time::timeout;

use crate::confirm::{self, Confirmations};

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

/// Set once the person has decided to quit, so that the work of quitting starts only once.
#[derive(Default)]
pub(crate) struct Leaving(AtomicBool);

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

/// Runs a command. Some commands ask the person first, in a dialog that the page cannot draw,
/// change or answer.
#[tauri::command]
pub(crate) async fn engine_call(
    app: AppHandle,
    engine: State<'_, Engine>,
    confirmations: State<'_, Confirmations>,
    request: Request,
) -> Result<Box<RawValue>, CommandError> {
    if confirm::is_needed(&request) {
        let forecast = engine.forecast(request.clone()).await?;
        confirmations.ask(&app, &forecast).await?;
    }
    engine.call(request).await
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

/// Closes the engine and then the app. Asks first when work is still running.
///
/// Only a decision of the person leads here. After a crash the engine keeps its work.
pub(crate) fn leave(app: &AppHandle) {
    if app.state::<Leaving>().0.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    async_runtime::spawn(async move {
        let engine = app.state::<Engine>().inner().clone();
        let running = timeout(LOOK_LIMIT, running_work(&engine))
            .await
            .unwrap_or_default();
        if running > 0 && !confirm::quit(&app, running).await {
            app.state::<Leaving>().0.store(false, Ordering::SeqCst);
            return;
        }
        if let Some(window) = app.get_webview_window("main") {
            // Closing files can take a moment, and a window that ignores the person looks broken.
            let _ = window.hide();
        }
        // An engine that does not confirm ends by itself once nothing needs it.
        let _ = timeout(QUIT_LIMIT, engine.quit()).await;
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
    use super::{PROGRAM, count_jobs, program};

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
