//! An empty desktop for each run, away from the one of the person.
//!
//! A program that uses windows cannot start without a desktop. The usual window station lets every
//! `AppContainer` open the desktop of the person, so a run gets a desktop in another station.
//!
//! A process can create a desktop only in the station that it uses itself, and changing that would
//! take the clipboard away from the engine. The helper does it instead, and keeps the desktop
//! alive until the engine closes its standard input or ends.
#![allow(
    unsafe_code,
    reason = "Windows offers stations and desktops only as C functions"
)]

use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::Child,
    ptr::null,
};

use windows_sys::Win32::{
    Foundation::GENERIC_ALL,
    System::StationsAndDesktops::{
        CreateDesktopW, CreateWindowStationW, GetUserObjectInformationW, HWINSTA,
        SetProcessWindowStation, UOI_NAME,
    },
};

use super::{
    identity::{Descriptor, check, shared_with, struct_size, user},
    wide::wide,
};

/// The first argument of the helper that keeps a desktop.
pub(crate) const DESKTOP: &str = "desktop";

/// Reading its name, using short texts that programs share, and nothing else. In particular no
/// clipboard and no screen.
const STATION_RIGHTS: &str = "0x20022";
/// Reading, writing and creating windows and menus, but not changing who may use the desktop.
const DESKTOP_RIGHTS: &str = "0x201cf";
const LONGEST_NAME: u64 = 512;

/// The engine's side. Dropping it removes the desktop.
pub(super) struct Desktop {
    child: Child,
    name: String,
}

impl Desktop {
    pub(super) fn create(helper: &Path, package: &str) -> io::Result<Self> {
        let mut desktop = Self {
            child: crate::helper::start(helper, &[DESKTOP, package])?,
            name: String::new(),
        };
        let out = desktop
            .child
            .stdout
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        BufReader::new(out.take(LONGEST_NAME)).read_line(&mut desktop.name)?;
        if desktop.name.pop() != Some('\n') {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(desktop)
    }

    /// `station\desktop`, as a new process needs it.
    pub(super) fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The helper's side: creates the desktop for a package and waits.
pub(crate) fn keep(arguments: &[OsString]) -> io::Result<()> {
    let [package] = arguments else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let package = package.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    // All runs of a sign-in session share one station, because only an administrator can name it.
    // So its list names no single run. Each desktop does.
    let station_rights = Descriptor::parse(&format!(
        "D:P(A;;GA;;;{user})(A;;{STATION_RIGHTS};;;WD)(A;;{STATION_RIGHTS};;;AC)\
         (A;;{STATION_RIGHTS};;;S-1-15-2-2)S:(ML;;NW;;;LW)",
        user = user()?,
    ))?;
    let attributes = station_rights.attributes();
    // SAFETY: the access list outlives the call, and without a name Windows chooses it.
    let station = unsafe { CreateWindowStationW(null(), 0, GENERIC_ALL, &raw const attributes) };
    if station.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the station is open, and stays so until this process ends.
    check(unsafe { SetProcessWindowStation(station) })?;

    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let name = format!("run-{:016x}", u64::from_ne_bytes(random));
    let wide_name = wide(&name)?;
    let rights = shared_with(package, DESKTOP_RIGHTS)?;
    let attributes = rights.attributes();
    // SAFETY: the name ends with a zero, the access list outlives the call, and the unused
    // arguments must be null. The desktop stays open until this process ends.
    let desktop = unsafe {
        CreateDesktopW(
            wide_name.as_ptr(),
            null(),
            null(),
            0,
            GENERIC_ALL,
            &raw const attributes,
        )
    };
    if desktop.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut out = io::stdout();
    writeln!(out, "{}\\{name}", station_name(station)?)?;
    out.flush()?;
    io::copy(&mut io::stdin(), &mut io::sink()).map(drop)
}

fn station_name(station: HWINSTA) -> io::Result<String> {
    let mut name = [0_u16; 128];
    let mut size = 0;
    // SAFETY: the station is open and the buffer has the stated size.
    check(unsafe {
        GetUserObjectInformationW(
            station,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            struct_size::<[u16; 128]>(),
            &raw mut size,
        )
    })?;
    let name: Vec<u16> = name.into_iter().take_while(|unit| *unit != 0).collect();
    String::from_utf16(&name).map_err(io::Error::other)
}
