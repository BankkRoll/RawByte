//! The private folder of one run.
//!
//! ```text
//! <root>/run-<id>.lock     held open and locked as long as the engine lives
//! <root>/run-<id>/program  a copy of the program, read and run only
//! <root>/run-<id>/input    copies of the inputs, read only
//! <root>/run-<id>/work     the working folder
//! ```
//!
//! A lock that can be taken belongs to an engine that crashed. Its folder is deleted at the next
//! start.

use std::{
    ffi::OsStr,
    fmt,
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use thiserror::Error;

use crate::{
    Limit, Limits, PathError, StartError,
    path::{Names, check_full, open_inside},
    system,
};

const PREFIX: &str = "run-";
const LOCK: &str = ".lock";
const MOST_FILES: usize = 20_000;
const DEEPEST: usize = 64;

/// Names one run in files, profiles and pipes. It cannot be guessed.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct RunId(String);

impl RunId {
    fn new() -> io::Result<Self> {
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes).map_err(io::Error::other)?;
        Ok(Self(crate::exit::hex(&bytes)))
    }

    fn parse(text: &str) -> Option<Self> {
        let is_hex = text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        (text.len() == 32 && is_hex).then(|| Self(text.to_owned()))
    }
}

impl fmt::Display for RunId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The folder that holds the folders of all runs.
#[derive(Clone, Debug)]
pub(crate) struct Root {
    path: PathBuf,
    /// One more reference for each folder that still exists.
    folders: Arc<()>,
}

impl Root {
    /// Opens or creates the folder, and deletes what a crashed engine left.
    pub(crate) fn open(folder: &Path) -> Result<Self, StartError> {
        let refuse = |error| match error {
            PathError::System(error) => StartError::Folder(error),
            _ => StartError::Invalid("the folder for sandboxed runs must be a full local path"),
        };
        check_full(folder).map_err(refuse)?;
        system::create_private(folder).map_err(StartError::Folder)?;
        let root = Self {
            path: fs::canonicalize(folder).map_err(StartError::Folder)?,
            folders: Arc::default(),
        };
        root.clean().map_err(StartError::Folder)?;
        Ok(root)
    }

    /// Deletes every run whose engine is gone. What cannot be deleted now is tried next time.
    fn clean(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.path)? {
            let name = entry?.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|name| name.strip_prefix(PREFIX))
                .and_then(|name| RunId::parse(name.strip_suffix(LOCK).unwrap_or(name)))
            else {
                continue;
            };
            if let Some(lock) = self.lock(&id, false) {
                let left = RunFolder {
                    path: self.path(&id),
                    lock_path: self.lock_path(&id),
                    lock: Some(lock),
                    id,
                    _counted: Arc::clone(&self.folders),
                };
                drop(left);
            }
        }
        Ok(())
    }

    /// Whether the folder of any run of this engine still exists.
    pub(crate) fn is_in_use(&self) -> bool {
        Arc::strong_count(&self.folders) > 1
    }

    fn path(&self, id: &RunId) -> PathBuf {
        self.path.join(format!("{PREFIX}{id}"))
    }

    fn lock_path(&self, id: &RunId) -> PathBuf {
        self.path.join(format!("{PREFIX}{id}{LOCK}"))
    }

    /// Takes the lock of a run, unless a living engine holds it.
    fn lock(&self, id: &RunId, new: bool) -> Option<File> {
        let path = self.lock_path(id);
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .create_new(new)
            .truncate(false)
            .open(&path)
            .ok()?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock | TryLockError::Error(_)) => return None,
        }
        // Another engine that cleans up could have deleted the file before it was locked.
        path.exists().then_some(file)
    }

    /// Creates the folder of a new run. Its parts are created by the system module, because only
    /// it knows who may use them.
    pub(crate) fn create(&self) -> Result<RunFolder, StartError> {
        for _ in 0..8 {
            let id = RunId::new().map_err(StartError::Folder)?;
            if let Some(lock) = self.lock(&id, true) {
                return Ok(RunFolder {
                    path: self.path(&id),
                    lock_path: self.lock_path(&id),
                    lock: Some(lock),
                    id,
                    _counted: Arc::clone(&self.folders),
                });
            }
        }
        Err(StartError::Folder(io::ErrorKind::ResourceBusy.into()))
    }
}

/// One run's folder. Dropping it deletes everything.
#[derive(Debug)]
pub(crate) struct RunFolder {
    id: RunId,
    path: PathBuf,
    lock_path: PathBuf,
    lock: Option<File>,
    _counted: Arc<()>,
}

impl fmt::Debug for RunId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl RunFolder {
    #[cfg(not(target_os = "macos"))]
    pub(crate) const fn id(&self) -> &RunId {
        &self.id
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn program(&self) -> PathBuf {
        self.path.join("program")
    }

    pub(crate) fn input(&self) -> PathBuf {
        self.path.join("input")
    }

    pub(crate) fn work(&self) -> PathBuf {
        self.path.join("work")
    }
}

impl Drop for RunFolder {
    fn drop(&mut self) {
        // Windows needs a moment to let go of the files of a process that just ended.
        for pause in [0, 10, 50, 200, 500] {
            std::thread::sleep(Duration::from_millis(pause));
            match fs::remove_dir_all(&self.path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    system::unlock_tree(&self.path);
                }
                _ => break,
            }
        }
        let is_gone = system::forget(&self.id) && !self.path.exists();
        drop(self.lock.take());
        // The lock file stays as a reminder for the next start if something is left.
        if is_gone {
            let _ = fs::remove_file(&self.lock_path);
        }
    }
}

/// How much may still be copied.
pub(crate) struct Budget {
    bytes: u64,
    files: usize,
}

impl Budget {
    pub(crate) const fn new(limits: &Limits) -> Self {
        Self {
            bytes: limits.copied_bytes,
            files: MOST_FILES,
        }
    }

    /// Copies from an open file, so what was checked is what gets copied.
    pub(crate) fn copy(&mut self, from: &File, to: &Path, mode: Mode) -> Result<(), StartError> {
        self.files = self.files.checked_sub(1).ok_or(StartError::TooLarge)?;
        let mut target = create(to, mode).map_err(StartError::Folder)?;
        let mut limited = from.take(self.bytes.saturating_add(1));
        let copied = io::copy(&mut limited, &mut target).map_err(StartError::Folder)?;
        self.bytes = self.bytes.checked_sub(copied).ok_or(StartError::TooLarge)?;
        target.flush().map_err(StartError::Folder)
    }

    /// Copies a folder. Links in it are refused.
    pub(crate) fn copy_folder(&mut self, from: &Path, to: &Path) -> Result<(), StartError> {
        let mut waiting = vec![(PathBuf::new(), 0_usize)];
        while let Some((inner, depth)) = waiting.pop() {
            if depth > DEEPEST {
                return Err(StartError::TooLarge);
            }
            let source = from.join(&inner);
            for entry in fs::read_dir(&source).map_err(program_error)? {
                let entry = entry.map_err(program_error)?;
                let inner = inner.join(entry.file_name());
                let kind = entry.file_type().map_err(program_error)?;
                if kind.is_dir() {
                    self.files = self.files.checked_sub(1).ok_or(StartError::TooLarge)?;
                    fs::create_dir(to.join(&inner)).map_err(StartError::Folder)?;
                    waiting.push((inner, depth.saturating_add(1)));
                } else {
                    let file =
                        open_inside(from, &inner, Names::Several).map_err(StartError::Program)?;
                    self.copy(&file, &to.join(&inner), Mode::Program)?;
                }
            }
        }
        Ok(())
    }
}

fn program_error(error: io::Error) -> StartError {
    StartError::Program(PathError::System(error))
}

/// What a copy is for. Windows decides this through the folder.
#[derive(Clone, Copy)]
pub(crate) enum Mode {
    Program,
    Input,
}

#[cfg(windows)]
fn create(path: &Path, _: Mode) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
fn create(path: &Path, mode: Mode) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(match mode {
            Mode::Program => 0o500,
            Mode::Input => 0o400,
        })
        .open(path)
}

/// Adds up a working folder that its program is changing at the same time.
///
/// Returns the limit that was passed. Counting ends there, so a huge tree costs no more time than
/// a large one.
pub(crate) fn measure(work: &Path, limits: &Limits) -> io::Result<Option<Limit>> {
    let mut waiting = vec![work.to_owned()];
    let mut total = 0_u64;
    let mut files = 0_u32;
    while let Some(folder) = waiting.pop() {
        let entries = match fs::read_dir(&folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            other => other?,
        };
        for entry in entries {
            let Ok(entry) = entry else { continue };
            files = files.saturating_add(1);
            if files > limits.files {
                return Ok(Some(Limit::Files));
            }
            let path = entry.path();
            // A folder can hold data as well, in named streams.
            let size = system::size_on_disk(&path)
                .or_else(|_| entry.metadata().map(|facts| facts.len()))
                .unwrap_or_default();
            if size > limits.file_bytes {
                return Ok(Some(Limit::File));
            }
            total = total.saturating_add(size);
            if total > limits.disk_bytes {
                return Ok(Some(Limit::Disk));
            }
            // A link to a folder is not a folder here, so nothing outside is counted.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                waiting.push(path);
            }
        }
    }
    Ok(None)
}

/// Why a file of a finished run cannot be read.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum FileError {
    /// The path is refused.
    #[error(transparent)]
    Path(#[from] PathError),
    /// The file is larger than the caller wants.
    #[error("the file is too large")]
    TooLarge,
}

/// The files that a program left in its working folder. Dropping this deletes them.
#[derive(Debug)]
pub struct Files(Option<RunFolder>);

impl Files {
    pub(crate) const fn new(folder: RunFolder) -> Self {
        Self(Some(folder))
    }

    pub(crate) const fn none() -> Self {
        Self(None)
    }

    /// Reads one file. `name` is a path inside the working folder.
    ///
    /// The program chose both the content and the kind of file, so links and files with a second
    /// name are refused.
    pub fn read(&self, name: impl AsRef<OsStr>, most_bytes: u64) -> Result<Vec<u8>, FileError> {
        let inner = Path::new(name.as_ref());
        let folder = self
            .0
            .as_ref()
            .ok_or_else(|| PathError::System(io::ErrorKind::NotFound.into()))?;
        let file = open_inside(&folder.work(), inner, Names::One)?;
        let mut bytes = Vec::new();
        file.take(most_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(PathError::System)?;
        if bytes.len() as u64 > most_bytes {
            return Err(FileError::TooLarge);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{Root, RunId, measure};
    use crate::{Limit, Limits};

    #[test]
    fn a_crashed_run_is_deleted_at_the_next_start_and_a_living_one_stays() {
        let outer = tempfile::tempdir().unwrap();
        let place = outer.path().join("runs");
        let root = Root::open(&place).unwrap();
        let living = root.create().unwrap();
        fs::create_dir_all(living.work()).unwrap();
        let old = RunId::new().unwrap();
        fs::write(root.lock_path(&old), "").unwrap();
        fs::create_dir_all(root.path(&old).join("work/deep")).unwrap();
        fs::write(root.path(&old).join("work/deep/a"), "x").unwrap();
        let without_lock = RunId::new().unwrap();
        fs::create_dir(root.path(&without_lock)).unwrap();
        fs::write(place.join("notes.txt"), "mine").unwrap();

        let _second = Root::open(&place).unwrap();
        assert!(!root.path(&old).exists());
        assert!(!root.lock_path(&old).exists());
        assert!(!root.path(&without_lock).exists());
        assert!(living.path().exists());
        assert!(place.join("notes.txt").exists());

        let path = living.path().to_owned();
        drop(living);
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&place).unwrap().count(), 1);
    }

    #[test]
    fn every_size_limit_is_noticed() {
        let folder = tempfile::tempdir().unwrap();
        let good = Limits {
            disk_bytes: 100_000,
            file_bytes: 60_000,
            files: 4,
            ..Limits::default()
        };
        fs::create_dir(folder.path().join("sub")).unwrap();
        fs::write(folder.path().join("a"), vec![1; 50_000]).unwrap();
        assert_eq!(measure(folder.path(), &good).unwrap(), None);
        let small = Limits {
            file_bytes: 40_000,
            ..good
        };
        assert_eq!(measure(folder.path(), &small).unwrap(), Some(Limit::File));
        fs::write(folder.path().join("sub/b"), vec![1; 55_000]).unwrap();
        assert_eq!(measure(folder.path(), &good).unwrap(), Some(Limit::Disk));
        let few = Limits { files: 2, ..good };
        assert_eq!(measure(folder.path(), &few).unwrap(), Some(Limit::Files));
    }

    #[cfg(windows)]
    #[test]
    fn data_in_named_streams_counts() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a");
        fs::write(&file, "x").unwrap();
        let mut stream = file.into_os_string();
        stream.push(":hidden");
        fs::write(&stream, vec![1; 200_000]).unwrap();
        let limits = Limits {
            disk_bytes: 100_000,
            ..Limits::default()
        };
        assert_eq!(measure(folder.path(), &limits).unwrap(), Some(Limit::Disk));
    }
}
