//! Opens files that a path from outside names, without being led to another file.
//!
//! A name is checked before the system sees it, because only opening a network path can already
//! send the user's sign-in to another computer. The opened file is then checked again: the system
//! says where the handle really points, so a link that is swapped in between is noticed.

use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    path::{Component, Path, PathBuf},
};

use thiserror::Error;

use crate::system;

/// Why a path was refused.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PathError {
    /// The path does not start at the root of a local disk.
    #[error("the path must be a full path on a local disk")]
    NotLocal,
    /// The path leaves the folder that it belongs to.
    #[error("the path leaves its folder")]
    Outside,
    /// A part of the path is a device, another stream of a file, or is read differently by
    /// different parts of the system.
    #[error("the path has a name that does not mean a normal file")]
    UnclearName,
    /// The path goes through a link.
    #[error("the path goes through a link")]
    Link,
    /// The file has a second name elsewhere, so it could be a private file from another folder.
    #[error("the file has a second name elsewhere")]
    SecondName,
    /// It is a folder, a device or a pipe.
    #[error("this is not a normal file")]
    NotAFile,
    /// The program does not lie in a folder that only an administrator can change.
    #[error("the program is not in a folder of the system")]
    NotInstalled,
    /// It is not a program that this system can start directly.
    #[error("the file is not a program for this system")]
    NotAProgram,
    /// The system refused.
    #[error("the system cannot open it")]
    System(#[source] io::Error),
}

impl From<io::Error> for PathError {
    fn from(error: io::Error) -> Self {
        Self::System(error)
    }
}

/// Whether this is one file name that means the same on every system.
pub(crate) fn is_plain_name(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let has_odd_character = name
        .chars()
        .any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c));
    !name.is_empty() && name.len() <= 200 && !has_odd_character && !is_unclear(name)
}

/// Names that Windows reads as something else: devices, and names whose end it cuts off.
fn is_unclear(name: &str) -> bool {
    if name.ends_with(['.', ' ']) {
        return true;
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_uppercase();
    let is_numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            let mut rest = rest.chars();
            matches!(rest.next(), Some('0'..='9' | '¹' | '²' | '³')) && rest.next().is_none()
        })
    };
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || is_numbered("COM")
        || is_numbered("LPT")
}

fn check_part(part: &OsStr) -> Result<(), PathError> {
    let bytes = part.as_encoded_bytes();
    if bytes.contains(&0) {
        return Err(PathError::UnclearName);
    }
    if cfg!(windows) {
        let text = part.to_string_lossy();
        if text.contains(':') || is_unclear(&text) {
            return Err(PathError::UnclearName);
        }
    }
    Ok(())
}

/// Refuses everything but a full path on a local disk. Nothing is opened.
pub(crate) fn check_full(path: &Path) -> Result<(), PathError> {
    if !path.is_absolute() {
        return Err(PathError::NotLocal);
    }
    for part in path.components() {
        match part {
            Component::Prefix(prefix) => {
                use std::path::Prefix::{Disk, VerbatimDisk};
                if !matches!(prefix.kind(), Disk(_) | VerbatimDisk(_)) {
                    return Err(PathError::NotLocal);
                }
            }
            Component::RootDir => {}
            Component::Normal(name) => check_part(name)?,
            Component::CurDir | Component::ParentDir => return Err(PathError::Outside),
        }
    }
    Ok(())
}

/// Refuses a path that is not plainly inside a folder. Nothing is opened.
fn check_inner(path: &Path) -> Result<(), PathError> {
    let mut parts = path.components().peekable();
    if parts.peek().is_none() {
        return Err(PathError::Outside);
    }
    for part in parts {
        match part {
            Component::Normal(name) => check_part(name)?,
            _ => return Err(PathError::Outside),
        }
    }
    Ok(())
}

/// Whether a file with several names is acceptable.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Names {
    One,
    /// For programs that a person chose. Package managers link them.
    Several,
}

/// Opens a file inside a trusted folder. No part of `inner` may be a link.
pub(crate) fn open_inside(folder: &Path, inner: &Path, names: Names) -> Result<File, PathError> {
    check_full(folder)?;
    check_inner(inner)?;
    let folder = fs::canonicalize(folder)?;
    let mut place = folder.clone();
    // A link in the middle is refused before the system follows it, since it can point to another
    // computer.
    for part in inner.components() {
        place.push(part);
        if is_link(&fs::symlink_metadata(&place)?) {
            return Err(PathError::Link);
        }
    }
    let file = open_unfollowed(&place)?;
    check_file(&file)?;
    if !system::is_at(&file, &place)? {
        return Err(PathError::Link);
    }
    if names == Names::One && system::names(&file)? != 1 {
        return Err(PathError::SecondName);
    }
    Ok(file)
}

/// Opens a program that a person chose. Links lead to the real file, whose path is returned.
pub(crate) fn open_program(path: &Path) -> Result<(File, PathBuf), PathError> {
    check_full(path)?;
    let real = fs::canonicalize(path)?;
    check_full(&real)?;
    let file = open_unfollowed(&real)?;
    check_file(&file)?;
    if !system::is_at(&file, &real)? {
        return Err(PathError::Link);
    }
    Ok((file, real))
}

fn check_file(file: &File) -> Result<(), PathError> {
    let facts = file.metadata()?;
    if is_link(&facts) {
        return Err(PathError::Link);
    }
    if !facts.is_file() {
        return Err(PathError::NotAFile);
    }
    Ok(())
}

#[cfg(windows)]
fn is_link(facts: &fs::Metadata) -> bool {
    use std::os::windows::fs::FileTypeExt;
    let kind = facts.file_type();
    // Junctions count as links to a folder.
    kind.is_symlink() || kind.is_symlink_dir() || kind.is_symlink_file()
}

#[cfg(unix)]
fn is_link(facts: &fs::Metadata) -> bool {
    facts.file_type().is_symlink()
}

#[cfg(windows)]
fn open_unfollowed(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    /// `FILE_FLAG_OPEN_REPARSE_POINT`: opens a link itself.
    const ITSELF: u32 = 0x0020_0000;
    /// `SECURITY_IDENTIFICATION`: if this were a pipe, its owner could not act as this user.
    const IDENTIFY_ONLY: u32 = 1 << 16;
    OpenOptions::new()
        .read(true)
        .custom_flags(ITSELF)
        .security_qos_flags(IDENTIFY_ONLY)
        .open(path)
}

#[cfg(unix)]
fn open_unfollowed(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    // Without `O_NONBLOCK`, opening a pipe that nobody writes to would wait forever.
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, fs, path::Path};

    use proptest::prelude::*;

    #[cfg(windows)]
    use super::check_full;
    use super::{Names, PathError, is_plain_name, open_inside, open_program};

    #[test]
    fn plain_files_open() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("sub")).unwrap();
        fs::write(folder.path().join("sub").join("a.txt"), "x").unwrap();
        assert!(open_inside(folder.path(), Path::new("sub/a.txt"), Names::One).is_ok());
        assert!(open_program(&folder.path().join("sub").join("a.txt")).is_ok());
    }

    #[test]
    fn paths_that_leave_the_folder_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("sub")).unwrap();
        fs::write(folder.path().join("secret"), "x").unwrap();
        let full = folder.path().join("secret");
        for inner in [
            "../secret",
            "a/../../secret",
            "",
            ".",
            "/secret",
            full.to_str().unwrap(),
        ] {
            let opened = open_inside(&folder.path().join("sub"), Path::new(inner), Names::One);
            assert!(
                matches!(opened, Err(PathError::Outside)),
                "{inner}: {opened:?}"
            );
        }
    }

    #[test]
    fn a_folder_is_not_a_file() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("sub")).unwrap();
        assert!(open_inside(folder.path(), Path::new("sub"), Names::One).is_err());
    }

    #[test]
    fn a_file_with_a_second_name_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("secret"), "x").unwrap();
        fs::create_dir(folder.path().join("sub")).unwrap();
        fs::hard_link(folder.path().join("secret"), folder.path().join("sub/a")).unwrap();
        let open = |names| open_inside(&folder.path().join("sub"), Path::new("a"), names);
        assert!(matches!(open(Names::One), Err(PathError::SecondName)));
        assert!(open(Names::Several).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn junctions_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("private")).unwrap();
        fs::write(folder.path().join("private/secret"), "x").unwrap();
        fs::create_dir(folder.path().join("project")).unwrap();
        // The program that makes junctions belongs to the shell. The paths come from this test.
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(folder.path().join("project").join("link"))
            .arg(folder.path().join("private"))
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(folder.path().join("project/link/secret").is_file());
        let opened = open_inside(
            &folder.path().join("project"),
            Path::new("link/secret"),
            Names::One,
        );
        assert!(matches!(opened, Err(PathError::Link)), "{opened:?}");
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_and_pipes_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("secret"), "x").unwrap();
        std::os::unix::fs::symlink("secret", folder.path().join("link")).unwrap();
        let opened = open_inside(folder.path(), Path::new("link"), Names::One);
        assert!(matches!(opened, Err(PathError::Link)), "{opened:?}");
        assert!(open_program(&folder.path().join("link")).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn devices_streams_and_network_paths_are_refused_before_opening() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.txt"), "x").unwrap();
        for inner in [
            "NUL",
            "a.txt:hidden",
            "a.txt::$DATA",
            "a.txt.",
            "a.txt ",
            "COM1.log",
        ] {
            let opened = open_inside(folder.path(), Path::new(inner), Names::One);
            assert!(matches!(opened, Err(PathError::UnclearName)), "{inner}");
        }
        for path in [
            r"\\127.0.0.1\share\a",
            r"\\?\UNC\127.0.0.1\share\a",
            r"\\.\pipe\a",
            r"\\?\GLOBALROOT\Device\Null",
            r"\\.\C:\a",
            r"C:a",
            r"\a",
            "a",
        ] {
            assert!(
                matches!(check_full(Path::new(path)), Err(PathError::NotLocal)),
                "{path}"
            );
        }
    }

    proptest! {
        #[test]
        fn a_plain_name_is_one_part_of_a_path(name in any::<String>()) {
            if is_plain_name(OsStr::new(&name)) {
                let path = Path::new("folder").join(&name);
                prop_assert_eq!(path.components().count(), 2);
                prop_assert_eq!(path.file_name(), Some(OsStr::new(&name)));
            }
        }
    }
}
