//! The local log, for causes that a reply must not contain.

use std::{
    fmt::Display,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use rawbyte_core::Timestamp;

use crate::policy::KnownSecrets;

/// The log starts again above this size and keeps the one before.
const MAX_SIZE: u64 = 1024 * 1024;
const MAX_LINE: usize = 2000;

/// Appends lines to a file. A log that cannot be written never stops the engine.
pub(crate) struct Log {
    path: PathBuf,
    secrets: Arc<KnownSecrets>,
    file: Mutex<Option<File>>,
}

impl Log {
    pub(crate) fn new(folder: &Path, secrets: Arc<KnownSecrets>) -> Self {
        Self {
            path: folder.join("engine.log"),
            secrets,
            file: Mutex::new(None),
        }
    }

    /// Writes what was attempted and why it failed.
    pub(crate) fn write(&self, what: &str, cause: &dyn Display) {
        let mut line = cause.to_string();
        line.truncate(line.floor_char_boundary(MAX_LINE));
        // Without the redactor nothing is written, because the text may hold a secret.
        let Some(line) = self.secrets.clean(&line) else {
            return;
        };
        let line = format!(
            "{} {what}: {}\n",
            Timestamp::now().as_millis(),
            rawbyte_commands::visible(&line)
        );
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let is_full = file
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .is_some_and(|data| data.len() > MAX_SIZE);
        if is_full {
            *file = None;
            let _ = fs::rename(&self.path, self.path.with_extension("log.old"));
        }
        if file.is_none() {
            *file = OpenOptions::new()
                .append(true)
                .create(true)
                .open(&self.path)
                .ok();
        }
        if let Some(open) = file.as_mut()
            && open.write_all(line.as_bytes()).is_err()
        {
            *file = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc};

    use super::{Log, MAX_SIZE};
    use crate::policy::KnownSecrets;

    #[test]
    fn lines_hold_no_secret_and_no_line_break() {
        let folder = crate::testing::Folder::new();
        let secrets = Arc::new(KnownSecrets::default());
        secrets.set_connection("0123456789abcdef0123456789abcdef");
        let log = Log::new(folder.path(), secrets);
        log.write("test", &"key 0123456789abcdef0123456789abcdef\nforged line");
        let text = fs::read_to_string(folder.path().join("engine.log")).unwrap();
        assert!(!text.contains("0123456789abcdef"), "{text}");
        assert_eq!(text.lines().count(), 1);
    }

    #[test]
    fn it_stays_small() {
        let folder = crate::testing::Folder::new();
        let secrets = Arc::new(KnownSecrets::default());
        secrets.set_connection(&"5".repeat(64));
        let log = Log::new(folder.path(), secrets);
        fs::write(
            folder.path().join("engine.log"),
            vec![b'x'; usize::try_from(MAX_SIZE).unwrap() + 1],
        )
        .unwrap();
        log.write("first", &"");
        log.write("second", &"");
        let size = fs::metadata(folder.path().join("engine.log"))
            .unwrap()
            .len();
        assert!(size < 100);
        assert!(folder.path().join("engine.log.old").exists());
    }
}
