//! Small files that must survive a crash.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    thread::sleep,
    time::Duration,
};

/// Virus scanners and search indexers open new files for a moment, and Windows then refuses to
/// replace them.
const RENAME_ATTEMPTS: u32 = 5;
const RENAME_PAUSE: Duration = Duration::from_millis(20);

/// Replaces a file so that a crash leaves either the old or the new content.
pub(crate) fn save(path: &Path, content: &[u8]) -> io::Result<()> {
    write(path, content, true)
}

/// Like [`save`], but a power cut may lose the newest content or damage the file. It is for
/// values that change with every action.
pub(crate) fn save_quickly(path: &Path, content: &[u8]) -> io::Result<()> {
    write(path, content, false)
}

fn write(path: &Path, content: &[u8], durable: bool) -> io::Result<()> {
    let mut name = path
        .file_name()
        .ok_or(io::ErrorKind::InvalidInput)?
        .to_owned();
    name.push(".new");
    let temporary = path.with_file_name(name);
    let mut file = File::create(&temporary)?;
    file.write_all(content)?;
    if durable {
        file.sync_all()?;
    }
    drop(file);
    let mut attempt = 1;
    loop {
        match fs::rename(&temporary, path) {
            Err(error)
                if error.kind() == io::ErrorKind::PermissionDenied && attempt < RENAME_ATTEMPTS =>
            {
                attempt = attempt.saturating_add(1);
                sleep(RENAME_PAUSE);
            }
            result => return result,
        }
    }
}

/// Reads a file of at most `limit` bytes. `None` means that there is no file.
pub(crate) fn load(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut content = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut content)?;
    if u64::try_from(content.len()).is_ok_and(|size| size <= limit) {
        Ok(Some(content))
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the file is too large",
        ))
    }
}

/// Removes a file that may be missing.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Creates a folder that only this user can open.
///
/// On Windows the folder takes the access list of the user's own data folder, which other users
/// cannot open either.
pub(crate) fn private_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        builder.mode(0o700).create(path)?;
        // It may have existed with other rights.
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    builder.create(path)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{load, remove, save, save_quickly};

    #[test]
    fn files_are_replaced_and_limited() {
        let folder = crate::testing::Folder::new();
        let path = folder.path().join("file");
        assert_eq!(load(&path, 10).unwrap(), None);
        save(&path, b"one").unwrap();
        save_quickly(&path, b"two").unwrap();
        assert_eq!(load(&path, 3).unwrap().unwrap(), b"two");
        assert!(load(&path, 2).is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        remove(&path).unwrap();
        remove(&path).unwrap();
        assert_eq!(load(&path, 10).unwrap(), None);
    }
}
