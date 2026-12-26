//! The state that all commands share, and the steps that open and close a project.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
    time::Duration,
};

use rawbyte_commands::{Caller, Shared, events::Event as Change};
use rawbyte_core::{
    Actor, CommandError, ErrorCode,
    id::{ProjectId, RunId},
};
use rawbyte_keychain::Keychain;
use rawbyte_protocol::message::{Event, Topic};
use rawbyte_store::{
    Project, StoreError,
    library::{self, FoundProject, ProjectInfo},
};
use tokio::{
    sync::broadcast::{self, error::RecvError},
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{
    allowed::AllowedFolder,
    capture::{Capture, CaptureFolder, Trusted},
    controls::Controls,
    isolated::Isolated,
    kept::Kept,
    leftovers::Places,
    log::Log,
    record::{OpenProject, Slot},
    replay::send::Replay,
    settings::{Confirmed, SettingsFolder},
    storage::StorageError,
};

/// Events that a slow client may fall behind. After that it is told to read everything again.
const EVENTS: usize = 256;

/// How long the commands of a project may take to stop when it closes.
const JOBS_LIMIT: Duration = Duration::from_secs(10);

/// Folders of the engine.
#[derive(Clone)]
pub(crate) struct Folders {
    pub(crate) data: PathBuf,
    pub(crate) projects: PathBuf,
}

impl Folders {
    pub(crate) fn heads(&self) -> PathBuf {
        self.data.join("heads")
    }

    pub(crate) fn settings(&self) -> PathBuf {
        self.data.join("scopes")
    }

    pub(crate) fn allowed(&self) -> PathBuf {
        self.data.join("allowed")
    }

    pub(crate) fn captures(&self) -> PathBuf {
        self.data.join("captures")
    }

    pub(crate) fn installation(&self) -> PathBuf {
        self.data.join("installation")
    }

    /// Only the sandbox uses it.
    pub(crate) fn runs(&self) -> PathBuf {
        self.data.join("runs")
    }

    pub(crate) fn leftovers(&self) -> Places {
        Places {
            authority: self.data.join("authority"),
            projects: self.projects.clone(),
        }
    }
}

pub(crate) struct Engine {
    pub(crate) controls: Arc<Controls>,
    pub(crate) shared: Shared,
    pub(crate) installation: Arc<OpenProject>,
    pub(crate) open: Slot,
    pub(crate) settings: SettingsFolder,
    allowed: AllowedFolder,
    pub(crate) capture: Capture,
    pub(crate) capture_settings: CaptureFolder,
    pub(crate) folders: Folders,
    pub(crate) log: Arc<Log>,
    pub(crate) keychain: Arc<dyn Keychain>,
    pub(crate) isolated: Isolated,
    pub(crate) kept: Kept,
    pub(crate) replay: Replay,
    /// Held by every step that opens, closes, moves or renames a project or changes its scope, so
    /// two of them never overlap.
    pub(crate) changing: tokio::sync::Mutex<()>,
    /// Cancelled when the engine should end.
    pub(crate) quit: CancellationToken,
    events: broadcast::Sender<Event>,
}

/// Runs a change to its end, also when the command that waits for it is stopped. Half a change
/// would leave the gate, the open project and the files apart.
pub(crate) async fn to_the_end<T: Send + 'static>(
    change: impl Future<Output = Result<T, CommandError>> + Send + 'static,
) -> Result<T, CommandError> {
    tokio::spawn(change).await.unwrap_or_else(|_| Err(broken()))
}

/// Runs file work on a thread that may block.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|_| Err(broken()))
}

fn broken() -> CommandError {
    CommandError::before_send(ErrorCode::Internal, "The engine failed.")
}

pub(crate) fn conflict(reason: &'static str) -> CommandError {
    CommandError::before_send(ErrorCode::Conflict, reason)
}

fn missing() -> CommandError {
    CommandError::before_send(ErrorCode::NotFound, "There is no such project.")
}

impl Engine {
    pub(crate) fn new(
        folders: Folders,
        controls: Arc<Controls>,
        installation: Arc<OpenProject>,
        log: Arc<Log>,
        keychain: Arc<dyn Keychain>,
        isolated: Isolated,
        trusted: Box<dyn Trusted>,
    ) -> Self {
        let shared = Shared::default();
        // Nobody can answer before the app has connected.
        shared.set_attended(false);
        let trusted: Arc<dyn Trusted> = trusted.into();
        let replay = Replay::new(
            controls.gate(),
            folders.leftovers().authority,
            Arc::clone(&trusted),
        );
        Self {
            controls,
            shared,
            installation,
            open: Arc::new(RwLock::new(None)),
            settings: SettingsFolder(folders.settings()),
            allowed: AllowedFolder::new(folders.allowed()),
            capture: Capture::new(trusted),
            capture_settings: CaptureFolder(folders.captures()),
            folders,
            log,
            keychain,
            isolated,
            kept: Kept::default(),
            replay,
            changing: tokio::sync::Mutex::new(()),
            quit: CancellationToken::new(),
            events: broadcast::channel(EVENTS).0,
        }
    }

    pub(crate) fn announce(&self, topic: Topic) {
        // Nobody listens while no app is connected.
        let _ = self.events.send(Event::Changed { topic });
    }

    /// Passes on what the command layer reports about confirmations and rules, until it is gone.
    pub(crate) async fn relay(self: Arc<Self>) {
        let mut changes = self.shared.events.subscribe();
        loop {
            let (approvals, rules) = match changes.recv().await {
                Ok(Change::Approvals(_)) => (true, false),
                Ok(Change::Rules(_)) => (false, true),
                // Every call is a job. The connection reports those that matter, because a client
                // that lists the jobs after each report would cause the next one.
                Ok(Change::Jobs(_) | Change::Questions(_)) => (false, false),
                Err(RecvError::Lagged(_)) => (true, true),
                Err(RecvError::Closed) => return,
            };
            if approvals {
                self.announce(Topic::Approvals);
            }
            if rules {
                self.announce(Topic::Rules);
                self.keep_rules().await;
            }
        }
    }

    pub(crate) async fn clear_old_bytes(self: Arc<Self>) {
        self.kept.expire().await;
    }

    async fn keep_rules(self: &Arc<Self>) {
        let Some(open) = self.current() else { return };
        let engine = Arc::clone(self);
        // It cannot fail: a problem is in the log.
        let _ = blocking(move || {
            let is_closed = || open.closing.is_cancelled();
            engine
                .allowed
                .save(open.id(), &engine.shared.rules, &engine.log, is_closed);
            Ok(())
        })
        .await;
    }

    pub(crate) fn listen(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Turns a storage failure into a reply, and keeps the cause in the log when the reply does
    /// not name it.
    pub(crate) fn failed(&self, what: &str, error: &StorageError) -> CommandError {
        let reply = CommandError::from(error);
        if reply.code == ErrorCode::Internal {
            self.log.write(what, error);
        }
        reply
    }

    fn store_failed(&self, what: &str, error: StoreError) -> CommandError {
        self.failed(what, &StorageError::Store(error))
    }

    /// The open project.
    pub(crate) fn current(&self) -> Option<Arc<OpenProject>> {
        self.open
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set_current(&self, project: Option<Arc<OpenProject>>) {
        *self.open.write().unwrap_or_else(PoisonError::into_inner) = project;
    }

    /// The open project, when the call is about it.
    pub(crate) fn project(&self, caller: &Caller) -> Result<Arc<OpenProject>, CommandError> {
        self.current()
            .filter(|open| open.id() == caller.project())
            .filter(|open| !open.closing.is_cancelled())
            .ok_or_else(|| conflict("This project is not open.").with_next("Open the project."))
    }

    /// The record that a caller's actions go to.
    pub(crate) fn record(&self, caller: &Caller) -> Result<Arc<OpenProject>, CommandError> {
        if caller.project() == self.installation.id() {
            Ok(Arc::clone(&self.installation))
        } else {
            self.project(caller)
        }
    }

    // Finding projects. These functions block.

    pub(crate) fn list(&self, deleted: bool) -> Result<Vec<FoundProject>, CommandError> {
        let found = if deleted {
            library::list_deleted(&self.folders.projects)
        } else {
            library::list(&self.folders.projects)
        };
        found.map_err(|error| self.store_failed("the projects cannot be listed", error))
    }

    /// Finds a project by its identity. Folder names are never taken from a caller.
    pub(crate) fn find(
        &self,
        id: ProjectId,
        deleted: bool,
    ) -> Result<(PathBuf, ProjectInfo), CommandError> {
        let mut matching = self
            .list(deleted)?
            .into_iter()
            .filter_map(|found| Some((found.folder, found.info.ok()?)))
            .filter(|(_, info)| info.id == id);
        let first = matching.next().ok_or_else(missing)?;
        if matching.next().is_some() {
            return Err(conflict("Two folders contain the same project.")
                .with_next("Move one of them out of the projects folder."));
        }
        Ok(first)
    }

    pub(crate) fn is_open(&self, id: ProjectId) -> bool {
        self.current().is_some_and(|open| open.id() == id)
    }

    /// Whether a command runs, so that the engine is needed without an app.
    pub(crate) fn is_working(&self) -> bool {
        self.is_working_besides(None)
    }

    /// Whether a command other than this one runs.
    pub(crate) fn is_working_besides(&self, own: Option<RunId>) -> bool {
        let open = self.current().map(|open| open.id());
        [Some(self.installation.id()), open]
            .into_iter()
            .flatten()
            .any(|project| {
                let everyone = Caller::new(Actor::User, project);
                let jobs = self.shared.jobs.active(&everyone);
                jobs.iter().any(|job| Some(job.id()) != own)
            })
    }

    fn require_closed(&self, id: ProjectId) -> Result<(), CommandError> {
        if self.is_open(id) {
            Err(conflict("The project is open.").with_next("Close the project first."))
        } else {
            Ok(())
        }
    }

    // Changing projects. Every caller holds `changing`.

    /// Opens a project and enforces the scope that a person confirmed for it. The text explains
    /// a scope that could not be used.
    pub(crate) async fn open_project(
        self: &Arc<Self>,
        id: ProjectId,
        actor: &Actor,
    ) -> Result<(Arc<OpenProject>, Option<&'static str>), CommandError> {
        if let Some(open) = self.current() {
            return Err(if open.id() == id {
                conflict("The project is already open.")
            } else {
                conflict("Another project is open.").with_next("Close it first.")
            });
        }
        let engine = Arc::clone(self);
        let (open, confirmed) = blocking(move || {
            let (folder, _) = engine.find(id, false)?;
            let open = OpenProject::open(
                move || Project::open(&folder),
                &engine.folders.heads(),
                &engine.log,
            )
            .map_err(|error| engine.failed("the project cannot be opened", &error))?;
            // Another project of the same name could take the place of this one until now.
            if open.id() != id {
                return Err(conflict("The project changed while it was opened."));
            }
            engine
                .allowed
                .restore(id, &engine.shared.rules, &engine.log);
            Ok((open, engine.settings.load(id)))
        })
        .await?;
        let mut problem = None;
        let confirmed = confirmed.unwrap_or_else(|error| {
            self.log.write("the confirmed scope cannot be read", &error);
            problem = Some("The confirmed scope could not be read, so nothing is in scope.");
            Confirmed::default()
        });
        let open = Arc::new(open);
        self.enforce(id, actor, &confirmed)?;
        self.set_current(Some(Arc::clone(&open)));
        tokio::spawn(Arc::clone(&open).verify(Arc::clone(&self.log)));
        Ok((open, problem))
    }

    /// Gives scope and limits to the gate. Returns how many connections it closed.
    pub(crate) fn enforce(
        &self,
        id: ProjectId,
        actor: &Actor,
        confirmed: &Confirmed,
    ) -> Result<usize, CommandError> {
        let scope = confirmed.scope.build()?;
        self.controls
            .apply(actor, id, scope, confirmed.limits.into())
            .map_err(|error| {
                CommandError::before_send(ErrorCode::PermissionDenied, format!("{error}."))
            })
    }

    /// Closes the open project after its commands have stopped.
    pub(crate) async fn close_project(self: &Arc<Self>, id: ProjectId) -> Result<(), CommandError> {
        let open = self
            .current()
            .filter(|open| open.id() == id)
            .ok_or_else(|| conflict("This project is not open."))?;
        // Traffic ends first, so nothing arrives that could no longer be stored.
        self.controls.clear();
        self.stop_capture().await;
        open.closing.cancel();
        self.shared.jobs.cancel_project(id);
        self.shared.approvals.close_project(id);
        self.shared.questions.close_project(id);
        self.shared.grants.close_project(id);
        let everyone = Caller::new(Actor::User, id);
        for job in self.shared.jobs.active(&everyone) {
            if timeout(JOBS_LIMIT, job.result()).await.is_err() {
                self.log
                    .write("a command did not stop in time", &job.command());
            }
        }
        // Last, because a command that just ended could still have added one.
        let engine = Arc::clone(self);
        let kept = blocking(move || {
            engine.allowed.close(id, &engine.shared.rules, &engine.log);
            Ok(())
        });
        if let Err(error) = kept.await {
            self.log.write("the allowed rules were not kept", &error);
        }
        self.shared.history.close_project(id);
        self.kept.close_project(id);
        self.replay.client().close_idle();
        self.set_current(None);
        open.storage
            .close()
            .await
            .map_err(|error| self.failed("the project was not closed cleanly", &error))
    }

    /// Renames a project that is open or not.
    pub(crate) async fn rename_project(
        self: &Arc<Self>,
        id: ProjectId,
        expected: String,
        name: String,
    ) -> Result<(), CommandError> {
        let changed = || conflict("Someone else renamed the project first.");
        if let Some(open) = self.current().filter(|open| open.id() == id) {
            if open.name() != expected {
                return Err(changed());
            }
            let new = name.clone();
            open.storage
                .write(move |project, _| project.rename(&new))
                .await
                .map_err(|error| self.failed("the project cannot be renamed", &error))?;
            open.set_name(&name);
            return Ok(());
        }
        let engine = Arc::clone(self);
        blocking(move || {
            let (folder, info) = engine.find(id, false)?;
            if info.name != expected {
                return Err(changed());
            }
            let rename = |folder: &Path| {
                let mut project = Project::open(folder)?;
                project.rename(&name)?;
                project.close()
            };
            rename(&folder)
                .map_err(|error| engine.store_failed("the project cannot be renamed", error))
        })
        .await
    }

    /// Archives, deletes or brings back a closed project.
    pub(crate) async fn move_project(
        self: &Arc<Self>,
        id: ProjectId,
        step: Step,
    ) -> Result<(), CommandError> {
        self.require_closed(id)?;
        let engine = Arc::clone(self);
        blocking(move || {
            let (folder, info) = engine.find(id, step == Step::Restore)?;
            let done = match (step, info.archived) {
                (Step::Archive, None) => library::archive(&folder),
                (Step::Unarchive, Some(_)) => library::unarchive(&folder),
                (Step::Archive, Some(_)) => return Err(conflict("The project is archived.")),
                (Step::Unarchive, None) => return Err(conflict("The project is not archived.")),
                (Step::Delete, _) => library::delete(&folder).map(drop),
                (Step::Restore, _) => {
                    if engine.find(id, false).is_ok() {
                        return Err(conflict("The project is already in the list."));
                    }
                    library::restore_deleted(&folder).map(drop)
                }
            };
            done.map_err(|error| engine.store_failed("the project cannot be moved", error))
        })
        .await
    }

    /// Deletes a project that was deleted before, with everything the engine kept about it.
    pub(crate) async fn erase_project(
        self: &Arc<Self>,
        id: ProjectId,
        expected: String,
        actor: Actor,
    ) -> Result<(), CommandError> {
        let engine = Arc::clone(self);
        blocking(move || {
            let (folder, info) = engine.find(id, true)?;
            if info.name != expected {
                return Err(conflict("Another project took its place."));
            }
            library::delete_forever(&folder, &actor)
                .map_err(|error| engine.store_failed("the project cannot be deleted", error))?;
            engine.forget(id);
            Ok(())
        })
        .await
    }

    /// Removes everything the engine kept about a project that is gone from the disk.
    pub(crate) fn forget(&self, id: ProjectId) {
        // A project of the same identity can still exist as an active copy.
        if self.find(id, false).is_ok() {
            return;
        }
        for result in [
            self.settings.remove(id),
            self.allowed.remove(id),
            self.capture_settings.remove(id),
            crate::files::remove(&self.folders.heads().join(id.to_string())),
        ] {
            if let Err(error) = result {
                self.log.write("a kept file cannot be removed", &error);
            }
        }
    }
}

/// One way to move a project. Each has another one that reverses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Archive,
    Unarchive,
    Delete,
    Restore,
}

impl Step {
    pub(crate) const fn reverse(self) -> Self {
        match self {
            Self::Archive => Self::Unarchive,
            Self::Unarchive => Self::Archive,
            Self::Delete => Self::Restore,
            Self::Restore => Self::Delete,
        }
    }

    /// The state of the project after this step.
    pub(crate) const fn result(self) -> &'static str {
        match self {
            Self::Archive => "archived",
            Self::Unarchive => "active",
            Self::Delete => "deleted",
            Self::Restore => "listed",
        }
    }
}
