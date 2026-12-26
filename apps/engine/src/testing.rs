//! Help for the unit tests.

use std::{
    fs,
    io::ErrorKind,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use tempfile::TempDir;

/// How long a file may stay open after its test.
const LIMIT: Duration = Duration::from_secs(20);

/// A temporary folder that fails its test when it cannot be deleted afterwards.
///
/// `TempDir` alone says nothing then, and Windows deletes no file that is still open.
pub(crate) struct Folder(Option<TempDir>);

impl Folder {
    pub(crate) fn new() -> Self {
        Self(Some(tempfile::tempdir().unwrap()))
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.as_ref().unwrap().path()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let path = self.0.take().unwrap().keep();
        let start = Instant::now();
        while let Err(error) = fs::remove_dir_all(&path) {
            if error.kind() == ErrorKind::NotFound {
                break;
            }
            if start.elapsed() > LIMIT {
                assert!(thread::panicking(), "{} stays: {error}", path.display());
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
