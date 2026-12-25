//! The file of a vault on disk.

use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use crate::VaultError;

/// Largest file, which leaves room for several thousand entries.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) struct VaultFile {
    path: PathBuf,
}

impl VaultFile {
    pub(crate) fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    fn beside(&self, suffix: &str) -> PathBuf {
        let mut name = OsString::from(&self.path);
        name.push(suffix);
        PathBuf::from(name)
    }

    /// Waits until no other program uses the file. The system releases it when a program ends.
    ///
    /// The lock is a file of its own, because the vault itself is replaced on every change.
    pub(crate) fn lock(&self) -> Result<File, VaultError> {
        let path = self.beside(".lock");
        refuse_link(&path)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        let file = private(&mut options).open(path)?;
        file.lock()?;
        Ok(file)
    }

    pub(crate) fn exists(&self) -> Result<bool, VaultError> {
        Ok(refuse_link(&self.path)?)
    }

    pub(crate) fn read(&self) -> Result<Vec<u8>, VaultError> {
        if !self.exists()? {
            return Err(VaultError::Missing);
        }
        let mut content = Vec::new();
        File::open(&self.path)?
            .take(MAX_BYTES.saturating_add(1))
            .read_to_end(&mut content)?;
        if is_too_large(&content) {
            return Err(VaultError::Damaged);
        }
        Ok(content)
    }

    /// Replaces the whole file, so that a crash leaves either the old or the new one. The caller
    /// holds the lock.
    pub(crate) fn replace(&self, content: &[u8]) -> Result<(), VaultError> {
        if is_too_large(content) {
            return Err(VaultError::Full);
        }
        let temporary = self.beside(".new");
        // A leftover of a crash.
        remove_if_there(&temporary)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        let written = private(&mut options)
            .open(&temporary)
            .and_then(|mut file| {
                file.write_all(content)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&temporary, &self.path));
        if let Err(error) = written {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
        // The rename itself must reach the device too.
        #[cfg(unix)]
        if let Some(folder) = self.path.parent() {
            let folder = if folder.as_os_str().is_empty() {
                Path::new(".")
            } else {
                folder
            };
            File::open(folder)?.sync_all()?;
        }
        Ok(())
    }
}

fn is_too_large(content: &[u8]) -> bool {
    u64::try_from(content.len()).map_or(true, |size| size > MAX_BYTES)
}

/// Whether a plain file is there. Anything else in its place is an error, because following a link
/// would read or write somewhere else.
fn refuse_link(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a link or folder is where a file belongs",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Only the user may read the file. On Windows the access list of the folder decides.
#[cfg(unix)]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600)
}

#[cfg(not(unix))]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}
