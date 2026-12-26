//! Start, life and end of the engine.
//!
//! Start: the start message, the lock that allows one engine, the redactor, the record of the
//! installation, the gate, the commands and only then the channel. If a part cannot start, the
//! engine says so and ends. It never runs without one.
//!
//! End: no new connections, running commands stop and are recorded, the project closes, the last
//! answers go out, the record of the installation closes and the lock is released.

use std::{sync::Arc, time::Duration};

use rawbyte_commands::{Executor, Limits, Parts};
use rawbyte_keychain::SystemKeychain;
use rawbyte_protocol::{
    PROTOCOL, frame,
    start::{MAX_START, Report, Start},
    transport::Listener,
};
use rawbyte_store::{Project, library};
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt},
    time::{sleep, timeout},
};

use crate::{
    commands::catalog,
    controls::Controls,
    engine::{Engine, Folders},
    files::private_folder,
    instance::{Claim, Instance},
    isolated::{Isolated, own_folder},
    log::Log,
    policy::{EnginePolicy, KnownSecrets},
    record::{ActivityFiles, OpenProject},
    server::Server,
    storage::StorageError,
};

/// The app sends the start message at once. Without it the engine was not started by an app.
const START_LIMIT: Duration = Duration::from_secs(10);
/// How long a new engine waits for its app.
const FIRST_CONNECTION: Duration = Duration::from_secs(30);
/// How long running commands may take to stop.
const STOP_LIMIT: Duration = Duration::from_secs(10);
/// How often an engine without an app looks whether work still runs.
const LOOK: Duration = Duration::from_millis(500);

/// Why the engine does not run.
type Reason = &'static str;

struct Running {
    instance: Instance,
    engine: Arc<Engine>,
    executor: Executor,
    server: Arc<Server>,
    listener: Listener,
}

enum Prepared {
    Ready(Box<Running>),
    Elsewhere(String),
}

/// Runs the engine until it is not needed any more. Returns whether it started.
pub async fn run(mut input: impl AsyncRead + Unpin, mut output: impl AsyncWrite + Unpin) -> bool {
    let Ok(Ok(start)) = timeout(START_LIMIT, frame::receive::<Start>(&mut input, MAX_START)).await
    else {
        // There is nobody to tell.
        return false;
    };
    let linger = Duration::from_millis(start.linger_ms);
    let (report, running) = match prepare(start).await {
        Ok(Prepared::Ready(running)) => {
            let address = running.listener.address().to_owned();
            (Report::Ready { address }, Some(running))
        }
        Ok(Prepared::Elsewhere(address)) => (Report::Running { address }, None),
        Err(reason) => {
            let reason = reason.to_owned();
            (Report::Failed { reason }, None)
        }
    };
    let told =
        frame::send(&mut output, &report, MAX_START).await.is_ok() && output.flush().await.is_ok();
    drop((input, output));
    let Some(running) = running else {
        return false;
    };
    // An app that is already gone cannot connect.
    live(*running, linger, told).await;
    true
}

async fn prepare(start: Start) -> Result<Prepared, Reason> {
    if start.protocol != PROTOCOL {
        return Err("The app and the engine have different versions. Install Rawbyte again.");
    }
    if !start.data.is_absolute() || !start.projects.is_absolute() {
        return Err("The data folders must be full paths.");
    }
    let folders = Folders {
        data: start.data,
        projects: start.projects,
    };
    let own = folders.clone();
    let claim = tokio::task::spawn_blocking(move || {
        for folder in [
            &own.data,
            &own.heads(),
            &own.settings(),
            &own.allowed(),
            &own.installation(),
        ] {
            private_folder(folder).map_err(|_| "The data folder cannot be created.")?;
        }
        std::fs::create_dir_all(&own.projects)
            .map_err(|_| "The projects folder cannot be created.")?;
        Instance::claim(&own.data).map_err(|_| "Another engine is running and does not answer.")
    })
    .await
    .unwrap_or(Err("The engine failed."))?;
    let instance = match claim {
        Claim::Ours(instance) => instance,
        Claim::Running(address) => return Ok(Prepared::Elsewhere(address)),
    };

    let secrets = Arc::new(KnownSecrets::default());
    secrets.set_connection(&start.credential.reveal());
    if secrets.clean("").is_none() {
        return Err("Secrets could not be protected in the activity record.");
    }
    let log = Arc::new(Log::new(&folders.data, Arc::clone(&secrets)));
    let installation = {
        let (folders, log) = (folders.clone(), Arc::clone(&log));
        tokio::task::spawn_blocking(move || {
            open_installation(&folders, &log).map_err(|error| {
                log.write("the record of the installation cannot be opened", &error);
                "The activity record cannot be opened. The cause is in the engine log."
            })
        })
        .await
        .unwrap_or(Err("The engine failed."))?
    };
    let controls = Controls::start(&folders.data).map_err(|_| "The gate cannot start.")?;
    let controls = Arc::new(controls);
    let engine = Arc::new(Engine::new(
        folders.clone(),
        Arc::clone(&controls),
        Arc::clone(&installation),
        Arc::clone(&log),
        Arc::new(SystemKeychain::new()),
        open_isolated(&folders, &log).await?,
    ));
    let catalog = catalog(&engine).map_err(|error| {
        log.write("a command cannot be registered", &error);
        "A command is defined wrongly. The cause is in the engine log."
    })?;
    let executor = Executor::new(Parts {
        registry: catalog.registry,
        shared: engine.shared.clone(),
        policy: Arc::new(EnginePolicy(controls)),
        redactor: Arc::<KnownSecrets>::clone(&secrets),
        sink: Arc::new(ActivityFiles {
            installation: Arc::clone(&installation),
            open: Arc::clone(&engine.open),
            log: Arc::clone(&log),
        }),
        limits: Limits::default(),
    });
    let listener = Listener::bind(&folders.data).map_err(|error| {
        log.write("the channel cannot be opened", &error);
        "The channel for the app cannot be opened."
    })?;
    instance.publish(listener.address()).map_err(|error| {
        log.write("the address cannot be saved", &error);
        "The data folder cannot be written."
    })?;
    tokio::spawn(installation.verify(Arc::clone(&log)));
    tokio::spawn(Arc::clone(&engine).relay());
    let server = Server::new(
        start.credential,
        Arc::clone(&engine),
        executor.clone(),
        catalog.routes,
        secrets,
    );
    Ok(Prepared::Ready(Box::new(Running {
        instance,
        engine,
        executor,
        server: Arc::new(server),
        listener,
    })))
}

/// Opens the project that holds the record of actions outside projects, or creates it.
///
/// A record that exists but cannot be opened is an error. Starting an empty one instead would
/// hide what the old one says.
fn open_installation(folders: &Folders, log: &Arc<Log>) -> Result<Arc<OpenProject>, StorageError> {
    let parent = folders.installation();
    let found = library::list(&parent)?;
    let existing = found.into_iter().next().map(|project| project.folder);
    let open = move || match existing {
        Some(folder) => Project::open(&folder),
        None => Project::create(&parent, "Installation"),
    };
    OpenProject::open(open, &folders.heads(), log).map(Arc::new)
}

/// Programs from outside need a sandbox. The engine also runs without one, and then refuses them.
async fn open_isolated(folders: &Folders, log: &Arc<Log>) -> Result<Isolated, Reason> {
    let programs = own_folder().map_err(|error| {
        log.write("the folder of the program is not known", &error);
        "The folder of the program is not known. Install Rawbyte again."
    })?;
    Ok(Isolated::open(&folders.runs(), &programs, Arc::clone(log)).await)
}

async fn live(running: Running, linger: Duration, told: bool) {
    let Running {
        instance,
        engine,
        executor,
        server,
        listener,
    } = running;
    let accepting = {
        let server = Arc::clone(&server);
        tokio::spawn(async move { server.run(listener).await })
    };
    if told {
        tokio::select! {
            () = engine.quit.cancelled() => {}
            () = not_needed(&engine, &server, linger) => {}
        }
    }
    if let Err(error) = instance.withdraw() {
        engine.log.write("the address cannot be removed", &error);
    }
    server.close();
    // The channel closes with this task.
    let _ = accepting.await;
    engine.controls.clear();
    let (stopped, ()) = tokio::join!(executor.shutdown(STOP_LIMIT), engine.isolated.close());
    if !stopped {
        engine.log.write(
            "commands did not stop in time",
            &"their end is not recorded",
        );
    }
    if let Some(open) = engine.current() {
        // The reason of a failure is in the log.
        let _ = engine.close_project(open.id()).await;
    }
    engine.installation.closing.cancel();
    server.closed().await;
    if let Err(error) = engine.installation.storage.close().await {
        engine
            .log
            .write("the record of the installation was not closed", &error);
    }
    drop(instance);
}

/// Completes when no app is connected and nothing runs for a while.
async fn not_needed(engine: &Engine, server: &Server, linger: Duration) {
    let mut presence = server.presence();
    if timeout(
        FIRST_CONNECTION,
        presence.wait_for(|presence| presence.ever),
    )
    .await
    .is_err()
    {
        return;
    }
    loop {
        if presence
            .wait_for(|presence| !presence.connected)
            .await
            .is_err()
        {
            return;
        }
        while engine.is_working() {
            sleep(LOOK).await;
        }
        let returned = timeout(linger, presence.wait_for(|presence| presence.connected)).await;
        if returned.is_err() && !engine.is_working() {
            return;
        }
    }
}
