//! Facts about files that the standard library does not offer.
#![allow(
    unsafe_code,
    reason = "Windows tells the real path, names and streams of a file only through C functions"
)]

use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    mem::zeroed,
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, RawHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::ERROR_HANDLE_EOF,
    Security::{
        Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW},
        DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FileStreamInfo, GetDiskFreeSpaceExW, GetFileInformationByHandle,
        GetFileInformationByHandleEx, GetFinalPathNameByHandleW,
    },
    System::{Com::CoTaskMemFree, SystemInformation::GetSystemWindowsDirectoryW},
    UI::Shell::{
        FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    },
};

use super::{
    identity::{Rights, check},
    wide::wide,
};

/// The full path that an open handle leads to.
fn real_path(handle: RawHandle) -> io::Result<PathBuf> {
    let mut text = vec![0_u16; 512];
    loop {
        let room = u32::try_from(text.len()).unwrap_or(u32::MAX);
        // SAFETY: the handle is open and the buffer has the stated length.
        let length =
            unsafe { GetFinalPathNameByHandleW(handle, text.as_mut_ptr(), room, 0) } as usize;
        if length == 0 {
            return Err(io::Error::last_os_error());
        }
        if let Some(path) = text.get(..length)
            && length < text.len()
        {
            return Ok(OsString::from_wide(path).into());
        }
        if length > 40_000 {
            return Err(io::ErrorKind::InvalidFilename.into());
        }
        text.resize(length.saturating_add(1), 0);
    }
}

/// Whether an open file really lies at this path.
pub(crate) fn is_at(file: &File, path: &Path) -> io::Result<bool> {
    let lower = |path: &Path| path.as_os_str().to_string_lossy().to_lowercase();
    Ok(lower(&real_path(file.as_raw_handle())?) == lower(path))
}

/// Under how many names a file is known.
pub(crate) fn names(file: &File) -> io::Result<u64> {
    // SAFETY: the structure holds only numbers, for which zero is valid.
    let mut facts: BY_HANDLE_FILE_INFORMATION = unsafe { zeroed() };
    // SAFETY: the handle is open and `facts` can hold the result.
    check(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut facts) })?;
    Ok(facts.nNumberOfLinks.into())
}

/// The space that a file or folder takes with all its named streams.
///
/// A file that was only made longer already takes the space, and a sparse one can claim more than
/// it takes. The larger number counts.
pub(crate) fn size_on_disk(path: &Path) -> io::Result<u64> {
    const WORDS: usize = 8 * 1024;
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut buffer = vec![0_u64; WORDS];
    // SAFETY: the handle is open and the buffer has the stated size.
    let got = check(unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStreamInfo,
            buffer.as_mut_ptr().cast(),
            64 * 1024,
        )
    });
    if let Err(error) = got {
        // A folder without streams has nothing to list.
        return if error.raw_os_error() == Some(ERROR_HANDLE_EOF.cast_signed()) {
            Ok(0)
        } else if error.raw_os_error() == Some(234) {
            // `ERROR_MORE_DATA`: so many streams that they do not fit. No normal tool does this.
            Ok(u64::MAX)
        } else {
            Err(error)
        };
    }
    let mut total = 0_u64;
    let mut at = 0_usize;
    // Each entry starts on eight bytes: next entry (4), name length (4), size (8), allocated (8).
    loop {
        let word = |index: usize| buffer.get(at.saturating_add(index)).copied();
        let (Some(first), Some(size), Some(allocated)) = (word(0), word(1), word(2)) else {
            break;
        };
        total = total.saturating_add(size.max(allocated));
        let [a, b, c, d, ..] = first.to_ne_bytes();
        let next = u32::from_ne_bytes([a, b, c, d]) as usize;
        if next == 0 {
            break;
        }
        at = at.saturating_add(next / 8);
    }
    Ok(total)
}

/// Free bytes for this person on the disk of a folder.
pub(crate) fn free_space(folder: &Path) -> io::Result<u64> {
    let folder = wide(folder)?;
    let mut free = 0;
    // SAFETY: the path ends with a zero and `free` can hold the result.
    check(unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), &raw mut free, null_mut(), null_mut()) })?;
    Ok(free)
}

/// Gives the person full access again to files that a program locked with its own access list.
pub(crate) fn unlock_tree(path: &Path) {
    let Ok(rights) = Rights::owner_only() else {
        return;
    };
    let mut waiting = vec![path.to_owned()];
    while let Some(path) = waiting.pop() {
        // A link leads out of the folder, and what it names must keep its rights.
        let Ok(facts) = std::fs::symlink_metadata(&path) else {
            unlock(&path, &rights);
            continue;
        };
        if facts.is_symlink() {
            continue;
        }
        unlock(&path, &rights);
        if facts.is_dir()
            && let Ok(entries) = std::fs::read_dir(&path)
        {
            waiting.extend(entries.flatten().map(|entry| entry.path()));
        }
    }
}

fn unlock(path: &Path, rights: &super::identity::Descriptor) {
    let Ok(path) = wide(path) else { return };
    let attributes = rights.attributes();
    let (mut present, mut defaulted) = (0, 0);
    let mut list = null_mut();
    // SAFETY: the descriptor is valid and the three places can hold the results.
    let read = unsafe {
        GetSecurityDescriptorDacl(
            attributes.lpSecurityDescriptor,
            &raw mut present,
            &raw mut list,
            &raw mut defaulted,
        )
    };
    if read != 0 {
        // Failing means that the file stays, and the next start tries again.
        // SAFETY: the path ends with a zero, and `list` points into `rights`.
        unsafe {
            SetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                list,
                null(),
            )
        };
    }
}

/// Folders that only an administrator can change.
pub(crate) struct SystemFolders {
    pub(crate) windows: PathBuf,
    programs: Vec<PathBuf>,
}

impl SystemFolders {
    pub(crate) fn contain(&self, path: &Path) -> bool {
        let path = super::plain(path);
        let is_in = |folder: &PathBuf| {
            let lower = |path: &Path| path.to_string_lossy().to_lowercase();
            Path::new(&lower(&path)).starts_with(lower(folder))
        };
        is_in(&self.windows.join("System32")) || self.programs.iter().any(is_in)
    }
}

pub(crate) fn system_folders() -> io::Result<SystemFolders> {
    let mut text = [0_u16; 260];
    // SAFETY: the buffer has the stated length.
    let length = unsafe { GetSystemWindowsDirectoryW(text.as_mut_ptr(), 260) } as usize;
    let windows = text
        .get(..length)
        .filter(|text| !text.is_empty())
        .ok_or_else(io::Error::last_os_error)?;
    let programs = [FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86]
        .iter()
        .filter_map(|folder| {
            let mut text = null_mut();
            // SAFETY: the identifier is a constant and `text` can hold a pointer.
            let result = unsafe {
                SHGetKnownFolderPath(
                    folder,
                    KF_FLAG_DEFAULT.cast_unsigned(),
                    null_mut(),
                    &raw mut text,
                )
            };
            let mut units = Vec::new();
            if result >= 0 {
                let mut at = text.cast_const();
                // SAFETY: on success the text ends with a zero, and reading stops there.
                while unsafe { *at } != 0 {
                    // SAFETY: as above.
                    units.push(unsafe { *at });
                    // SAFETY: as above. The zero lies in the same allocation.
                    at = unsafe { at.add(1) };
                }
            }
            // SAFETY: the caller must free the text also after a failure, and null is accepted.
            unsafe { CoTaskMemFree(text.cast()) };
            (!units.is_empty()).then(|| OsString::from_wide(&units).into())
        })
        .collect();
    Ok(SystemFolders {
        windows: OsString::from_wide(windows).into(),
        programs,
    })
}
