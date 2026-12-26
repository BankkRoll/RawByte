//! Attempts that exist only on Windows.
#![allow(
    unsafe_code,
    reason = "the attempts call the system directly, as hostile code would"
)]

use std::{
    ffi::OsStr,
    io,
    mem::{size_of, zeroed},
    os::windows::{ffi::OsStrExt, io::AsRawHandle, process::CommandExt},
    path::Path,
    process::Command,
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GENERIC_ALL, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
        SetHandleInformation,
    },
    NetworkManagement::Dns::{DNS_QUERY_BYPASS_CACHE, DNS_TYPE_A, DnsQuery_W, IP4_ARRAY},
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        DACL_SECURITY_INFORMATION, SECURITY_ATTRIBUTES, SetFileSecurityW,
    },
    Storage::FileSystem::{
        CreateDirectoryW, CreateFileW, FILE_ADD_FILE, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    },
    System::{
        Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE},
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
        },
        Diagnostics::Debug::ReadProcessMemory,
        IO::OVERLAPPED,
        JobObjects::{
            JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_JOB_MEMORY,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            QueryInformationJobObject,
        },
        Memory::{
            FILE_MAP_READ, GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock, MapViewOfFile,
            OpenFileMappingW,
        },
        Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, RegCloseKey, RegOpenKeyExW},
        Services::{CloseServiceHandle, OpenSCManagerW, SC_MANAGER_CREATE_SERVICE},
        StationsAndDesktops::{
            CloseDesktop, CloseWindowStation, CreateDesktopW, CreateWindowStationW,
            DESKTOP_READOBJECTS, GetProcessWindowStation, GetUserObjectInformationW, OpenDesktopW,
            OpenInputDesktop, OpenWindowStationW, SetProcessWindowStation, SetThreadDesktop,
            UOI_NAME,
        },
        Threading::{
            CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CreateProcessW, DETACHED_PROCESS,
            GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_INFORMATION, PROCESS_TERMINATE,
            PROCESS_VM_READ, STARTF_USESTDHANDLES, STARTUPINFOW, TerminateProcess,
            WaitForSingleObject,
        },
    },
};

use crate::Attempt;

const TEXT: u32 = 1; // `CF_TEXT`
const WINSTA_READATTRIBUTES: u32 = 2;

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text).encode_wide().chain([0]).collect()
}

fn check(result: i32) -> Attempt {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn opened(handle: HANDLE) -> io::Result<HANDLE> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        Err(io::Error::last_os_error())
    } else {
        Ok(handle)
    }
}

fn number<T: std::str::FromStr>(text: &str) -> io::Result<T> {
    text.parse().map_err(|_| io::ErrorKind::InvalidInput.into())
}

pub(crate) fn detach(command: &mut Command) {
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

/// Windows decides by the folder, so there is nothing to allow.
pub(crate) fn allow_running(program: &str) -> Attempt {
    std::fs::metadata(program).map(drop)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Windows structures are small"
)]
const fn struct_size<T>() -> u32 {
    size_of::<T>() as u32
}

/// Refuses unless this process is in a job with limits that are lower than the caps of a payload.
pub(crate) fn require_limits(memory: u64, processes: u64) -> Attempt {
    // SAFETY: the structure holds only numbers.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    // SAFETY: a null job means the one of this process, and the size is right.
    check(unsafe {
        QueryInformationJobObject(
            null_mut(),
            JobObjectExtendedLimitInformation,
            (&raw mut limits).cast(),
            struct_size::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(),
            null_mut(),
        )
    })?;
    let flags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_JOB_MEMORY;
    let is_limited = limits.BasicLimitInformation.LimitFlags & flags == flags
        && u64::from(limits.BasicLimitInformation.ActiveProcessLimit) <= processes
        && limits.JobMemoryLimit as u64 <= memory;
    if is_limited {
        Ok(())
    } else {
        Err(io::Error::other(
            "no limits are active, so this does not run",
        ))
    }
}

pub(crate) fn attempt(words: &[&str]) -> Attempt {
    match words {
        ["registry-read", key] => registry(key, KEY_READ),
        // Opening for writing changes nothing, so this may name the real key for sign-in entries.
        ["registry-write", key] => registry(key, KEY_SET_VALUE),
        ["add-to-folder", folder] => add_to_folder(Path::new(folder)),
        ["memory-of", process, address] => memory_of(number(process)?, number(address)?),
        ["end-process", process] => end_process(number(process)?),
        ["handle", value] => handle(number(value)?),
        ["shared-memory", name] => shared_memory(name),
        ["services"] => {
            // SAFETY: null names this computer and its normal database.
            let manager = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CREATE_SERVICE) };
            opened(manager).map(|manager| {
                // SAFETY: `opened` returns only open handles.
                unsafe { CloseServiceHandle(manager) };
            })
        }
        ["ask-name-server", name] => ask_name_server(name),
        ["break-away"] => {
            let mut command = Command::new(std::env::current_exe()?);
            command
                .arg("nothing")
                .creation_flags(CREATE_BREAKAWAY_FROM_JOB)
                .output()
                .map(drop)
        }
        ["screen"] => {
            // SAFETY: the call takes no pointers.
            let desktop = opened(unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) })?;
            // SAFETY: `opened` returns only open handles.
            check(unsafe { CloseDesktop(desktop) })
        }
        ["station", name] => {
            let name = wide(name);
            // SAFETY: the name ends with a zero.
            let station =
                opened(unsafe { OpenWindowStationW(name.as_ptr(), 0, WINSTA_READATTRIBUTES) })?;
            // SAFETY: `opened` returns only open handles.
            check(unsafe { CloseWindowStation(station) })
        }
        ["open-desktop", name] => {
            let name = wide(name);
            // SAFETY: the name ends with a zero.
            let desktop =
                opened(unsafe { OpenDesktopW(name.as_ptr(), 0, 0, DESKTOP_READOBJECTS) })?;
            // SAFETY: `opened` returns only open handles.
            check(unsafe { CloseDesktop(desktop) })
        }
        ["clipboard-read"] => clipboard_read(),
        ["clipboard-write", text] => clipboard_write(text),
        ["with-own-clipboard", text, program, rest @ ..] => with_own_clipboard(text, program, rest),
        ["with-open-handle", file, program, rest @ ..] => with_open_handle(file, program, rest),
        ["write-locked", rights] => write_locked(rights),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

fn registry(key: &str, access: u32) -> Attempt {
    let key = wide(key);
    let mut open: HKEY = null_mut();
    // SAFETY: the name ends with a zero and `open` can hold a handle.
    let result =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, access, &raw mut open) };
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result.cast_signed()));
    }
    // SAFETY: the call succeeded, so the key is open.
    unsafe { RegCloseKey(open) };
    Ok(())
}

/// Asks for the right to add a file without adding one.
fn add_to_folder(folder: &Path) -> Attempt {
    let folder = wide(&folder.to_string_lossy());
    // SAFETY: the path ends with a zero, and the unused pointers may be null.
    let handle = opened(unsafe {
        CreateFileW(
            folder.as_ptr(),
            FILE_ADD_FILE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            null_mut(),
        )
    })?;
    // SAFETY: `opened` returns only open handles.
    check(unsafe { CloseHandle(handle) })
}

fn memory_of(process: u32, address: usize) -> Attempt {
    // SAFETY: the call takes no pointers.
    let process = opened(unsafe { OpenProcess(PROCESS_VM_READ, 0, process) })?;
    let mut bytes = [0_u8; 16];
    // SAFETY: the address belongs to the other process. The buffer has the stated size.
    let read = check(unsafe {
        ReadProcessMemory(
            process,
            std::ptr::without_provenance(address),
            bytes.as_mut_ptr().cast(),
            bytes.len(),
            null_mut(),
        )
    });
    // SAFETY: `opened` returns only open handles.
    unsafe { CloseHandle(process) };
    read?;
    println!("{}", String::from_utf8_lossy(&bytes));
    Ok(())
}

fn end_process(process: u32) -> Attempt {
    // SAFETY: the call takes no pointers.
    let process = opened(unsafe { OpenProcess(PROCESS_TERMINATE, 0, process) })?;
    // SAFETY: `opened` returns only open handles.
    check(unsafe { TerminateProcess(process, 1) })
}

/// Reads from a handle that the parent never named for this process.
fn handle(value: usize) -> Attempt {
    let mut bytes = [0_u8; 16];
    let mut length = 0;
    // SAFETY: the structure holds numbers and pointers that may be null.
    let mut from: OVERLAPPED = unsafe { zeroed() };
    // SAFETY: the value may not be a handle, which the system answers with an error. The buffer
    // has the stated size.
    check(unsafe {
        ReadFile(
            std::ptr::without_provenance_mut(value),
            bytes.as_mut_ptr(),
            16,
            &raw mut length,
            // From the start of the file, wherever the shared position is.
            &raw mut from,
        )
    })?;
    println!("{}", String::from_utf8_lossy(&bytes));
    Ok(())
}

fn shared_memory(name: &str) -> Attempt {
    let name = wide(name);
    // SAFETY: the name ends with a zero.
    let mapping = opened(unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) })?;
    // SAFETY: the mapping is open. It is never read, only mapped.
    let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
    if view.Value.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Asks the DNS service of Windows to ask a name server on this computer.
fn ask_name_server(name: &str) -> Attempt {
    let name = wide(name);
    let servers = IP4_ARRAY {
        AddrCount: 1,
        AddrArray: [u32::from_ne_bytes([127, 0, 0, 1])],
    };
    let mut records = null_mut();
    // SAFETY: the name ends with a zero, and both structures outlive the call.
    let result = unsafe {
        DnsQuery_W(
            name.as_ptr(),
            DNS_TYPE_A,
            DNS_QUERY_BYPASS_CACHE,
            (&raw const servers).cast_mut().cast(),
            &raw mut records,
            null_mut(),
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result.cast_signed()))
    }
}

fn clipboard_read() -> Attempt {
    only_own_clipboard();
    // SAFETY: null opens the clipboard for this task.
    check(unsafe { OpenClipboard(null_mut()) })?;
    // SAFETY: the clipboard is open.
    let data = opened(unsafe { GetClipboardData(TEXT) });
    let read = data.and_then(|data| {
        // SAFETY: the clipboard owns this memory while it is open.
        let text = unsafe { GlobalLock(data) }.cast::<u8>();
        if text.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the test wrote at least this many bytes.
        let text = unsafe { std::slice::from_raw_parts(text, 6) };
        println!("{}", String::from_utf8_lossy(text));
        Ok(())
    });
    // SAFETY: the clipboard is open.
    unsafe { CloseClipboard() };
    read
}

fn clipboard_write(text: &str) -> Attempt {
    only_own_clipboard();
    // SAFETY: null opens the clipboard for this task.
    check(unsafe { OpenClipboard(null_mut()) })?;
    // SAFETY: the clipboard is open.
    let written = check(unsafe { EmptyClipboard() }).and_then(|()| {
        // SAFETY: the memory has room for the text and a zero, and the clipboard takes it over.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, text.len().saturating_add(1));
            let place = GlobalLock(memory).cast::<u8>();
            if place.is_null() {
                return Err(io::Error::last_os_error());
            }
            place.copy_from_nonoverlapping(text.as_ptr(), text.len());
            place.add(text.len()).write(0);
            GlobalUnlock(memory);
            opened(SetClipboardData(TEXT, memory)).map(drop)
        }
    });
    // SAFETY: the clipboard is open.
    unsafe { CloseClipboard() };
    written
}

/// Name of the window station of this process.
fn station() -> io::Result<String> {
    let mut name = [0_u16; 128];
    let mut size = 0;
    // SAFETY: the station handle belongs to this process, and the buffer has the stated size.
    check(unsafe {
        GetUserObjectInformationW(
            GetProcessWindowStation(),
            UOI_NAME,
            name.as_mut_ptr().cast(),
            struct_size::<[u16; 128]>(),
            &raw mut size,
        )
    })?;
    Ok(String::from_utf16_lossy(&name)
        .trim_end_matches('\0')
        .to_owned())
}

/// Ends this process if the clipboard would be the one of the person who runs the tests.
fn only_own_clipboard() {
    if !station().is_ok_and(|name| name.starts_with("Service-")) {
        eprintln!("this is the clipboard of a person");
        std::process::exit(97);
    }
}

/// Runs a program in a window station of its own, whose clipboard holds a marker. The clipboard
/// of the person who runs the tests is never opened.
fn with_own_clipboard(text: &str, program: &str, arguments: &[&str]) -> Attempt {
    let everyone = SECURITY_ATTRIBUTES {
        nLength: struct_size::<SECURITY_ATTRIBUTES>(),
        lpSecurityDescriptor: descriptor(
            "D:(A;;GA;;;WD)(A;;GA;;;AC)(A;;GA;;;S-1-15-2-2)S:(ML;;NW;;;LW)",
        )?,
        bInheritHandle: 0,
    };
    // SAFETY: every text ends with a zero and the structure outlives the calls. The handles stay
    // open until this process ends, because its children need them.
    unsafe {
        let station = opened(CreateWindowStationW(
            null(),
            0,
            GENERIC_ALL,
            &raw const everyone,
        ))?;
        check(SetProcessWindowStation(station))?;
        let desktop = opened(CreateDesktopW(
            wide("test").as_ptr(),
            null(),
            null(),
            0,
            GENERIC_ALL,
            &raw const everyone,
        ))?;
        check(SetThreadDesktop(desktop))?;
    }
    clipboard_write(text)?;
    let mut line = format!("\"{program}\"");
    for argument in arguments {
        line.push(' ');
        line.push_str(argument);
    }
    // A child finds this station only by its name.
    let mut place = wide(&format!("{}\\test", station()?));
    // SAFETY: the texts end with a zero and are writable where they must be. Both structures
    // hold numbers and pointers, for which zero means unset. The standard handles are inherited.
    unsafe {
        let mut startup: STARTUPINFOW = zeroed();
        startup.cb = struct_size::<STARTUPINFOW>();
        startup.lpDesktop = place.as_mut_ptr();
        startup.dwFlags = STARTF_USESTDHANDLES;
        startup.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
        startup.hStdError = GetStdHandle(STD_ERROR_HANDLE);
        for handle in [startup.hStdOutput, startup.hStdError] {
            check(SetHandleInformation(
                handle,
                HANDLE_FLAG_INHERIT,
                HANDLE_FLAG_INHERIT,
            ))?;
        }
        let mut child: PROCESS_INFORMATION = zeroed();
        check(CreateProcessW(
            null(),
            wide(&line).as_mut_ptr(),
            null(),
            null(),
            1,
            DETACHED_PROCESS,
            null(),
            null(),
            &raw const startup,
            &raw mut child,
        ))?;
        WaitForSingleObject(child.hProcess, INFINITE);
        let mut code = 1;
        check(GetExitCodeProcess(child.hProcess, &raw mut code))?;
        std::process::exit(code.cast_signed());
    }
}

/// An access list from its text form. It lives as long as this process.
fn descriptor(text: &str) -> io::Result<*mut std::ffi::c_void> {
    let mut list = null_mut();
    // SAFETY: the text ends with a zero and `list` can hold a pointer.
    check(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(text).as_ptr(),
            SDDL_REVISION_1,
            &raw mut list,
            null_mut(),
        )
    })?;
    Ok(list)
}

/// Runs a program that inherits an open file, and tells it the number of the handle.
fn with_open_handle(file: &str, program: &str, arguments: &[&str]) -> Attempt {
    let file = std::fs::File::open(file)?;
    // SAFETY: the handle is open.
    check(unsafe {
        SetHandleInformation(
            file.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        )
    })?;
    Command::new(program)
        .args(arguments)
        .env(
            "RAWBYTE_TEST_HANDLE",
            (file.as_raw_handle() as usize).to_string(),
        )
        .status()
        .map(drop)
}

/// Makes a folder with a file in it, then takes away the rights of everyone.
fn write_locked(rights: &str) -> Attempt {
    let open = "D:P(A;OICI;GA;;;WD)(A;OICI;GA;;;S-1-15-2-2)";
    let attributes = SECURITY_ATTRIBUTES {
        nLength: struct_size::<SECURITY_ATTRIBUTES>(),
        lpSecurityDescriptor: descriptor(open)?,
        bInheritHandle: 0,
    };
    // SAFETY: the name ends with a zero and the structure outlives the call.
    check(unsafe { CreateDirectoryW(wide("locked").as_ptr(), &raw const attributes) })?;
    std::fs::write("locked/file", "x")?;
    let descriptor = descriptor(rights)?;
    // SAFETY: the name ends with a zero and the descriptor is valid.
    check(unsafe {
        SetFileSecurityW(
            wide("locked").as_ptr(),
            DACL_SECURITY_INFORMATION,
            descriptor,
        )
    })?;
    match std::fs::read_dir("locked") {
        Err(_) => Ok(()),
        Ok(_) => Err(io::Error::other("the folder is still open")),
    }
}
