//! The job that limits a run and ends all of it.
#![allow(
    unsafe_code,
    reason = "Windows offers jobs and completion ports only as C functions"
)]

use std::{
    ffi::c_void,
    io,
    mem::zeroed,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr::{null, null_mut},
    time::Duration,
};

use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{
        IO::{CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED},
        JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
            JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_JOB_MEMORY,
            JOB_OBJECT_LIMIT_JOB_TIME, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PRIORITY_CLASS, JOBOBJECT_ASSOCIATE_COMPLETION_PORT,
            JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_UI_RESTRICTIONS,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS,
            JobObjectAssociateCompletionPortInformation, JobObjectBasicAndIoAccountingInformation,
            JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation,
            QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
        },
        SystemServices::{
            JOB_OBJECT_MSG_ACTIVE_PROCESS_LIMIT, JOB_OBJECT_MSG_END_OF_JOB_TIME,
            JOB_OBJECT_MSG_JOB_MEMORY_LIMIT, JOB_OBJECT_UILIMIT_ALL,
        },
        Threading::BELOW_NORMAL_PRIORITY_CLASS,
    },
};

use super::identity::{check, struct_size};
use crate::{Limit, Limits, system::Used};

/// The exit code of processes that the sandbox ends.
const ENDED: u32 = 0x5242;

const FLAGS: u32 = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
    | JOB_OBJECT_LIMIT_JOB_MEMORY
    | JOB_OBJECT_LIMIT_JOB_TIME
    | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
    | JOB_OBJECT_LIMIT_PRIORITY_CLASS;

/// A job with its limits.
///
/// The engine holds the only handle, and no process inherits it. When it closes, for whatever
/// reason, Windows ends every process in the job.
pub(super) struct Job {
    handle: OwnedHandle,
    port: OwnedHandle,
    limits: Expected,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Expected {
    flags: u32,
    processes: u32,
    memory: usize,
    time: i64,
    interface: u32,
}

impl Job {
    /// `helpers` counts processes of the sandbox itself.
    pub(super) fn create(limits: &Limits, helpers: u32) -> io::Result<Self> {
        // SAFETY: a job without a name and with the default access list needs no pointers.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        let handle = own(handle)?;
        // SAFETY: these arguments create a new port that belongs to no file.
        let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, null_mut(), 0, 1) };
        let port = own(port)?;
        let ticks = limits
            .cpu_time
            .as_nanos()
            .checked_div(100)
            .unwrap_or_default();
        let expected = Expected {
            flags: FLAGS,
            processes: limits.processes.saturating_add(helpers),
            memory: usize::try_from(limits.memory_bytes).unwrap_or(usize::MAX),
            time: i64::try_from(ticks).unwrap_or(i64::MAX),
            interface: JOB_OBJECT_UILIMIT_ALL,
        };
        let job = Self {
            handle,
            port,
            limits: expected,
        };
        job.set(
            JobObjectAssociateCompletionPortInformation,
            &JOBOBJECT_ASSOCIATE_COMPLETION_PORT {
                CompletionKey: null_mut(),
                CompletionPort: job.port.as_raw_handle(),
            },
        )?;
        // SAFETY: the structure holds only numbers, for which zero is valid.
        let mut extended: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        extended.BasicLimitInformation.LimitFlags = expected.flags;
        extended.BasicLimitInformation.ActiveProcessLimit = expected.processes;
        extended.BasicLimitInformation.PerJobUserTimeLimit = expected.time;
        // The interface of the person stays usable while a tool computes.
        extended.BasicLimitInformation.PriorityClass = BELOW_NORMAL_PRIORITY_CLASS;
        extended.JobMemoryLimit = expected.memory;
        job.set(JobObjectExtendedLimitInformation, &extended)?;
        job.set(
            JobObjectBasicUIRestrictions,
            &JOBOBJECT_BASIC_UI_RESTRICTIONS {
                UIRestrictionsClass: expected.interface,
            },
        )?;
        job.check()?;
        Ok(job)
    }

    pub(super) fn handle(&self) -> RawHandle {
        self.handle.as_raw_handle()
    }

    fn set<T>(&self, class: JOBOBJECTINFOCLASS, value: &T) -> io::Result<()> {
        // SAFETY: callers pass the structure that belongs to `class`, with its real size.
        check(unsafe {
            SetInformationJobObject(
                self.handle(),
                class,
                std::ptr::from_ref(value).cast::<c_void>(),
                struct_size::<T>(),
            )
        })
    }

    /// `T` must be a structure of numbers and the one that belongs to `class`.
    fn get<T: Copy>(&self, class: JOBOBJECTINFOCLASS) -> io::Result<T> {
        // SAFETY: both structures that are read below hold only numbers, so zero is valid.
        let mut value: T = unsafe { zeroed() };
        // SAFETY: `value` has the stated size and is writable.
        check(unsafe {
            QueryInformationJobObject(
                self.handle(),
                class,
                (&raw mut value).cast::<c_void>(),
                struct_size::<T>(),
                null_mut(),
            )
        })?;
        Ok(value)
    }

    /// Asks Windows whether every limit is active.
    pub(super) fn check(&self) -> io::Result<()> {
        let extended: JOBOBJECT_EXTENDED_LIMIT_INFORMATION =
            self.get(JobObjectExtendedLimitInformation)?;
        let interface: JOBOBJECT_BASIC_UI_RESTRICTIONS = self.get(JobObjectBasicUIRestrictions)?;
        let active = Expected {
            flags: extended.BasicLimitInformation.LimitFlags & FLAGS,
            processes: extended.BasicLimitInformation.ActiveProcessLimit,
            memory: extended.JobMemoryLimit,
            time: extended.BasicLimitInformation.PerJobUserTimeLimit,
            interface: interface.UIRestrictionsClass,
        };
        // Windows rounds memory down to whole pages.
        let is_same = Expected {
            memory: 0,
            ..active
        } == Expected {
            memory: 0,
            ..self.limits
        } && active.memory > 0
            && active.memory <= self.limits.memory;
        if is_same {
            Ok(())
        } else {
            Err(io::Error::other("Windows changed a limit of the job"))
        }
    }

    /// The first limit that Windows reported since the last call. It never waits.
    pub(super) fn reached(&self) -> Option<Limit> {
        let mut found = None;
        loop {
            let (mut message, mut key) = (0_u32, 0_usize);
            let mut unused: *mut OVERLAPPED = null_mut();
            // SAFETY: the port is open and the three places can hold the results. For a job,
            // `unused` holds a process number and is never followed.
            let any = unsafe {
                GetQueuedCompletionStatus(
                    self.port.as_raw_handle(),
                    &raw mut message,
                    &raw mut key,
                    &raw mut unused,
                    0,
                )
            };
            if any == 0 {
                return found;
            }
            let limit = match message {
                JOB_OBJECT_MSG_ACTIVE_PROCESS_LIMIT => Limit::Processes,
                JOB_OBJECT_MSG_JOB_MEMORY_LIMIT => Limit::Memory,
                JOB_OBJECT_MSG_END_OF_JOB_TIME => Limit::CpuTime,
                _ => continue,
            };
            found.get_or_insert(limit);
        }
    }

    fn accounting(&self) -> io::Result<JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION> {
        self.get(JobObjectBasicAndIoAccountingInformation)
    }

    pub(super) fn processes(&self) -> io::Result<u32> {
        Ok(self.accounting()?.BasicInfo.ActiveProcesses)
    }

    pub(super) fn used(&self) -> io::Result<Used> {
        let accounting = self.accounting()?;
        let extended: JOBOBJECT_EXTENDED_LIMIT_INFORMATION =
            self.get(JobObjectExtendedLimitInformation)?;
        let ticks = accounting
            .BasicInfo
            .TotalUserTime
            .saturating_add(accounting.BasicInfo.TotalKernelTime);
        Ok(Used {
            cpu_time: Duration::from_nanos(
                u64::try_from(ticks).unwrap_or_default().saturating_mul(100),
            ),
            memory_bytes: extended.PeakJobMemoryUsed as u64,
            written_bytes: accounting.IoInfo.WriteTransferCount,
        })
    }

    pub(super) fn terminate(&self) -> io::Result<()> {
        // SAFETY: the handle is open and has every right, because this process created the job.
        check(unsafe { TerminateJobObject(self.handle(), ENDED) })
    }
}

fn own(handle: RawHandle) -> io::Result<OwnedHandle> {
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the caller just received this handle from a function that creates one.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}
