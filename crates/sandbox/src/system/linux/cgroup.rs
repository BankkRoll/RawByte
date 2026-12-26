//! A cgroup for one run, where the person may create one.
//!
//! It adds an exact limit for the memory of the whole tree. Without it, each process has its own
//! exact limit and the engine measures their sum, so a missing cgroup is not a reason to refuse.

use std::{fs, io, path::PathBuf, time::Duration};

use crate::{Limits, folder::RunId};

const MOUNT: &str = "/sys/fs/cgroup";

pub(super) struct Cgroup(PathBuf);

/// The group beside the engine's own one, because a group with processes cannot be divided.
fn place(id: &RunId) -> Option<PathBuf> {
    let own = fs::read_to_string("/proc/self/cgroup").ok()?;
    let own = own.lines().find_map(|line| line.strip_prefix("0::/"))?;
    let parent = PathBuf::from(MOUNT).join(own);
    Some(parent.parent()?.join(format!("rawbyte-run-{id}")))
}

/// Deletes a group. Says whether none is left.
pub(super) fn remove(id: &RunId) -> bool {
    let Some(place) = place(id) else { return true };
    for _ in 0..100 {
        match fs::remove_dir(&place) {
            Err(error) if error.kind() == io::ErrorKind::ResourceBusy => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return !place.exists(),
            Ok(()) => return true,
        }
    }
    false
}

impl Cgroup {
    pub(super) fn create(id: &RunId, limits: &Limits) -> Option<Self> {
        let place = place(id)?;
        if !place.starts_with(MOUNT) || place.parent()?.as_os_str() == MOUNT {
            return None;
        }
        fs::create_dir(&place).ok()?;
        let group = Self(place);
        // The helper has two processes of its own.
        let processes = limits.processes.saturating_add(3).to_string();
        // The working folder lies in memory and counts as well.
        let memory = limits
            .memory_bytes
            .saturating_add(limits.disk_bytes)
            .to_string();
        let is_set = [
            ("memory.max", memory.as_str()),
            ("memory.swap.max", "0"),
            ("pids.max", &processes),
        ]
        .into_iter()
        .all(|(name, value)| fs::write(group.0.join(name), value).is_ok());
        is_set.then_some(group)
    }

    pub(super) fn add(&self, process: u32) {
        // Refused if the engine runs in a group that the system manages. The other limits hold.
        let _ = fs::write(self.0.join("cgroup.procs"), process.to_string());
    }

    pub(super) fn is_out_of_memory(&self) -> bool {
        fs::read_to_string(self.0.join("memory.events")).is_ok_and(|events| {
            events
                .lines()
                .any(|line| line.starts_with("oom_kill ") && line != "oom_kill 0")
        })
    }
}

impl Drop for Cgroup {
    fn drop(&mut self) {
        let _ = fs::write(self.0.join("cgroup.kill"), "1");
        let _ = fs::remove_dir(&self.0);
    }
}
