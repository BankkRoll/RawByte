//! What Rawbyte keeps on this computer outside its program files: finding it, and removing the
//! parts that a person chose before they remove the app.
//!
//! SECURITY: everything here deletes for good.
//! - Only names that Rawbyte itself uses are looked at. No path comes from a caller.
//! - A link is never followed. A link inside a project goes, and what it leads to stays.
//! - What cannot be read is an error and never counts as "nothing there".
//!
//! Rawbyte adds no certificate to a trust store of the system yet. The code that does so one day
//! must also remove that entry here, by its fingerprint.

use std::{
    fs::{self, FileType},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use rawbyte_keychain::{EntryName, EntryNameError, Keychain, KeychainError};
use thiserror::Error;

/// Keychain entry with the key of the certificate authority.
pub(crate) const AUTHORITY_KEY: &str = "authority-key";
/// Every project folder has this file.
const PROJECT_FILE: &str = "rawbyte.json";
/// Folder for projects that were deleted but not removed yet.
const DELETED: &str = ".rawbyte-deleted";

/// Why something could not be looked at or removed. It holds no value of a secret.
#[derive(Debug, Error)]
pub(crate) enum LeftoverError {
    #[error("a folder cannot be used: {0}")]
    Folder(#[from] io::Error),
    #[error("the keychain cannot be used: {0}")]
    Keychain(#[from] KeychainError),
    #[error("a name is wrong")]
    Name(#[from] EntryNameError),
}

/// The places to look at.
#[derive(Clone)]
pub(crate) struct Places {
    pub(crate) authority: PathBuf,
    pub(crate) projects: PathBuf,
}

/// What is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// Keychain entries without the key of the authority.
    pub(crate) secrets: usize,
    /// Whether there is a certificate or its key.
    pub(crate) authority: bool,
    /// Projects directly in the projects folder, with those that were deleted.
    pub(crate) projects: usize,
    /// Whether the projects folder is a link. Nothing behind it is counted or removed.
    pub(crate) is_link: bool,
}

/// What is at a path itself, without following a link. `None` when nothing is there.
fn kind(path: &Path) -> io::Result<Option<FileType>> {
    match fs::symlink_metadata(path) {
        Ok(data) => Ok(Some(data.file_type())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_real_folder(path: &Path) -> io::Result<bool> {
    Ok(kind(path)?.is_some_and(|kind| kind.is_dir()))
}

fn is_project(path: &Path) -> io::Result<bool> {
    Ok(is_real_folder(path)? && kind(&path.join(PROJECT_FILE))?.is_some_and(|kind| kind.is_file()))
}

impl Places {
    /// Looks everywhere and changes nothing. This can wait for a person who unlocks the keychain.
    pub(crate) fn find(&self, keychain: &dyn Keychain) -> Result<Found, LeftoverError> {
        let names = keychain.names()?;
        let (key, secrets): (Vec<_>, Vec<_>) = names
            .into_iter()
            .partition(|name| name.as_str() == AUTHORITY_KEY);
        Ok(Found {
            secrets: secrets.len(),
            authority: !key.is_empty() || kind(&self.authority)?.is_some(),
            projects: self.projects()?.len(),
            is_link: kind(&self.projects)?.is_some_and(|kind| kind.is_symlink()),
        })
    }

    /// Every project folder.
    pub(crate) fn projects(&self) -> io::Result<Vec<PathBuf>> {
        let mut projects = Vec::new();
        for parent in [self.projects.clone(), self.projects.join(DELETED)] {
            // The folder of deleted projects is inside the first one, so a link above ends both.
            if !is_real_folder(&self.projects)? || !is_real_folder(&parent)? {
                continue;
            }
            for entry in fs::read_dir(&parent)? {
                let path = entry?.path();
                if is_project(&path)? {
                    projects.push(path);
                }
            }
        }
        Ok(projects)
    }

    /// Removes one project folder with everything in it.
    pub(crate) fn remove_project(folder: &Path) -> io::Result<()> {
        if !is_project(folder)? {
            return Ok(());
        }
        // SECURITY: the standard library opens each folder without following links and deletes
        // relative to it. A link goes, and what it leads to stays.
        fs::remove_dir_all(folder)
    }

    /// Removes the folder of deleted projects when nothing else is in it. The projects folder
    /// stays, because the running engine needs it.
    pub(crate) fn remove_empty(&self) {
        let folder = self.projects.join(DELETED);
        let is_ours = [&self.projects, &folder]
            .into_iter()
            .all(|path| is_real_folder(path).unwrap_or(false));
        if is_ours {
            // It fails when a file of the person is still in it, and then it stays.
            let _ = fs::remove_dir(folder);
        }
    }

    /// Removes the certificate and its key. The key goes first, because it is what somebody could
    /// misuse, and a failure there does not keep the certificate.
    pub(crate) fn remove_authority(&self, keychain: &dyn Keychain) -> Vec<LeftoverError> {
        let key = EntryName::new(AUTHORITY_KEY)
            .map_err(LeftoverError::from)
            .and_then(|name| remove_secret(keychain, &name));
        let folder = match kind(&self.authority) {
            Ok(None) => Ok(()),
            Ok(Some(kind)) if kind.is_file() => fs::remove_file(&self.authority),
            // A link is removed itself.
            Ok(Some(_)) => fs::remove_dir_all(&self.authority),
            Err(error) => Err(error),
        };
        [key, folder.map_err(LeftoverError::from)]
            .into_iter()
            .filter_map(Result::err)
            .collect()
    }
}

/// Removes every keychain entry except the key of the authority. Goes on after a failure.
pub(crate) fn remove_secrets(keychain: &dyn Keychain) -> Vec<LeftoverError> {
    match keychain.names() {
        Ok(names) => names
            .iter()
            .filter(|name| name.as_str() != AUTHORITY_KEY)
            .filter_map(|name| remove_secret(keychain, name).err())
            .collect(),
        Err(error) => vec![error.into()],
    }
}

fn remove_secret(keychain: &dyn Keychain, name: &EntryName) -> Result<(), LeftoverError> {
    match keychain.remove(name) {
        Ok(()) | Err(KeychainError::Missing) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use rawbyte_keychain::{EntryName, Keychain, KeychainError, MemoryKeychain};
    use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
    use rawbyte_store::{Project, library};

    use super::{Found, Places, remove_secrets};

    struct Quiet;

    impl AccessLog for Quiet {
        fn record(&self, _: &Label, _: AccessReason) {}
    }

    fn places(folder: &Path) -> Places {
        let places = Places {
            authority: folder.join("engine").join("authority"),
            projects: folder.join("Rawbyte"),
        };
        fs::create_dir_all(&places.projects).unwrap();
        places
    }

    fn keychain(names: &[&str]) -> MemoryKeychain {
        let keychain = MemoryKeychain::new();
        for name in names {
            let secret = Secret::new(Label::new("test", "value").unwrap(), b"x".to_vec());
            keychain
                .set(&EntryName::new(name).unwrap(), &secret, &Quiet)
                .unwrap();
        }
        keychain
    }

    /// Makes a link to a folder. Windows allows ordinary users only junctions.
    fn link(to: &Path, at: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .args([at, to])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
    }

    fn project(parent: &Path, name: &str) -> std::path::PathBuf {
        Project::create(parent, name).unwrap().close().unwrap();
        parent.join(name)
    }

    #[test]
    fn everything_of_rawbyte_is_found_and_nothing_else() {
        let folder = crate::testing::Folder::new();
        let places = places(folder.path());
        project(&places.projects, "One");
        let two = project(&places.projects, "Two");
        library::delete(&two).unwrap();
        fs::create_dir(places.projects.join("Holiday")).unwrap();
        fs::write(places.projects.join("notes.txt"), "mine").unwrap();
        // A file of that name does not make a folder of somebody else a project.
        fs::create_dir_all(places.projects.join("Odd/rawbyte.json")).unwrap();
        let keychain = keychain(&["authority-key", "openai", "project-1"]);
        assert_eq!(
            places.find(&keychain).unwrap(),
            Found {
                secrets: 2,
                authority: true,
                projects: 2,
                is_link: false
            }
        );
        for path in places.projects().unwrap() {
            Places::remove_project(&path).unwrap();
        }
        places.remove_empty();
        assert!(places.projects.join("Holiday").exists());
        assert!(places.projects.join("notes.txt").exists());
        assert!(places.projects.join("Odd").exists());
        assert!(!places.projects.join(".rawbyte-deleted").exists());
        assert!(remove_secrets(&keychain).is_empty());
        let left = places.find(&keychain).unwrap();
        assert_eq!((left.secrets, left.projects), (0, 0));
        assert!(left.authority, "it was not chosen");
    }

    #[test]
    fn nothing_behind_a_link_is_touched() {
        let folder = crate::testing::Folder::new();
        let places = places(folder.path());
        let outside = folder.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let foreign = project(&outside, "Foreign");
        let file = outside.join("important.txt");
        fs::write(&file, "mine").unwrap();

        let own = project(&places.projects, "Own");
        link(&outside, &own.join("link"));
        link(&foreign, &places.projects.join("Linked"));
        assert_eq!(places.projects().unwrap(), std::slice::from_ref(&own));
        Places::remove_project(&places.projects.join("Linked")).unwrap();
        Places::remove_project(&own).unwrap();
        assert!(!own.exists());

        fs::create_dir_all(places.authority.parent().unwrap()).unwrap();
        link(&outside, &places.authority);
        assert!(places.remove_authority(&MemoryKeychain::new()).is_empty());
        assert!(fs::symlink_metadata(&places.authority).is_err());

        let linked = Places {
            projects: folder.path().join("linked-projects"),
            ..places
        };
        link(&outside, &linked.projects);
        let found = linked.find(&MemoryKeychain::new()).unwrap();
        assert!(found.is_link);
        assert_eq!(found.projects, 0);
        linked.remove_empty();
        assert!(fs::symlink_metadata(&linked.projects).is_ok());
        assert!(foreign.join("rawbyte.json").exists());
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
    }

    #[test]
    fn what_cannot_be_read_is_an_error() {
        let folder = crate::testing::Folder::new();
        let places = places(folder.path());
        let keychain = keychain(&["authority-key", "openai"]);
        keychain.fail_with(Some(KeychainError::Locked));
        places.find(&keychain).unwrap_err();
        assert_eq!(remove_secrets(&keychain).len(), 1);
        // The certificate goes although its key stays, and the failure is reported.
        fs::create_dir_all(&places.authority).unwrap();
        assert_eq!(places.remove_authority(&keychain).len(), 1);
        assert!(!places.authority.exists());
        keychain.fail_with(None);
        assert_eq!(places.find(&keychain).unwrap().secrets, 1);
        assert!(places.remove_authority(&keychain).is_empty());
        assert!(!places.find(&keychain).unwrap().authority);
    }
}
