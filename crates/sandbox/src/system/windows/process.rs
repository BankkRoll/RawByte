//! Creates processes with an explicit list of everything they get.
#![allow(
    unsafe_code,
    reason = "the standard library cannot start a process in an AppContainer"
)]

use std::{
    ffi::{OsString, c_void},
    io,
    mem::zeroed,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    path::Path,
    ptr::{null, null_mut},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use windows_sys::Win32::{
    Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Security::{
        TOKEN_APPCONTAINER_INFORMATION, TOKEN_DUPLICATE, TOKEN_QUERY, TokenAppContainerSid,
        TokenCapabilities, TokenIsAppContainer, TokenRestrictedSids,
    },
    System::{
        JobObjects::IsProcessInJob,
        Threading::{
            CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, DETACHED_PROCESS,
            DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
            GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
            OpenProcessToken, PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, ResumeThread,
            STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
            WaitForSingleObject,
        },
    },
};

use super::{
    command_line,
    desktop::Desktop,
    identity::{
        Identity, RESTRICTING, check, may_use_what_all_packages_may, struct_size, token_fact,
    },
    job::Job,
    wide::wide,
};

/// `PROCESS_CREATION_MITIGATION_POLICY_*`: each policy has two bits of its own, and 1 turns it on
/// for good.
const MITIGATIONS: u64 = 1 // data is never run as code
    | 1 << 2 // exception handlers are checked
    | 1 << 12 // a damaged heap ends the process
    | 1 << 16 // memory starts at random addresses
    | 1 << 20 // with more random bits
    | 1 << 24 // a wrong handle ends the process
    | 1 << 32 // no libraries that hook into every program
    | 1 << 48 // only fonts of the system
    | 1 << 52 // no libraries from another computer
    | 1 << 56 // no libraries that a program of low integrity wrote, such as in the working folder
    | 1 << 60; // libraries of the system come first

const NO_CHILD_PROCESS: u32 = 1;
const WITHOUT_ALL_PACKAGES: u32 = 1;

/// Held while handles exist that a new process may inherit.
///
/// The standard library lets a new process inherit all of them. Without this lock, the helper of
/// one run could hold the output of another run open.
pub(crate) fn creating() -> MutexGuard<'static, ()> {
    static CREATING: Mutex<()> = Mutex::new(());
    CREATING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A process to create.
pub(super) struct Start<'a> {
    pub(super) program: &'a Path,
    pub(super) arguments: &'a [OsString],
    pub(super) variables: &'a [(String, OsString)],
    pub(super) folder: &'a Path,
    pub(super) stdin: OwnedHandle,
    pub(super) stdout: OwnedHandle,
    pub(super) stderr: OwnedHandle,
    pub(super) may_start_others: bool,
}

/// The list of attributes for a new process. It keeps pointers to the values.
struct Attributes<'a> {
    // `u64` keeps it aligned.
    buffer: Vec<u64>,
    values: std::marker::PhantomData<&'a ()>,
}

impl<'a> Attributes<'a> {
    const MOST: u32 = 6;

    fn new() -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: a null list only asks for the size.
        unsafe { InitializeProcThreadAttributeList(null_mut(), Self::MOST, 0, &raw mut size) };
        let mut list = Self {
            buffer: vec![0; size.div_ceil(8).max(1)],
            values: std::marker::PhantomData,
        };
        // SAFETY: the buffer has at least `size` bytes.
        check(unsafe {
            InitializeProcThreadAttributeList(list.raw(), Self::MOST, 0, &raw mut size)
        })?;
        Ok(list)
    }

    fn raw(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr().cast()
    }

    /// `value` must have the type that belongs to `attribute`.
    fn set<T: ?Sized>(&mut self, attribute: u32, value: &'a T) -> io::Result<()> {
        // SAFETY: the list is initialized. The value lives as long as the list, as `'a` says, and
        // has the stated size.
        check(unsafe {
            UpdateProcThreadAttribute(
                self.raw(),
                0,
                usize::try_from(attribute).unwrap_or_default(),
                std::ptr::from_ref(value).cast::<c_void>(),
                size_of_val(value),
                null_mut(),
                null(),
            )
        })
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: `new` returns only lists that were initialized or whose buffer is all zero,
        // which counts as an empty list.
        unsafe { DeleteProcThreadAttributeList(self.raw()) };
    }
}

/// A process that has not run a single instruction. Dropping it ends it.
pub(super) struct Suspended {
    process: Option<OwnedHandle>,
    thread: OwnedHandle,
}

/// A running process.
pub(super) struct Process(OwnedHandle);

impl Process {
    pub(super) fn create(
        start: &Start<'_>,
        identity: &Identity,
        job: &Job,
        desktop: &Desktop,
    ) -> io::Result<Suspended> {
        // Declared before the copies, so that it is released after they are closed.
        let _creating = creating();
        // Only these three copies can be inherited.
        let handles = [
            inheritable(&start.stdin)?,
            inheritable(&start.stdout)?,
            inheritable(&start.stderr)?,
        ];
        let [stdin, stdout, stderr] = handles.each_ref().map(AsRawHandle::as_raw_handle);
        let raw_handles = [stdin, stdout, stderr];
        let jobs = [job.handle()];
        let program = wide(start.program)?;
        let mut line = command_line::build(start.program, start.arguments)?;
        let folder = wide(start.folder)?;
        let environment = block(start.variables)?;
        let mut desktop_name = wide(desktop.name())?;
        let created = identity.with_capabilities(|capabilities| {
            let mut attributes = Attributes::new()?;
            attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, capabilities)?;
            attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &raw_handles)?;
            attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
            attributes.set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &MITIGATIONS)?;
            if identity.is_less_privileged() {
                attributes.set(
                    PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
                    &WITHOUT_ALL_PACKAGES,
                )?;
            }
            if !start.may_start_others {
                attributes.set(
                    PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
                    &NO_CHILD_PROCESS,
                )?;
            }
            // SAFETY: the structure holds numbers and pointers, for which zero means unset.
            let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
            startup.StartupInfo.cb = struct_size::<STARTUPINFOEXW>();
            startup.StartupInfo.lpDesktop = desktop_name.as_mut_ptr();
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            startup.StartupInfo.hStdInput = stdin;
            startup.StartupInfo.hStdOutput = stdout;
            startup.StartupInfo.hStdError = stderr;
            startup.lpAttributeList = attributes.raw();
            // SAFETY: as above.
            let mut created: PROCESS_INFORMATION = unsafe { zeroed() };
            // SAFETY: all texts end with a zero, the block with two, and the command line is
            // writable. Every pointer in `startup` refers to a value that outlives the call.
            check(unsafe {
                CreateProcessAsUserW(
                    identity.token(),
                    program.as_ptr(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    1,
                    CREATE_SUSPENDED
                        | CREATE_UNICODE_ENVIRONMENT
                        | DETACHED_PROCESS
                        | EXTENDED_STARTUPINFO_PRESENT,
                    environment.as_ptr().cast(),
                    folder.as_ptr(),
                    (&raw const startup).cast(),
                    &raw mut created,
                )
            })?;
            Ok::<_, io::Error>(created)
        })?;
        // SAFETY: the call succeeded, so both handles are open and belong to nobody else.
        let (process, thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(created.hProcess),
                OwnedHandle::from_raw_handle(created.hThread),
            )
        };
        Ok(Suspended {
            process: Some(process),
            thread,
        })
    }

    /// Waits this long for the end and returns the exit code.
    pub(super) fn wait(&self, time: Duration) -> io::Result<Option<u32>> {
        let millis = u32::try_from(time.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the handle is open.
        match unsafe { WaitForSingleObject(self.0.as_raw_handle(), millis) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                // SAFETY: the handle is open and `code` can hold the result.
                check(unsafe { GetExitCodeProcess(self.0.as_raw_handle(), &raw mut code) })?;
                Ok(Some(code))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Suspended {
    fn handle(&self) -> io::Result<RawHandle> {
        let process = self.process.as_ref().ok_or(io::ErrorKind::NotFound)?;
        Ok(process.as_raw_handle())
    }

    /// Asks Windows whether the process has the identity and the job that it should have.
    pub(super) fn check(&self, identity: &Identity, job: &Job) -> io::Result<()> {
        let mut token = null_mut();
        // SAFETY: the process handle is open and `token` can hold a handle.
        check(unsafe {
            OpenProcessToken(
                self.handle()?,
                TOKEN_QUERY | TOKEN_DUPLICATE,
                &raw mut token,
            )
        })?;
        // SAFETY: the call succeeded, so `token` is open and belongs to nobody else.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let token = token.as_raw_handle();
        let number = |class| -> io::Result<u32> {
            let first = token_fact(token, class)?
                .first()
                .copied()
                .unwrap_or_default();
            let [a, b, c, d, ..] = first.to_ne_bytes();
            Ok(u32::from_ne_bytes([a, b, c, d]))
        };
        let package = token_fact(token, TokenAppContainerSid)?;
        // SAFETY: Windows filled the aligned buffer with this structure, whose SID lies in it.
        let package = unsafe { &*package.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>() };
        let mut in_job = 0;
        // SAFETY: both handles are open and `in_job` can hold the result.
        check(unsafe { IsProcessInJob(self.handle()?, job.handle(), &raw mut in_job) })?;
        // Both lists start with their length.
        let capabilities = usize::try_from(number(TokenCapabilities)?).unwrap_or(usize::MAX);
        let is_complete = number(TokenIsAppContainer)? == 1
            && may_use_what_all_packages_may(token)? != identity.is_less_privileged()
            && capabilities == identity.capability_count()
            && number(TokenRestrictedSids)? == RESTRICTING
            && identity.matches(package.TokenAppContainer)
            && in_job != 0;
        if !is_complete {
            return Err(io::Error::other("the process has another identity"));
        }
        job.check()
    }

    pub(super) fn resume(mut self) -> io::Result<Process> {
        // SAFETY: the thread handle is open.
        if unsafe { ResumeThread(self.thread.as_raw_handle()) } == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        let process = self.process.take().ok_or(io::ErrorKind::NotFound)?;
        Ok(Process(process))
    }
}

impl Drop for Suspended {
    fn drop(&mut self) {
        if let Some(process) = &self.process {
            // SAFETY: the handle is open. The process never ran, so nothing is lost.
            unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        }
    }
}

/// A copy of a handle that a new process may inherit.
fn inheritable(handle: &OwnedHandle) -> io::Result<OwnedHandle> {
    let mut copy = null_mut();
    // SAFETY: both process handles name this process, the handle is open, and `copy` can hold the
    // result.
    check(unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle.as_raw_handle(),
            GetCurrentProcess(),
            &raw mut copy,
            0,
            1,
            DUPLICATE_SAME_ACCESS,
        )
    })?;
    // SAFETY: the call succeeded, so `copy` is open and belongs to nobody else.
    Ok(unsafe { OwnedHandle::from_raw_handle(copy) })
}

/// The environment as `NAME=value` texts, each with a zero, and one more zero at the end.
fn block(variables: &[(String, OsString)]) -> io::Result<Vec<u16>> {
    let mut block = Vec::new();
    for (name, value) in variables {
        let mut line = OsString::from(name);
        line.push("=");
        line.push(value);
        block.extend(wide(line)?);
    }
    block.push(0);
    Ok(block)
}
