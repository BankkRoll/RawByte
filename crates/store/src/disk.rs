//! The only module that touches files, apart from SQLite's own access in `database`.
//!
//! Keeping access in one place lets tests inject failures, and lets a later version encrypt
//! everything without changing its callers.

use std::{
    ffi::OsString,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

use crate::error::{Result, StoreError};

/// What is at a path. Links are reported as links and never followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    File {
        size: u64,
    },
    Folder,
    /// A symbolic link, junction, device or other special file.
    Other,
}

pub(crate) trait DiskFile: Write + Send {
    /// Forces the content to the device.
    fn sync(&mut self) -> io::Result<()>;
}

pub(crate) trait Disk: Send + Sync + fmt::Debug {
    /// Creates a file that must not exist yet.
    fn create(&self, path: &Path) -> io::Result<Box<dyn DiskFile>>;
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>>;
    /// Forces a file that SQLite wrote to the device.
    fn flush(&self, path: &Path) -> io::Result<()>;
    /// Moves a file or folder, replacing an existing file.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    fn remove_folder(&self, path: &Path) -> io::Result<()>;
    fn create_folder(&self, path: &Path) -> io::Result<()>;
    /// Forces new names in a folder to the device.
    fn sync_folder(&self, path: &Path) -> io::Result<()>;
    fn kind(&self, path: &Path) -> io::Result<Option<Kind>>;
    fn list(&self, path: &Path) -> io::Result<Vec<OsString>>;
}

/// The real file system.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SystemDisk;

impl DiskFile for File {
    fn sync(&mut self) -> io::Result<()> {
        self.sync_all()
    }
}

impl Disk for SystemDisk {
    fn create(&self, path: &Path) -> io::Result<Box<dyn DiskFile>> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        Ok(Box::new(private(&mut options).open(path)?))
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(File::open(path)?))
    }

    fn flush(&self, path: &Path) -> io::Result<()> {
        OpenOptions::new().write(true).open(path)?.sync_all()
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        patiently(|| fs::rename(from, to))
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        patiently(|| fs::remove_file(path))
    }

    fn remove_folder(&self, path: &Path) -> io::Result<()> {
        patiently(|| fs::remove_dir_all(path))
    }

    fn create_folder(&self, path: &Path) -> io::Result<()> {
        #[cfg(unix)]
        {
            let mut builder = fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(path)
        }
        #[cfg(not(unix))]
        fs::create_dir(path)
    }

    #[cfg(unix)]
    fn sync_folder(&self, path: &Path) -> io::Result<()> {
        File::open(path)?.sync_all()
    }

    /// COMPAT: Windows cannot open a folder for flushing. NTFS writes its log in order, so the
    /// next database commit, which is flushed, also carries every earlier rename.
    #[cfg(not(unix))]
    fn sync_folder(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }

    fn kind(&self, path: &Path) -> io::Result<Option<Kind>> {
        match fs::symlink_metadata(path) {
            Ok(found) if found.is_file() => Ok(Some(Kind::File { size: found.len() })),
            Ok(found) if found.is_dir() => Ok(Some(Kind::Folder)),
            Ok(_) => Ok(Some(Kind::Other)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn list(&self, path: &Path) -> io::Result<Vec<OsString>> {
        fs::read_dir(path)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect()
    }
}

/// Copies a file to a new name and forces it to the device.
pub(crate) fn copy_file(disk: &dyn Disk, from: &Path, to: &Path) -> Result<()> {
    let mut source = disk.open(from).map_err(StoreError::io("open", from))?;
    let mut target = disk.create(to).map_err(StoreError::io("create", to))?;
    let copied = io::copy(&mut source, &mut target).and_then(|_| target.sync());
    drop(target);
    copied.map_err(|error| {
        let _ = disk.remove_file(to);
        StoreError::io("write", to)(error)
    })
}

/// Holds a project for this process. The system releases it when the process ends in any way.
#[derive(Debug)]
pub(crate) struct ProjectLock {
    _file: File,
}

impl ProjectLock {
    pub(crate) fn acquire(path: &Path) -> Result<Self> {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        let file = private(&mut options)
            .open(path)
            .map_err(|error| match error.kind() {
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                    StoreError::ReadOnly(path.to_owned())
                }
                _ => StoreError::io("open", path)(error),
            })?;
        match lock_patiently(&file) {
            Ok(()) => Ok(Self { _file: file }),
            Err(fs::TryLockError::WouldBlock) => Err(StoreError::InUse),
            Err(fs::TryLockError::Error(error)) => Err(StoreError::io("lock", path)(error)),
        }
    }
}

/// COMPAT: a process that starts another one is copied first on Unix, and the copy holds every open
/// lock until the new program runs. A project that was just closed is therefore free only shortly
/// after.
#[cfg(unix)]
fn lock_patiently(file: &File) -> std::result::Result<(), fs::TryLockError> {
    for wait_ms in [1, 5, 20, 80, 300] {
        match file.try_lock() {
            Err(fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(wait_ms));
            }
            other => return other,
        }
    }
    file.try_lock()
}

#[cfg(not(unix))]
fn lock_patiently(file: &File) -> std::result::Result<(), fs::TryLockError> {
    file.try_lock()
}

/// Captured traffic holds live sessions, so other users of the machine may not read new files.
/// On Windows the folder's inherited access list already decides this.
#[cfg(unix)]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600)
}

#[cfg(not(unix))]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

/// COMPAT: virus scanners and search indexers on Windows hold new files open for a moment, which
/// makes a rename or removal fail with a sharing error. It works shortly after.
#[cfg(windows)]
fn patiently<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    for wait_ms in [1, 5, 20, 80, 300] {
        match action() {
            Err(error)
                if error.kind() == io::ErrorKind::PermissionDenied
                    || matches!(
                        error.raw_os_error(),
                        Some(SHARING_VIOLATION | LOCK_VIOLATION)
                    ) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(wait_ms));
            }
            result => return result,
        }
    }
    action()
}

#[cfg(not(windows))]
fn patiently<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    action()
}

/// Reads a whole file, refusing one that is larger than `limit`.
pub(crate) fn read_small(
    disk: &dyn Disk,
    path: &Path,
    what: &'static str,
    limit: u64,
) -> Result<Vec<u8>> {
    let mut content = Vec::new();
    disk.open(path)
        .map_err(StoreError::io("open", path))?
        .take(limit.saturating_add(1))
        .read_to_end(&mut content)
        .map_err(StoreError::io("read", path))?;
    if u64::try_from(content.len()).is_ok_and(|size| size <= limit) {
        Ok(content)
    } else {
        Err(StoreError::TooLarge { what, limit })
    }
}

/// Replaces a file so that a reader sees either the old or the new content, never a mix.
///
/// `temporary` must be on the same volume as `path`.
pub(crate) fn replace(
    disk: &dyn Disk,
    temporary: &Path,
    path: &Path,
    content: &[u8],
) -> Result<()> {
    let written = disk.create(temporary).and_then(|mut file| {
        file.write_all(content)?;
        file.sync()
    });
    if let Err(error) = written.and_then(|()| disk.rename(temporary, path)) {
        // The temporary file is removed again on the next open if this fails too.
        let _ = disk.remove_file(temporary);
        return Err(StoreError::io("write", path)(error));
    }
    if let Some(folder) = path.parent() {
        disk.sync_folder(folder)
            .map_err(StoreError::io("flush", folder))?;
    }
    // COMPAT: see `SystemDisk::sync_folder`. No database commit may follow here, and flushing the
    // file under its new name writes the log that holds the rename.
    #[cfg(windows)]
    disk.flush(path).map_err(StoreError::io("flush", path))?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod faults {
    //! A disk that fails on request.

    use std::{
        ffi::OsString,
        io::{self, Read, Write},
        path::{Path, PathBuf},
        sync::{
            Arc, Mutex,
            atomic::{AtomicU64, Ordering::SeqCst},
        },
    };

    use super::{Disk, DiskFile, Kind, SystemDisk};

    /// One change to the disk, or one request to make changes durable.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) enum Step {
        /// The content of a file was forced to the device.
        Flush(PathBuf),
        Rename(PathBuf, PathBuf),
        CreateFolder(PathBuf),
        SyncFolder(PathBuf),
    }

    /// Stops writing after a number of bytes, as a full disk does, or fails the nth action.
    #[derive(Clone, Debug)]
    pub(crate) struct FaultyDisk {
        pub(crate) bytes_left: Arc<AtomicU64>,
        pub(crate) actions_left: Arc<AtomicU64>,
        pub(crate) steps: Arc<Mutex<Vec<Step>>>,
    }

    impl FaultyDisk {
        pub(crate) fn healthy() -> Self {
            Self {
                bytes_left: Arc::new(AtomicU64::new(u64::MAX)),
                actions_left: Arc::new(AtomicU64::new(u64::MAX)),
                steps: Arc::default(),
            }
        }

        fn note(&self, step: Step) {
            self.steps.lock().unwrap().push(step);
        }

        fn act(&self) -> io::Result<()> {
            self.actions_left
                .try_update(SeqCst, SeqCst, |left| left.checked_sub(1))
                .map(drop)
                .map_err(|_| io::Error::other("injected failure"))
        }
    }

    struct FaultyFile {
        file: Box<dyn DiskFile>,
        path: PathBuf,
        disk: FaultyDisk,
    }

    impl Write for FaultyFile {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let left = self.disk.bytes_left.load(SeqCst);
            let size = usize::try_from(left).unwrap_or(usize::MAX).min(bytes.len());
            if size == 0 && !bytes.is_empty() {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let size = self.file.write(&bytes[..size])?;
            self.disk.bytes_left.fetch_sub(size as u64, SeqCst);
            Ok(size)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }

    impl DiskFile for FaultyFile {
        fn sync(&mut self) -> io::Result<()> {
            self.disk.act()?;
            self.disk.note(Step::Flush(self.path.clone()));
            self.file.sync()
        }
    }

    impl Disk for FaultyDisk {
        fn create(&self, path: &Path) -> io::Result<Box<dyn DiskFile>> {
            self.act()?;
            Ok(Box::new(FaultyFile {
                file: SystemDisk.create(path)?,
                path: path.to_owned(),
                disk: self.clone(),
            }))
        }

        fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
            self.act()?;
            SystemDisk.open(path)
        }

        fn flush(&self, path: &Path) -> io::Result<()> {
            self.act()?;
            self.note(Step::Flush(path.to_owned()));
            SystemDisk.flush(path)
        }

        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.act()?;
            self.note(Step::Rename(from.to_owned(), to.to_owned()));
            SystemDisk.rename(from, to)
        }

        fn remove_file(&self, path: &Path) -> io::Result<()> {
            self.act()?;
            SystemDisk.remove_file(path)
        }

        fn remove_folder(&self, path: &Path) -> io::Result<()> {
            self.act()?;
            SystemDisk.remove_folder(path)
        }

        fn create_folder(&self, path: &Path) -> io::Result<()> {
            self.act()?;
            self.note(Step::CreateFolder(path.to_owned()));
            SystemDisk.create_folder(path)
        }

        fn sync_folder(&self, path: &Path) -> io::Result<()> {
            self.act()?;
            self.note(Step::SyncFolder(path.to_owned()));
            SystemDisk.sync_folder(path)
        }

        fn kind(&self, path: &Path) -> io::Result<Option<Kind>> {
            SystemDisk.kind(path)
        }

        fn list(&self, path: &Path) -> io::Result<Vec<OsString>> {
            SystemDisk.list(path)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::atomic::Ordering::SeqCst};

    use super::{SystemDisk, faults::FaultyDisk, read_small, replace};
    use crate::error::StoreError;

    #[test]
    fn a_failed_replace_leaves_the_old_content() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("file");
        let temporary = folder.path().join("file.new");
        replace(&SystemDisk, &temporary, &path, b"old").unwrap();
        for actions in 0..3 {
            let disk = FaultyDisk::healthy();
            disk.actions_left.store(actions, SeqCst);
            assert!(replace(&disk, &temporary, &path, b"new").is_err());
            assert_eq!(fs::read(&path).unwrap(), b"old");
            let _ = fs::remove_file(&temporary);
        }
        let disk = FaultyDisk::healthy();
        disk.bytes_left.store(2, SeqCst);
        let error = replace(&disk, &temporary, &path, b"new").unwrap_err();
        assert!(error.is_storage_full());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert!(!temporary.exists());
    }

    #[test]
    fn refuses_a_file_over_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("file");
        fs::write(&path, b"12345").unwrap();
        assert_eq!(read_small(&SystemDisk, &path, "file", 5).unwrap(), b"12345");
        assert!(matches!(
            read_small(&SystemDisk, &path, "file", 4),
            Err(StoreError::TooLarge { limit: 4, .. })
        ));
    }

    #[cfg(windows)]
    #[test]
    fn waits_for_a_file_that_another_program_holds_briefly() {
        use std::os::windows::fs::OpenOptionsExt;

        use super::{Disk, Kind, patiently};

        let folder = tempfile::tempdir().unwrap();
        let from = folder.path().join("from");
        let to = folder.path().join("to");
        fs::write(&from, b"x").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&from)
            .unwrap();
        let mut held = Some(held);
        let mut attempts = 0;
        patiently(|| {
            attempts += 1;
            if attempts == 3 {
                held = None;
            }
            fs::rename(&from, &to)
        })
        .unwrap();
        assert_eq!(attempts, 3);
        assert_eq!(SystemDisk.kind(&to).unwrap(), Some(Kind::File { size: 1 }));
    }
}
