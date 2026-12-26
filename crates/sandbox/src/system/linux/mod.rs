//! Linux: namespaces, Landlock, seccomp and cgroups.
//!
//! | Layer | What it stops |
//! | --- | --- |
//! | User namespace | Rights over anything outside |
//! | Mount namespace with a new root | Every file but the system's programs, the copies and the working folder |
//! | Network namespace | Every address, name server and local service |
//! | PID and IPC namespaces | Other processes, their memory and shared memory |
//! | Landlock | Files again, abstract sockets and signals, by a second mechanism |
//! | seccomp | System calls that reach deep into the kernel or make new namespaces |
//! | cgroup | Memory and processes of the whole tree, where the person may create one |
//!
//! The working folder is a file system in memory with a fixed size. It cannot grow, whatever the
//! program does, and its files are copied out after the last process is gone.

mod cgroup;
mod filter;
mod inside;
mod kernel;

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(crate) use inside::isolate;

use self::cgroup::Cgroup;
use super::unix::{Helper, start_helper};
use crate::{
    Area, Cover, Isolation, StartError,
    folder::{RunFolder, RunId},
    system::{Ended, Launch, Launched, Used},
};

/// What a person can do when a sandboxed program reaches the network.
pub(crate) const NETWORK_FIX: &str = "Check that the kernel has network namespaces.";

const PATIENCE: Duration = Duration::from_secs(10);
const PAGE_FAILURES: &str = "the process list of the system cannot be read";

/// Where the program finds its inputs and working folder.
pub(crate) fn inner_paths(_: &RunFolder) -> (PathBuf, PathBuf) {
    ("/input".into(), "/work".into())
}

pub(crate) fn forget(id: &RunId) -> bool {
    cgroup::remove(id)
}

pub(crate) fn launch(launch: &Launch<'_>) -> Result<Launched, StartError> {
    if !launch.stdin.is_empty() {
        fs::write(launch.folder.path().join("stdin"), launch.stdin).map_err(StartError::Folder)?;
    }
    let cgroup = Cgroup::create(launch.folder.id(), launch.limits);
    let (helper, stdout, stderr) = start_helper(launch, |process| {
        if let Some(cgroup) = &cgroup {
            cgroup.add(process);
        }
    })?;
    Ok(Launched {
        running: Running {
            helper,
            cgroup,
            used: Used::default(),
            processes: 0,
            most_processes: launch.limits.processes,
        },
        stdin: None,
        stdout,
        stderr,
    })
}

/// A program inside its namespaces. Dropping it ends every process.
pub(crate) struct Running {
    helper: Helper,
    cgroup: Option<Cgroup>,
    used: Used,
    processes: u32,
    most_processes: u32,
}

impl Running {
    pub(crate) fn wait(&mut self, time: Duration) -> io::Result<Option<Ended>> {
        let ended = self.helper.ended(time);
        // The kernel ends a process of a full cgroup, which could be any of them.
        if self.cgroup.as_ref().is_some_and(Cgroup::is_out_of_memory) {
            return Ok(Some(Ended::Limit(crate::Limit::Memory)));
        }
        if matches!(ended, Ok(None)) && self.processes > self.most_processes {
            return Ok(Some(Ended::Limit(crate::Limit::Processes)));
        }
        ended
    }

    pub(crate) fn used(&mut self) -> io::Result<Used> {
        let (now, processes) = tree(self.helper.first)?;
        self.processes = processes;
        self.used = Used {
            cpu_time: now.cpu_time.max(self.used.cpu_time),
            memory_bytes: now.memory_bytes,
            written_bytes: now.written_bytes.max(self.used.written_bytes),
        };
        Ok(self.used)
    }

    /// Ends the first process of the namespace, with which the kernel ends all others.
    pub(crate) fn kill(&mut self) -> io::Result<()> {
        let _ = self.helper.child.kill();
        self.helper.child.wait()?;
        let start = Instant::now();
        // The kernel lets the first process become a zombie only after all others are gone.
        while !is_gone(self.helper.first) {
            if start.elapsed() > PATIENCE {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
}

fn is_gone(process: u32) -> bool {
    match fs::read_to_string(format!("/proc/{process}/stat")) {
        Err(_) => true,
        Ok(text) => state_of(&text).is_none_or(|state| matches!(state, "Z" | "X")),
    }
}

/// The fields of `/proc/<n>/stat` behind the name, which can contain any character.
fn fields(stat: &str) -> impl Iterator<Item = &str> {
    stat.rsplit_once(')')
        .map_or("", |(_, rest)| rest)
        .split_ascii_whitespace()
}

fn state_of(stat: &str) -> Option<&str> {
    fields(stat).next()
}

/// Adds up a process and everything below it. A process without a parent moves to the first
/// process of its namespace, so nothing can leave this tree.
/// The number counts everything but the first process, which belongs to the helper.
fn tree(first: u32) -> io::Result<(Used, u32)> {
    let mut used = Used::default();
    let mut processes = 0_u32;
    let mut waiting = vec![first];
    let mut is_first = true;
    while let Some(process) = waiting.pop() {
        let place = PathBuf::from(format!("/proc/{process}"));
        let Ok(stat) = fs::read_to_string(place.join("stat")) else {
            is_first = false;
            continue;
        };
        if !is_first && !matches!(state_of(&stat), Some("Z" | "X")) {
            processes = processes.saturating_add(1);
        }
        // User, system, and the same of children that ended: fields 14 to 17.
        let ticks: u64 = fields(&stat)
            .skip(11)
            .take(4)
            .filter_map(|field| field.parse::<u64>().ok())
            .fold(0, u64::saturating_add);
        used.cpu_time = used.cpu_time.saturating_add(Duration::from_millis(
            ticks
                .saturating_mul(1_000)
                .checked_div(kernel::ticks_per_second())
                .unwrap_or(0),
        ));
        used.memory_bytes = used.memory_bytes.saturating_add(memory(&place));
        used.written_bytes = used.written_bytes.saturating_add(written(&place));
        match children(&place) {
            Ok(children) => waiting.extend(children),
            // SECURITY: without this list, limits would miss everything but the first process.
            Err(_) if is_first && place.exists() => {
                return Err(io::Error::other(PAGE_FAILURES));
            }
            Err(_) => {}
        }
        is_first = false;
    }
    Ok((used, processes))
}

/// Memory that belongs to this process, with shared memory and what was moved to the disk.
fn memory(place: &Path) -> u64 {
    let status = fs::read_to_string(place.join("status")).unwrap_or_default();
    status
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| ["RssAnon", "RssShmem", "VmSwap"].contains(name))
        .filter_map(|(_, value)| value.trim().strip_suffix(" kB")?.parse::<u64>().ok())
        .fold(0_u64, u64::saturating_add)
        .saturating_mul(1024)
}

fn written(place: &Path) -> u64 {
    let io = fs::read_to_string(place.join("io")).unwrap_or_default();
    io.lines()
        .find_map(|line| line.strip_prefix("wchar: ")?.parse().ok())
        .unwrap_or_default()
}

fn children(place: &Path) -> io::Result<Vec<u32>> {
    let mut found = Vec::new();
    for thread in fs::read_dir(place.join("task"))? {
        let list = fs::read_to_string(thread?.path().join("children"))?;
        found.extend(
            list.split_ascii_whitespace()
                .filter_map(|number| number.parse::<u32>().ok()),
        );
    }
    Ok(found)
}

pub(crate) fn isolation() -> Isolation {
    let cover = |area, enforced, remains| Cover {
        area,
        enforced,
        remains,
    };
    Isolation {
        method: "Linux namespaces, Landlock and seccomp",
        covers: vec![
            cover(
                Area::Files,
                "The program sees a file system of its own with its copies, its working folder and \
                 the programs of the system.",
                Some("It can read the programs and libraries in /usr."),
            ),
            cover(
                Area::Network,
                "It has a network of its own without a way out. With an exit it reaches only its \
                 own forwarder.",
                None,
            ),
            cover(
                Area::Processes,
                "It sees only its own processes, and all of them end with the run.",
                Some("It uses the same kernel, so a flaw in the kernel can break the isolation."),
            ),
            cover(
                Area::Settings,
                "It cannot read or change the settings of the person, or start with the system.",
                Some("It can read facts about the computer, such as the version of the kernel."),
            ),
            cover(
                Area::Desktop,
                "It cannot reach the screen, the clipboard or the message bus.",
                None,
            ),
            cover(
                Area::Resources,
                "Memory, processor time and processes are limited.",
                Some(
                    "Where the person may not create a cgroup, the memory of several processes \
                     together is measured, so it can be too high for a moment.",
                ),
            ),
            cover(
                Area::Disk,
                "The working folder has a fixed size.",
                Some("It is kept in memory, in addition to the limit for memory."),
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::{fields, state_of};

    #[test]
    fn a_strange_name_does_not_move_the_fields() {
        let stat = "7 (a) R (b) S 1 2 3";
        assert_eq!(state_of(stat), Some("S"));
        assert_eq!(fields(stat).nth(1), Some("1"));
    }
}
