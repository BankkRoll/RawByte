//! Where things live inside a project folder, and which names are safe on every system.

use std::path::{Path, PathBuf};

use crate::{
    bodies::BodyHash,
    disk::{Disk, Kind},
    error::{Result, StoreError},
};

/// Folder that holds deleted projects, beside the projects themselves.
pub(crate) const DELETED: &str = ".rawbyte-deleted";

/// Longest folder name in UTF-8 bytes. Every supported file system allows 255, and the rest is
/// left for numbers added to avoid a clash.
const MAX_FOLDER_BYTES: usize = 120;

/// Longest project name in characters.
const MAX_NAME_CHARACTERS: usize = 200;

/// The paths of one project.
#[derive(Clone, Debug)]
pub(crate) struct Layout {
    root: PathBuf,
}

impl Layout {
    /// Resolves an existing project folder.
    ///
    /// Everything later is built from this absolute path, so a change of the working folder or a
    /// path longer than 260 characters on Windows does not matter.
    pub(crate) fn existing(root: &Path) -> Result<Self> {
        let root = root.canonicalize().map_err(StoreError::io("open", root))?;
        Ok(Self { root })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn manifest(&self) -> PathBuf {
        self.root.join("rawbyte.json")
    }

    pub(crate) fn lock(&self) -> PathBuf {
        self.root.join("project.lock")
    }

    pub(crate) fn database(&self) -> PathBuf {
        self.root.join("project.db")
    }

    pub(crate) fn database_log(&self) -> PathBuf {
        self.root.join("project.db-wal")
    }

    pub(crate) fn database_shared(&self) -> PathBuf {
        self.root.join("project.db-shm")
    }

    pub(crate) fn bodies(&self) -> PathBuf {
        self.root.join("bodies")
    }

    pub(crate) fn body_folder(&self, hash: &BodyHash) -> PathBuf {
        self.bodies().join(hash.folder())
    }

    pub(crate) fn body(&self, hash: &BodyHash) -> PathBuf {
        self.body_folder(hash).join(format!("{hash}.zst"))
    }

    pub(crate) fn temporary(&self) -> PathBuf {
        self.root.join("temporary")
    }

    pub(crate) fn snapshots(&self) -> PathBuf {
        self.root.join("snapshots")
    }

    pub(crate) fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }

    pub(crate) fn folders(&self) -> [PathBuf; 4] {
        [
            self.bodies(),
            self.temporary(),
            self.snapshots(),
            self.backups(),
        ]
    }

    fn files(&self) -> [PathBuf; 6] {
        [
            self.manifest(),
            self.lock(),
            self.database(),
            self.database_log(),
            self.database_shared(),
            self.root.join("project.db-journal"),
        ]
    }

    /// Refuses a project that would make this program read or write outside its folder.
    ///
    /// SECURITY: a project may come from someone else. A link in place of `bodies` or
    /// `project.db` would otherwise redirect every write.
    pub(crate) fn check_links(&self, disk: &dyn Disk) -> Result<()> {
        for path in self.files() {
            expect(disk, &path, |kind| matches!(kind, Kind::File { .. }))?;
        }
        for path in self.folders() {
            expect(disk, &path, |kind| kind == Kind::Folder)?;
        }
        Ok(())
    }
}

/// Fails unless the path is free or holds the right kind of item.
pub(crate) fn expect(disk: &dyn Disk, path: &Path, right: impl Fn(Kind) -> bool) -> Result<bool> {
    match disk.kind(path).map_err(StoreError::io("inspect", path))? {
        None => Ok(false),
        Some(kind) if right(kind) => Ok(true),
        Some(_) => Err(StoreError::UnsafeLink(path.to_owned())),
    }
}

/// Checks a project name typed by a person or read from a manifest.
pub(crate) fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        Err(StoreError::InvalidName("it is empty"))
    } else if name.chars().count() > MAX_NAME_CHARACTERS {
        Err(StoreError::InvalidName("it is longer than 200 characters"))
    } else if name.chars().any(char::is_control) {
        Err(StoreError::InvalidName("it contains a control character"))
    } else {
        Ok(())
    }
}

/// Turns any project name into a folder name that works on Windows, macOS and Linux.
///
/// The name itself is kept in the manifest, so nothing is lost by the change.
pub(crate) fn folder_name(name: &str) -> String {
    let mut folder = String::new();
    for character in name.trim().chars() {
        let safe = if character.is_control() || r#"<>:"/\|?*"#.contains(character) {
            '-'
        } else {
            character
        };
        if folder.len().saturating_add(safe.len_utf8()) > MAX_FOLDER_BYTES {
            break;
        }
        folder.push(safe);
    }
    // Windows drops trailing dots and spaces, and Unix hides names that start with a dot.
    let folder = folder.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if folder.is_empty() {
        "project".to_owned()
    } else if is_reserved(folder) {
        format!("{folder}-project").replacen('.', "-", 1)
    } else {
        folder.to_owned()
    }
}

/// Whether Windows treats a name as a device, with or without an extension.
fn is_reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) {
        return true;
    }
    let number = stem.strip_prefix("COM").or(stem.strip_prefix("LPT"));
    number.is_some_and(|number| {
        let mut characters = number.chars();
        matches!(
            (characters.next(), characters.next()),
            (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None)
        )
    })
}

/// Creates a new folder in `parent`, adding a number when the name is taken.
pub(crate) fn create_free_folder(disk: &dyn Disk, parent: &Path, wanted: &str) -> Result<PathBuf> {
    let taken = names_in(disk, parent)?;
    for name in numbered(wanted).filter(|name| !taken.contains(&name.to_lowercase())) {
        let path = parent.join(name);
        match disk.create_folder(&path) {
            Ok(()) => {
                disk.sync_folder(parent)
                    .map_err(StoreError::io("flush", parent))?;
                return Ok(path);
            }
            // The file system may treat more names as equal than the comparison above.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(StoreError::io("create", path)(error)),
        }
    }
    Err(StoreError::InvalidName("too many projects share it"))
}

/// A path in `parent` that nothing uses, adding a number when the name is taken.
pub(crate) fn free_path(disk: &dyn Disk, parent: &Path, wanted: &str) -> Result<PathBuf> {
    let taken = names_in(disk, parent)?;
    numbered(wanted)
        .find(|name| !taken.contains(&name.to_lowercase()))
        .map(|name| parent.join(name))
        .ok_or(StoreError::InvalidName("too many projects share it"))
}

fn numbered(wanted: &str) -> impl Iterator<Item = String> {
    (1..=10_000_u32).map(move |number| match number {
        1 => wanted.to_owned(),
        _ => format!("{wanted} {number}"),
    })
}

/// Names in a folder, in lower case.
///
/// Names that differ only in case count as taken, so a set of projects made on Linux can be moved
/// to Windows or macOS.
fn names_in(disk: &dyn Disk, folder: &Path) -> Result<Vec<String>> {
    Ok(disk
        .list(folder)
        .map_err(StoreError::io("list", folder))?
        .iter()
        .map(|name| name.to_string_lossy().to_lowercase())
        .collect())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{MAX_FOLDER_BYTES, check_name, create_free_folder, folder_name, is_reserved};
    use crate::disk::SystemDisk;

    #[test]
    fn windows_device_names_are_changed() {
        for name in [
            "CON",
            "con",
            "nul.txt",
            "NUL .txt",
            "Com1",
            "LPT9.tar.gz",
            "COM\u{b9}",
            "aux.",
            "conin$",
        ] {
            let folder = folder_name(name);
            assert!(!is_reserved(&folder), "{name} became {folder}");
        }
        for name in ["CONSOLE", "COM", "COM10", "community", "nullable"] {
            assert_eq!(folder_name(name), name);
        }
    }

    #[test]
    fn separators_and_dots_cannot_escape() {
        assert_eq!(folder_name("../../etc"), "-..-etc");
        assert_eq!(folder_name("C:\\Windows"), "C--Windows");
        assert_eq!(folder_name(".."), "project");
        assert_eq!(folder_name(" . "), "project");
    }

    #[test]
    fn other_scripts_are_kept() {
        for name in ["Prüfung", "проект", "プロジェクト", "مشروع", "🔒 vault"] {
            assert_eq!(folder_name(name), name);
            let parent = tempfile::tempdir().unwrap();
            let folder = create_free_folder(&SystemDisk, parent.path(), name).unwrap();
            assert!(folder.is_dir());
        }
    }

    #[test]
    fn names_that_differ_in_case_get_separate_folders() {
        let parent = tempfile::tempdir().unwrap();
        let names: Vec<_> = ["Client", "client", "CLIENT", "Ärzte", "ärzte"]
            .iter()
            .map(|name| {
                let folder = create_free_folder(&SystemDisk, parent.path(), name).unwrap();
                folder.file_name().unwrap().to_string_lossy().into_owned()
            })
            .collect();
        assert_eq!(
            names,
            ["Client", "client 2", "CLIENT 3", "Ärzte", "ärzte 2"]
        );
    }

    #[test]
    fn names_are_checked() {
        assert!(check_name("Client A").is_ok());
        for name in ["", "  ", "a\nb", "a\0b", &"x".repeat(201)] {
            assert!(check_name(name).is_err(), "{name:?}");
        }
    }

    proptest! {
        #[test]
        fn every_name_gives_one_safe_folder(name in any::<String>()) {
            let folder = folder_name(&name);
            prop_assert!(!folder.is_empty() && folder.len() <= MAX_FOLDER_BYTES + 8);
            prop_assert!(!is_reserved(&folder));
            prop_assert!(!folder.ends_with(['.', ' ']) && !folder.starts_with('.'));
            prop_assert_eq!(std::path::Path::new(&folder).components().count(), 1);
            let bad = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
            prop_assert!(!folder.contains(bad));
        }
    }
}
