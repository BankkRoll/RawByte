//! Prepares runs, and proves that the network is closed before the first one.

use std::{
    ffi::OsString,
    fs, io,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};

use tokio::{task::spawn_blocking, time::sleep};

use crate::{
    Credential, Isolation, Limits, Outcome, Part, PathError, Program, StartError, StopReason, Task,
    folder::{Budget, Mode, Root, RunFolder},
    helper::{
        self,
        check::{self, Listener},
    },
    path::{Names, open_inside, open_program},
    run::{self, FREE_SPACE_FLOOR, Guard, Prepared, Run, Stop},
    system,
    task::{Place, Places},
};

/// How long a proof counts when it depends on services that can stop.
const PROOF_WITH_EXIT: Duration = Duration::from_secs(30);

/// What the engine decides once.
#[derive(Clone, Debug)]
pub struct Setup {
    /// Folder for the private folders of runs. Only this crate may use it. It is created if it
    /// does not exist, and what a crashed engine left there is deleted.
    pub folder: PathBuf,
    /// The helper program that ships with Rawbyte.
    pub helper: PathBuf,
}

/// Starts programs in isolation.
#[derive(Clone, Debug)]
pub struct Sandbox(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    root: Root,
    helper: PathBuf,
    proofs: tokio::sync::Mutex<Proofs>,
    running: Mutex<Running>,
}

#[derive(Debug, Default)]
struct Running {
    /// Every run from the first step of its start on.
    stops: Vec<Weak<Stop>>,
    closed: Option<StopReason>,
}

#[derive(Debug, Default)]
struct Proofs {
    helper: bool,
    without_exit: bool,
    with_exit: Option<Instant>,
}

impl Sandbox {
    /// Opens the folder for runs and cleans up after a crash.
    pub async fn open(setup: Setup) -> Result<Self, StartError> {
        blocking(move || {
            Ok(Self(Arc::new(Inner {
                root: Root::open(&setup.folder)?,
                helper: setup.helper,
                proofs: tokio::sync::Mutex::default(),
                running: Mutex::default(),
            })))
        })
        .await
    }

    /// Proves the isolation with a real attempt, and says what it covers on this system.
    ///
    /// The interface can show this before a person installs a tool.
    pub async fn isolation(&self) -> Result<Isolation, StartError> {
        self.prove(false).await?;
        self.prove(true).await?;
        Ok(system::isolation())
    }

    /// Starts a program. Nothing of it runs if any part of the isolation is missing.
    ///
    /// Dropping the future or the returned [`Run`] ends the program.
    pub async fn start(&self, task: Task) -> Result<Run, StartError> {
        task.check()?;
        let guard = self.admit()?;
        if let Some(way) = &task.way {
            way.check().await?;
        }
        self.prove(task.way.is_some()).await?;
        self.start_unproven(task, guard).await
    }

    /// Ends every run that is active or starting now. New ones can still start.
    pub fn stop_all(&self, reason: StopReason) {
        self.running().stop(reason);
    }

    /// Ends every run, refuses new ones for good, and waits until no process and no file of a run
    /// is left. Says whether that happened within `patience`.
    ///
    /// A [`Finished`](crate::Finished) that someone still holds keeps its files.
    pub async fn close(&self, patience: Duration) -> bool {
        const TICK: Duration = Duration::from_millis(10);
        {
            let mut running = self.running();
            running.closed.get_or_insert(StopReason::Shutdown);
            running.stop(StopReason::Shutdown);
        }
        let since = Instant::now();
        while self.0.root.is_in_use() {
            if since.elapsed() >= patience {
                return false;
            }
            sleep(TICK).await;
        }
        true
    }

    /// Makes a new run known before it starts, so that a stop can reach it at any time.
    fn admit(&self) -> Result<Guard, StartError> {
        let mut running = self.running();
        if let Some(reason) = running.closed {
            return Err(StartError::Stopped(reason));
        }
        let stop = Arc::default();
        running.stops.retain(|stop| stop.strong_count() > 0);
        running.stops.push(Arc::downgrade(&stop));
        Ok(Guard(stop))
    }

    fn running(&self) -> MutexGuard<'_, Running> {
        self.0
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    async fn start_unproven(&self, task: Task, guard: Guard) -> Result<Run, StartError> {
        guard.0.check()?;
        let inner = Arc::clone(&self.0);
        let way = task.way.clone();
        let limits = task.limits;
        let prepared = blocking(move || inner.prepare(task)).await?;
        let serving = match way {
            None => None,
            Some(way) => {
                let endpoint = system::Endpoint::open(prepared.folder()).map_err(|error| {
                    StartError::missing(Part::Network, "the way to the exit cannot open", error)
                })?;
                Some(way.serve(endpoint, limits.connections))
            }
        };
        run::start(prepared, serving, guard).await
    }

    /// Lets the helper try to reach a listener outside, and refuses if it can.
    async fn prove(&self, with_exit: bool) -> Result<(), StartError> {
        let mut proofs = self.0.proofs.lock().await;
        if !proofs.helper {
            let helper = self.0.helper.clone();
            blocking(move || helper::verify(&helper)).await?;
            proofs.helper = true;
        }
        let is_proven = if with_exit {
            proofs
                .with_exit
                .is_some_and(|time| time.elapsed() < PROOF_WITH_EXIT)
        } else {
            proofs.without_exit
        };
        if is_proven {
            return Ok(());
        }
        let no_helper = |error: io::Error| {
            StartError::missing(
                Part::Helper,
                "the helper program of the sandbox is missing or does not start",
                error,
            )
        };
        let helper = self.0.helper.clone();
        let listener = blocking(move || Listener::start(&helper).map_err(no_helper)).await?;
        let mut task = Task::new(Program::copied(&self.0.helper))
            .argument(check::ATTEMPT)
            .argument(listener.tcp.to_string())
            .argument(listener.udp.to_string())
            .limits(Limits {
                wall_time: Duration::from_secs(20),
                ..Limits::default()
            });
        if with_exit {
            let credential = Credential::new().map_err(no_helper)?;
            task = task.way(crate::Way::new(credential, Arc::new(check::Closed)));
        }
        let finished = self.start_unproven(task, self.admit()?).await?.wait().await;
        let received = blocking(move || listener.finish().map_err(no_helper)).await?;
        if let Outcome::Stopped { reason } = finished.outcome {
            return Err(StartError::Stopped(reason));
        }
        if received
            || finished.outcome
                != (Outcome::Exited {
                    code: check::BLOCKED,
                })
        {
            return Err(StartError::missing(
                Part::Network,
                "a test program in the sandbox could not be kept away from the network",
                io::Error::other(format!("{:?}, reached: {received}", finished.outcome)),
            )
            .with_fix(system::NETWORK_FIX));
        }
        if with_exit {
            proofs.with_exit = Some(Instant::now());
        } else {
            proofs.without_exit = true;
        }
        Ok(())
    }
}

impl Running {
    fn stop(&self, reason: StopReason) {
        for stop in self.stops.iter().filter_map(Weak::upgrade) {
            stop.set(reason);
        }
    }
}

impl Inner {
    /// Copies everything into a new private folder.
    fn prepare(&self, task: Task) -> Result<Prepared, StartError> {
        let folder = self.root.create()?;
        system::prepare(&folder)?;
        let free = system::free_space(folder.path()).map_err(StartError::Folder)?;
        let needed = FREE_SPACE_FLOOR
            .saturating_add(task.limits.disk_bytes)
            .saturating_add(task.limits.copied_bytes.min(FREE_SPACE_FLOOR));
        if free < needed {
            return Err(StartError::DiskFull);
        }
        let mut budget = Budget::new(&task.limits);
        let program = place_program(&task.program.0, &folder, &mut budget)?;
        for input in &task.inputs {
            let refuse = |error| StartError::Input {
                name: input.name.clone(),
                error,
            };
            let file = open_inside(&input.folder, &input.path, Names::One).map_err(refuse)?;
            budget.copy(&file, &folder.input().join(&input.name), Mode::Input)?;
        }
        // The helper is not the caller's, so it does not use up the caller's limit.
        let mut own = Budget::new(&Limits::default());
        system::copy_helper(&folder, &self.helper, &mut own)?;

        let (input_folder, work) = system::inner_paths(&folder);
        let places = Places {
            inputs: &task.inputs,
            input_folder: &input_folder,
            work: &work,
        };
        let arguments = task
            .arguments
            .iter()
            .map(|word| word.resolve(&places))
            .collect::<Result<Vec<OsString>, _>>()?;
        let variables = task
            .variables
            .iter()
            .map(|(name, value)| Ok((name.clone(), value.resolve(&places)?)))
            .collect::<Result<Vec<_>, StartError>>()?;
        Ok(Prepared {
            folder,
            program,
            arguments,
            variables,
            limits: task.limits,
            stdin: task.stdin,
            way: task.way,
            helper: self.helper.clone(),
        })
    }
}

/// Puts the program into the folder and returns the path to start.
fn place_program(
    place: &Place,
    folder: &RunFolder,
    budget: &mut Budget,
) -> Result<PathBuf, StartError> {
    match place {
        Place::Copied(path) => {
            let (file, real) = open_program(path).map_err(StartError::Program)?;
            system::check_program(&file).map_err(StartError::Program)?;
            let name = real
                .file_name()
                .ok_or(StartError::Program(PathError::NotAFile))?;
            let copy = folder.program().join(name);
            budget.copy(&file, &copy, Mode::Program)?;
            Ok(copy)
        }
        Place::Folder {
            folder: from,
            program,
        } => {
            let file = open_inside(from, program, Names::Several).map_err(StartError::Program)?;
            system::check_program(&file).map_err(StartError::Program)?;
            let from = fs::canonicalize(from)
                .map_err(|error| StartError::Program(PathError::System(error)))?;
            budget.copy_folder(&from, &folder.program())?;
            Ok(folder.program().join(program))
        }
        Place::Installed(path) => {
            let (file, real) = open_program(path).map_err(StartError::Program)?;
            system::check_program(&file).map_err(StartError::Program)?;
            let folders = system::system_folders().map_err(StartError::Folder)?;
            if !folders.contain(&real) {
                return Err(StartError::Program(PathError::NotInstalled));
            }
            Ok(real)
        }
    }
}

/// Runs work that waits for the disk on a thread that may block.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, StartError> + Send + 'static,
) -> Result<T, StartError> {
    spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(StartError::Folder(io::Error::other(error))))
}
