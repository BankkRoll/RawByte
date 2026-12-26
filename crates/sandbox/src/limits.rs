//! How much one run may use.

use std::time::Duration;

use serde::{Deserialize, Serialize};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

/// Limits of one run. All of them always apply.
///
/// The defaults suit a small tool. A value above the ceiling of this crate, or zero where the
/// program could not run, is refused when the run starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// Time from start to end.
    pub wall_time: Duration,
    /// Processor time of all processes together.
    pub cpu_time: Duration,
    /// Memory of all processes together.
    pub memory_bytes: u64,
    /// Processes at the same time. With one, the program cannot start another.
    pub processes: u32,
    /// Bytes on standard output and standard error together.
    pub output_bytes: u64,
    /// Output for each second. A faster program is slowed down, not ended.
    pub output_bytes_per_second: u64,
    /// Size of one file.
    pub file_bytes: u64,
    /// Size of all files in the working folder.
    pub disk_bytes: u64,
    /// Files and folders in the working folder.
    pub files: u32,
    /// Bytes written in total, also to files that were deleted again.
    pub written_bytes: u64,
    /// Connections to the exit at the same time. Further ones wait.
    pub connections: u32,
    /// Bytes copied into the sandbox: the program with its folder, and all inputs.
    pub copied_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            wall_time: Duration::from_secs(300),
            cpu_time: Duration::from_secs(120),
            memory_bytes: 512 * MIB,
            processes: 1,
            output_bytes: 16 * MIB,
            output_bytes_per_second: 16 * MIB,
            file_bytes: 64 * MIB,
            disk_bytes: 128 * MIB,
            files: 1_000,
            written_bytes: 512 * MIB,
            connections: 32,
            copied_bytes: GIB,
        }
    }
}

impl Limits {
    /// Names the first value that is zero or above its ceiling.
    pub(crate) fn problem(&self) -> Option<&'static str> {
        let day = Duration::from_hours(24);
        let time = |value: Duration| !value.is_zero() && value <= day;
        let number = |value: u64, ceiling: u64| value > 0 && value <= ceiling;
        [
            (time(self.wall_time), "wall time"),
            (time(self.cpu_time), "processor time"),
            (
                self.memory_bytes >= 16 * MIB && self.memory_bytes <= 32 * GIB,
                "memory",
            ),
            (number(self.processes.into(), 512), "processes"),
            (number(self.output_bytes, GIB), "output size"),
            (number(self.output_bytes_per_second, GIB), "output rate"),
            (number(self.file_bytes, 64 * GIB), "file size"),
            (number(self.disk_bytes, 64 * GIB), "disk"),
            (number(self.files.into(), 100_000), "number of files"),
            (number(self.written_bytes, 1024 * GIB), "written bytes"),
            (number(self.connections.into(), 200), "connections"),
            (number(self.copied_bytes, 16 * GIB), "copied bytes"),
        ]
        .into_iter()
        .find_map(|(fits, name)| (!fits).then_some(name))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Limits;

    #[test]
    fn the_defaults_are_valid_and_allow_one_process() {
        let limits = Limits::default();
        assert_eq!(limits.problem(), None);
        assert_eq!(limits.processes, 1);
    }

    #[test]
    fn zero_and_endless_are_refused() {
        let good = Limits::default();
        for bad in [
            Limits {
                wall_time: Duration::ZERO,
                ..good
            },
            Limits {
                wall_time: Duration::MAX,
                ..good
            },
            Limits {
                cpu_time: Duration::MAX,
                ..good
            },
            Limits {
                memory_bytes: 1,
                ..good
            },
            Limits {
                memory_bytes: u64::MAX,
                ..good
            },
            Limits {
                processes: 0,
                ..good
            },
            Limits {
                processes: u32::MAX,
                ..good
            },
            Limits {
                output_bytes: u64::MAX,
                ..good
            },
            Limits {
                output_bytes_per_second: 0,
                ..good
            },
            Limits {
                file_bytes: u64::MAX,
                ..good
            },
            Limits {
                disk_bytes: u64::MAX,
                ..good
            },
            Limits {
                files: u32::MAX,
                ..good
            },
            Limits {
                written_bytes: u64::MAX,
                ..good
            },
            Limits {
                connections: 0,
                ..good
            },
            Limits {
                copied_bytes: u64::MAX,
                ..good
            },
        ] {
            assert!(bad.problem().is_some(), "{bad:?}");
        }
    }
}
