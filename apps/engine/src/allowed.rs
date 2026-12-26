//! What a person allowed for longer than one run, kept between two starts.
//!
//! SECURITY: the files are in the engine's own folder and not in the project, for the same reason
//! as the confirmed scope. A project that someone else sent never arrives with permissions.

use std::{
    io,
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

use rawbyte_commands::rule::{Rules, StoredRule};
use rawbyte_core::id::ProjectId;

use crate::{files, log::Log};

/// More than the command layer ever keeps for one project.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// The folder with one file per project.
pub(crate) struct AllowedFolder {
    folder: PathBuf,
    /// Held while rules are read and written, so that an older list never replaces a newer one.
    writing: Mutex<()>,
}

impl AllowedFolder {
    pub(crate) const fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            writing: Mutex::new(()),
        }
    }

    fn path(&self, project: ProjectId) -> PathBuf {
        self.folder.join(format!("{project}.json"))
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Saves the rules of a project unless `is_closed` says that they were already forgotten.
    pub(crate) fn save(
        &self,
        project: ProjectId,
        rules: &Rules,
        log: &Log,
        is_closed: impl FnOnce() -> bool,
    ) {
        let _writing = self.lock();
        if !is_closed() {
            self.write(project, rules, log);
        }
    }

    /// Saves the rules one last time and forgets them.
    pub(crate) fn close(&self, project: ProjectId, rules: &Rules, log: &Log) {
        let _writing = self.lock();
        self.write(project, rules, log);
        rules.close_project(project);
    }

    fn write(&self, project: ProjectId, rules: &Rules, log: &Log) {
        let stored = rules.stored(project);
        let path = self.path(project);
        let written = if stored.is_empty() {
            files::remove(&path)
        } else {
            serde_json::to_vec(&stored)
                .map_err(io::Error::from)
                .and_then(|text| files::save(&path, &text))
        };
        if let Err(error) = written {
            log.write("the allowed rules were not saved", &error);
            // SECURITY: the old file may hold a rule that the person has just ended. Asking again
            // is better than bringing it back.
            if let Err(error) = files::remove(&path) {
                log.write("the old allowed rules cannot be removed", &error);
            }
        }
    }

    /// Brings back the rules of a project. Without a readable file there are none.
    pub(crate) fn restore(&self, project: ProjectId, rules: &Rules, log: &Log) {
        let loaded = files::load(&self.path(project), MAX_FILE).and_then(|content| {
            let content = content.as_deref().unwrap_or(b"[]");
            serde_json::from_slice::<Vec<StoredRule>>(content).map_err(io::Error::from)
        });
        match loaded {
            Ok(stored) => {
                rules.restore(project, stored);
            }
            Err(error) => log.write("the allowed rules cannot be read", &error),
        }
    }

    pub(crate) fn remove(&self, project: ProjectId) -> io::Result<()> {
        let _writing = self.lock();
        files::remove(&self.path(project))
    }
}
