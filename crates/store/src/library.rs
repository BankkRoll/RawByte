//! Actions on whole project folders: list, copy, archive, delete and bring back.

use std::path::{Path, PathBuf};

use rawbyte_core::{Actor, Timestamp, id::ProjectId};
use rusqlite::Connection;

use crate::{
    bodies::{Bodies, BodyHash, BodyRef, MAX_SMALL_BODY},
    database::{self, Access},
    disk::{Disk, Kind, ProjectLock, SystemDisk},
    error::{Result, StoreError},
    exchange::to_u64,
    manifest::Manifest,
    migrate,
    place::{DELETED, Layout, check_name, create_free_folder, expect, folder_name, free_path},
    project::Reader,
};

/// How much of a body is copied at once.
const COPY_BUFFER: usize = 64 * 1024;

/// What a project folder says about itself, read without opening it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectInfo {
    /// Stable identifier.
    pub id: ProjectId,
    /// Name shown to people.
    pub name: String,
    /// Format version.
    pub format: u32,
    /// When it was created.
    pub created: Timestamp,
    /// When it was archived.
    pub archived: Option<Timestamp>,
}

/// A project folder that was found, with its description or the reason why it cannot be read.
#[derive(Debug)]
pub struct FoundProject {
    /// Where it is.
    pub folder: PathBuf,
    /// Its description. A newer project gives [`StoreError::NewerFormat`].
    pub info: Result<ProjectInfo>,
}

/// A finished copy of a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopiedProject {
    /// Where the copy is.
    pub folder: PathBuf,
    /// Bodies that are missing or corrupted in the original, so they are in the copy too. Tell the user when this is not empty.
    pub unreadable: Vec<BodyHash>,
}

/// Reads the description of one project without opening or changing it.
pub fn inspect(folder: &Path) -> Result<ProjectInfo> {
    let manifest = Manifest::read(&Layout::existing(folder)?, &SystemDisk)?;
    Ok(ProjectInfo {
        id: manifest.id,
        name: manifest.name,
        format: manifest.format,
        created: manifest.created,
        archived: manifest.archived,
    })
}

/// Finds the projects directly inside a folder, sorted by path.
pub fn list(parent: &Path) -> Result<Vec<FoundProject>> {
    let mut found = Vec::new();
    for name in SystemDisk
        .list(parent)
        .map_err(StoreError::io("list", parent))?
    {
        let folder = parent.join(name);
        if SystemDisk
            .kind(&folder)
            .map_err(StoreError::io("inspect", &folder))?
            != Some(Kind::Folder)
        {
            continue;
        }
        let info = inspect(&folder);
        // A project whose description is damaged must not vanish without a word.
        if matches!(info, Err(StoreError::NotAProject(_))) && !has_manifest(&folder)? {
            continue;
        }
        found.push(FoundProject { folder, info });
    }
    found.sort_by(|left, right| left.folder.cmp(&right.folder));
    Ok(found)
}

fn has_manifest(folder: &Path) -> Result<bool> {
    let manifest = Layout::existing(folder)?.manifest();
    let kind = SystemDisk
        .kind(&manifest)
        .map_err(StoreError::io("inspect", &manifest))?;
    Ok(kind.is_some())
}

/// Finds the deleted projects that belong to a folder.
pub fn list_deleted(parent: &Path) -> Result<Vec<FoundProject>> {
    let deleted = parent.join(DELETED);
    if expect(&SystemDisk, &deleted, |kind| kind == Kind::Folder)? {
        list(&deleted)
    } else {
        Ok(Vec::new())
    }
}

/// Marks a project as archived. It stays where it is but cannot be opened until
/// [`unarchive`] is called, so nothing changes in it by accident.
pub fn archive(folder: &Path) -> Result<()> {
    set_archived(folder, Some(Timestamp::now()))
}

/// Makes an archived project usable again.
pub fn unarchive(folder: &Path) -> Result<()> {
    set_archived(folder, None)
}

fn set_archived(folder: &Path, archived: Option<Timestamp>) -> Result<()> {
    let layout = Layout::existing(folder)?;
    Manifest::read(&layout, &SystemDisk)?;
    layout.check_links(&SystemDisk)?;
    let _lock = ProjectLock::acquire(&layout.lock())?;
    let mut manifest = Manifest::read(&layout, &SystemDisk)?;
    if manifest.archived.is_some() == archived.is_some() {
        return Ok(());
    }
    if !expect(&SystemDisk, &layout.temporary(), |kind| {
        kind == Kind::Folder
    })? {
        SystemDisk
            .create_folder(&layout.temporary())
            .map_err(StoreError::io("create", layout.temporary()))?;
    }
    manifest.archived = archived;
    manifest.changed = Timestamp::now();
    manifest.write(&layout, &SystemDisk)
}

/// Moves a closed project to a folder for deleted projects beside it, and returns the new place.
///
/// Nothing is lost: [`restore_deleted`] brings it back.
pub fn delete(folder: &Path) -> Result<PathBuf> {
    let layout = Layout::existing(folder)?;
    match Manifest::read(&layout, &SystemDisk) {
        Ok(_) | Err(StoreError::NewerFormat { .. }) => {}
        Err(error) => return Err(error),
    }
    layout.check_links(&SystemDisk)?;
    let (Some(parent), Some(name)) = (layout.root().parent(), layout.root().file_name()) else {
        return Err(StoreError::NotAProject("it has no folder around it"));
    };
    let deleted = parent.join(DELETED);
    if !expect(&SystemDisk, &deleted, |kind| kind == Kind::Folder)? {
        SystemDisk
            .create_folder(&deleted)
            .map_err(StoreError::io("create", &deleted))?;
    }
    let target = free_path(&SystemDisk, &deleted, &name.to_string_lossy())?;
    move_unused(&layout, &target)?;
    Ok(target)
}

/// Moves a deleted project back beside the others, and returns its place. It gets a new folder
/// name when the old one is taken.
pub fn restore_deleted(folder: &Path) -> Result<PathBuf> {
    let (layout, deleted) = deleted_project(folder)?;
    let (Some(parent), Some(name)) = (deleted.parent(), layout.root().file_name()) else {
        return Err(StoreError::NotAProject("it has no folder around it"));
    };
    let target = free_path(&SystemDisk, parent, &name.to_string_lossy())?;
    move_unused(&layout, &target)?;
    Ok(target)
}

/// Deletes a project for good. This cannot be undone.
///
/// It accepts only a project that [`delete`] has moved away before, and only a person may do it.
pub fn delete_forever(folder: &Path, actor: &Actor) -> Result<()> {
    if !actor.is_person() {
        return Err(StoreError::PersonOnly);
    }
    let (layout, _) = deleted_project(folder)?;
    drop(ProjectLock::acquire(&layout.lock())?);
    SystemDisk
        .remove_folder(layout.root())
        .map_err(StoreError::io("remove", layout.root()))
}

fn deleted_project(folder: &Path) -> Result<(Layout, PathBuf)> {
    if SystemDisk
        .kind(folder)
        .map_err(StoreError::io("inspect", folder))?
        != Some(Kind::Folder)
    {
        return Err(StoreError::NotAProject("it is not a folder"));
    }
    let layout = Layout::existing(folder)?;
    let deleted = layout
        .root()
        .parent()
        .filter(|parent| parent.file_name().is_some_and(|name| name == DELETED))
        .ok_or(StoreError::NotAProject("it was not deleted before"))?
        .to_owned();
    // A link in place of the lock file would otherwise be opened below.
    layout.check_links(&SystemDisk)?;
    Ok((layout, deleted))
}

/// Moves a project that no engine has open.
fn move_unused(layout: &Layout, target: &Path) -> Result<()> {
    let lock = ProjectLock::acquire(&layout.lock())?;
    // COMPAT: Windows refuses to move a folder with an open file inside. If another engine opens
    // the project in this moment, its own open files make the move fail there.
    if cfg!(windows) {
        drop(lock);
        SystemDisk
            .rename(layout.root(), target)
            .map_err(StoreError::io("move", layout.root()))
    } else {
        let moved = SystemDisk
            .rename(layout.root(), target)
            .map_err(StoreError::io("move", layout.root()));
        drop(lock);
        moved
    }
}

impl Reader {
    /// Writes a complete copy with the same identity into a new folder inside `parent`.
    ///
    /// The project keeps capturing meanwhile. The copy shows one moment, and every body in it was
    /// checked. Snapshots are not included.
    pub fn back_up(&self, parent: &Path) -> Result<CopiedProject> {
        let manifest = Manifest::read(self.bodies.layout(), &**self.bodies.disk())?;
        let name = format!("{} backup", manifest.name);
        self.copy(parent, &name, &manifest)
    }

    /// Writes a copy that is a project of its own, with a new identity and name.
    ///
    /// It keeps the activity record, whose old entries name the original project.
    pub fn duplicate(&self, parent: &Path, name: &str) -> Result<CopiedProject> {
        check_name(name)?;
        let mut manifest = Manifest::read(self.bodies.layout(), &**self.bodies.disk())?;
        manifest.id = ProjectId::new();
        name.clone_into(&mut manifest.name);
        manifest.created = Timestamp::now();
        manifest.changed = manifest.created;
        self.copy(parent, name, &manifest)
    }

    fn copy(&self, parent: &Path, name: &str, manifest: &Manifest) -> Result<CopiedProject> {
        let parent = parent
            .canonicalize()
            .map_err(StoreError::io("open", parent))?;
        if parent.starts_with(self.bodies.layout().root()) {
            return Err(StoreError::InvalidName(
                "a project cannot hold its own copy",
            ));
        }
        let disk = &**self.bodies.disk();
        let folder = create_free_folder(disk, &parent, &folder_name(name))?;
        let result = self.fill_copy(&folder, manifest);
        if result.is_err() {
            let _ = disk.remove_folder(&folder);
        }
        result
    }

    fn fill_copy(&self, folder: &Path, manifest: &Manifest) -> Result<CopiedProject> {
        let layout = Layout::existing(folder)?;
        let disk = self.bodies.disk();
        let lock = ProjectLock::acquire(&layout.lock())?;
        for part in layout.folders() {
            disk.create_folder(&part)
                .map_err(StoreError::io("create", &part))?;
        }
        // Nothing that the copied database refers to may disappear before it is copied.
        let _hold = self.bodies.hold();
        migrate::copy(&self.connection, &layout, &**disk, &layout.database())?;
        let copied = database::open(&layout.database(), Access::Read)?;
        let target = Bodies::new(layout.clone(), disk.clone(), Some(lock));
        let unreadable = copy_bodies(&copied, &self.bodies, &target)?;
        copied.close().map_err(|(_, error)| error)?;
        // The manifest comes last, so an unfinished copy is never taken for a project.
        manifest.write(&layout, &**disk)?;
        Ok(CopiedProject {
            folder: layout.root().to_owned(),
            unreadable,
        })
    }
}

/// Copies the body files. Small bodies came with the database and are only checked.
fn copy_bodies(copied: &Connection, from: &Bodies, to: &Bodies) -> Result<Vec<BodyHash>> {
    let mut unreadable = Vec::new();
    let mut statement = copied.prepare("SELECT hash, size FROM bodies")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let body = BodyRef {
            hash: BodyHash::from_bytes(row.get(0)?),
            size: to_u64(row.get(1)?),
        };
        let done = if body.size > MAX_SMALL_BODY {
            copy_file(body, from, to)
        } else {
            to.check(copied, body)
        };
        match done {
            Err(StoreError::BodyMissing(hash) | StoreError::BodyCorrupted(hash)) => {
                unreadable.push(hash);
            }
            other => other?,
        }
    }
    Ok(unreadable)
}

fn copy_file(body: BodyRef, from: &Bodies, to: &Bodies) -> Result<()> {
    use std::io::Read;

    let mut reader = from.open(body)?;
    let mut writer = to.writer();
    let mut buffer = vec![0; COPY_BUFFER];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => writer.write(buffer.get(..count).unwrap_or_default())?,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(reader.explain(error)),
        }
    }
    writer.finish()?;
    Ok(())
}
