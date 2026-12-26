//! Watches one program from outside until it and everything it started are gone.
//!
//! One thread for each run starts the program and stays until the end. On Linux the program dies
//! with the thread that started it, so this cannot be a thread of a pool.

use std::{
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::oneshot;

use crate::{
    Chunk, Files, Finished, Limit, Limits, Outcome, Part, Source, StartError, StopReason, Usage,
    Way,
    exit::Serving,
    folder::{RunFolder, measure},
    output::Output,
    system::{self, Ended, Launch, Launched, Running, reason_code},
};

/// Free space that every run leaves on the disk, whatever it does.
pub(crate) const FREE_SPACE_FLOOR: u64 = 1024 * 1024 * 1024;

const TICK: Duration = Duration::from_millis(10);
const LAST_OUTPUT: Duration = Duration::from_secs(2);
/// Measuring the folder may take one part in this many of the time.
const DISK_SHARE: u32 = 5;
const DISK_PAUSE: Duration = Duration::from_millis(20);
const DISK_FAILURES: u32 = 20;

/// Files in place, nothing started.
pub(crate) struct Prepared {
    pub(crate) folder: RunFolder,
    pub(crate) program: PathBuf,
    pub(crate) arguments: Vec<OsString>,
    pub(crate) variables: Vec<(String, OsString)>,
    pub(crate) limits: Limits,
    pub(crate) stdin: Vec<u8>,
    pub(crate) way: Option<Arc<Way>>,
    pub(crate) helper: PathBuf,
}

impl Prepared {
    pub(crate) const fn folder(&self) -> &RunFolder {
        &self.folder
    }
}

/// The first reason to stop, set from any thread.
#[derive(Debug, Default)]
pub(crate) struct Stop(AtomicU8);

impl Stop {
    pub(crate) fn set(&self, reason: StopReason) {
        let _ =
            self.0
                .compare_exchange(0, reason_code(reason), Ordering::AcqRel, Ordering::Acquire);
    }

    /// Refuses to go on with a start that was stopped.
    pub(crate) fn check(&self) -> Result<(), StartError> {
        self.get()
            .map_or(Ok(()), |reason| Err(StartError::Stopped(reason)))
    }

    fn get(&self) -> Option<StopReason> {
        let code = self.0.load(Ordering::Acquire);
        [
            StopReason::Cancelled,
            StopReason::StopSwitch,
            StopReason::Shutdown,
            StopReason::Abandoned,
        ]
        .into_iter()
        .find(|reason| reason_code(*reason) == code)
    }
}

/// Ends a run from anywhere. It can be cloned and does not keep the run alive.
#[derive(Clone, Debug)]
pub struct Stopper(Weak<Stop>);

impl Stopper {
    /// Ends the program and everything it started, within a few hundredths of a second.
    pub fn stop(&self, reason: StopReason) {
        if let Some(stop) = self.0.upgrade() {
            stop.set(reason);
        }
    }
}

struct End {
    outcome: Outcome,
    usage: Usage,
    files: Files,
}

/// A program that runs in isolation. Dropping this ends it.
#[derive(Debug)]
#[must_use = "dropping a run ends the program"]
pub struct Run {
    output: Arc<Output>,
    guard: Guard,
    end: oneshot::Receiver<End>,
}

impl std::fmt::Debug for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.outcome.fmt(f)
    }
}

/// Ends the program when nobody waits for it any more. It exists before the program does, so that
/// a stop during the start is not lost.
#[derive(Debug)]
pub(crate) struct Guard(pub(crate) Arc<Stop>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.set(StopReason::Abandoned);
    }
}

impl Run {
    /// Waits for the next piece of output. `None` after the end.
    pub async fn output(&mut self) -> Option<Chunk> {
        self.output.next().await
    }

    /// A handle that ends this run.
    pub fn stopper(&self) -> Stopper {
        Stopper(Arc::downgrade(&self.guard.0))
    }

    /// Waits until the program and everything it started are gone.
    pub async fn wait(self) -> Finished {
        let end = self.end.await;
        let (stdout, stderr) = self.output.take_all();
        match end {
            Ok(end) => Finished {
                outcome: end.outcome,
                stdout,
                stderr,
                usage: end.usage,
                files: end.files,
            },
            Err(_) => Finished {
                outcome: Outcome::LostControl,
                stdout,
                stderr,
                usage: Usage::default(),
                files: Files::none(),
            },
        }
    }
}

/// Starts the program on a thread of its own.
pub(crate) async fn start(
    prepared: Prepared,
    serving: Option<Serving>,
    guard: Guard,
) -> Result<Run, StartError> {
    let limits = prepared.limits;
    let output = Arc::new(Output::new(
        limits.output_bytes,
        limits.output_bytes_per_second,
    ));
    let (started_send, started) = oneshot::channel();
    let (end_send, end) = oneshot::channel();
    let thread_output = Arc::clone(&output);
    // The thread keeps the stop signal alive, so the end of the guard always reaches it.
    let stop = Arc::clone(&guard.0);
    std::thread::Builder::new()
        .name("sandbox run".to_owned())
        .spawn(move || {
            let launched = match stop
                .check()
                .and_then(|()| launch(&prepared, &thread_output))
            {
                Ok(launched) => launched,
                Err(error) => {
                    drop(prepared);
                    let _ = started_send.send(Err(error));
                    return;
                }
            };
            let _ = started_send.send(Ok(()));
            let watch = Watch {
                limits: &limits,
                folder: &prepared.folder,
                output: &thread_output,
                stop: &stop,
                start: Instant::now(),
            };
            let (outcome, usage) = watch.until_end(launched);
            drop(serving);
            // If nobody waits, this drops the folder here.
            let _ = end_send.send(End {
                outcome,
                usage,
                files: Files::new(prepared.folder),
            });
        })
        .map_err(|error| {
            StartError::missing(Part::Processes, "no thread could be started", error)
        })?;
    let lost = |_| StartError::missing(Part::Processes, "the run could not be watched", None);
    started.await.map_err(lost)??;
    Ok(Run { output, guard, end })
}

fn launch(prepared: &Prepared, output: &Arc<Output>) -> Result<Running, StartError> {
    let Launched {
        mut running,
        stdin,
        stdout,
        stderr,
    } = system::launch(&Launch {
        folder: &prepared.folder,
        program: &prepared.program,
        arguments: &prepared.arguments,
        variables: &prepared.variables,
        limits: &prepared.limits,
        credential: prepared.way.as_ref().map(|way| way.credential.text()),
        helper: &prepared.helper,
        stdin: &prepared.stdin,
    })?;
    let streams = output
        .read(Source::Stdout, stdout)
        .and_then(|()| output.read(Source::Stderr, stderr))
        .and_then(|()| feed(stdin, prepared.stdin.clone()));
    if let Err(error) = streams {
        let _ = running.kill();
        return Err(StartError::missing(
            Part::System,
            "the output of the program could not be read",
            error,
        ));
    }
    Ok(running)
}

/// Writes standard input on a thread, because a program that never reads would block it. The end
/// of the program closes the pipe and ends the thread.
fn feed(stdin: Option<io::PipeWriter>, bytes: Vec<u8>) -> io::Result<()> {
    let Some(mut stdin) = stdin else {
        return Ok(());
    };
    std::thread::Builder::new()
        .name("sandbox input".to_owned())
        .spawn(move || {
            let _ = stdin.write_all(&bytes);
        })
        .map(drop)
}

struct Watch<'a> {
    limits: &'a Limits,
    folder: &'a RunFolder,
    output: &'a Output,
    stop: &'a Stop,
    start: Instant,
}

impl Watch<'_> {
    fn until_end(&self, mut running: Running) -> (Outcome, Usage) {
        let mut usage = Usage::default();
        let mut outcome = self
            .watch(&mut running, &mut usage)
            .unwrap_or(Outcome::LostControl);
        if running.kill().is_err() {
            outcome = Outcome::LostControl;
        }
        if let Ok(used) = running.used() {
            usage.cpu_time = used.cpu_time.max(usage.cpu_time);
            usage.memory_bytes = used.memory_bytes.max(usage.memory_bytes);
            usage.written_bytes = used.written_bytes.max(usage.written_bytes);
        }
        self.output.finish(LAST_OUTPUT);
        // A program can pass a limit in its last moment, after it was last checked.
        if let Outcome::Exited { .. } = outcome {
            let last = if self.output.is_full() {
                Some(Limit::Output)
            } else if usage.written_bytes > self.limits.written_bytes {
                Some(Limit::Written)
            } else if let Ok(limit) = self.measure_rest() {
                limit
            } else {
                outcome = Outcome::LostControl;
                None
            };
            if let Some(limit) = last {
                outcome = Outcome::LimitReached { limit };
            }
        }
        usage.wall_time = self.start.elapsed();
        (outcome, usage)
    }

    /// Measures what a program left, also if it closed a folder to the person.
    fn measure_rest(&self) -> io::Result<Option<Limit>> {
        let work = self.folder.work();
        measure(&work, self.limits).or_else(|_| {
            system::unlock_tree(&work);
            measure(&work, self.limits)
        })
    }

    fn watch(&self, running: &mut Running, usage: &mut Usage) -> io::Result<Outcome> {
        let mut disk = DiskWatch::default();
        loop {
            if let Some(reason) = self.stop.get() {
                return Ok(Outcome::Stopped { reason });
            }
            if self.output.is_full() {
                return Ok(Outcome::LimitReached {
                    limit: Limit::Output,
                });
            }
            match running.wait(TICK)? {
                Some(Ended::Limit(limit)) => return Ok(Outcome::LimitReached { limit }),
                Some(Ended::Exited(code)) => return Ok(Outcome::Exited { code }),
                Some(Ended::Crashed(code)) => return Ok(Outcome::Crashed { code }),
                None => {}
            }
            let used = running.used()?;
            usage.cpu_time = used.cpu_time;
            usage.memory_bytes = used.memory_bytes.max(usage.memory_bytes);
            usage.written_bytes = used.written_bytes;
            let passed = [
                (
                    self.start.elapsed() > self.limits.wall_time,
                    Limit::WallTime,
                ),
                (used.cpu_time > self.limits.cpu_time, Limit::CpuTime),
                (used.memory_bytes > self.limits.memory_bytes, Limit::Memory),
                (
                    used.written_bytes > self.limits.written_bytes,
                    Limit::Written,
                ),
            ];
            let reached = passed
                .into_iter()
                .find_map(|(is_reached, limit)| is_reached.then_some(limit));
            if let Some(limit) = reached {
                return Ok(Outcome::LimitReached { limit });
            }
            if let Some(limit) = disk.look(self.folder, self.limits)? {
                return Ok(Outcome::LimitReached { limit });
            }
        }
    }
}

/// Measures the working folder as often as that is cheap.
#[derive(Default)]
struct DiskWatch {
    next: Option<Instant>,
    failures: u32,
}

impl DiskWatch {
    fn look(&mut self, folder: &RunFolder, limits: &Limits) -> io::Result<Option<Limit>> {
        let now = Instant::now();
        if self.next.is_some_and(|next| now < next) {
            return Ok(None);
        }
        let free = system::free_space(folder.path())?;
        if free < FREE_SPACE_FLOOR {
            return Ok(Some(Limit::FreeSpace));
        }
        let measured = measure(&folder.work(), limits);
        let pause = now.elapsed().saturating_mul(DISK_SHARE).max(DISK_PAUSE);
        self.next = Instant::now().checked_add(pause);
        match measured {
            Ok(limit) => {
                self.failures = 0;
                Ok(limit)
            }
            // A file that is just being deleted answers "access denied" for a moment. A program
            // that hides a folder does so for longer.
            Err(error) => {
                self.failures = self.failures.saturating_add(1);
                if self.failures > DISK_FAILURES {
                    Err(error)
                } else {
                    Ok(None)
                }
            }
        }
    }
}
