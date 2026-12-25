//! Moves a project to the current format, or leaves it exactly as it was.
//!
//! 1. Copy the database to `backups/`.
//! 2. Raise the format in the manifest and note the copy there. From here on, an older version
//!    refuses the project, and an interrupted migration is recognized.
//! 3. Change the database in one transaction, and check it before the commit.
//! 4. Check the file again after the commit, then remove the note.
//!
//! When anything fails, the copy is put back. After a crash or a second failure the note is still
//! there, so the next open puts the copy back and starts again. Body files never change, so they
//! are not copied.

use std::path::Path;

use rawbyte_core::Timestamp;
use rusqlite::Connection;

use crate::{
    database::{self, Access},
    disk::{Disk, Kind},
    error::{Result, StoreError},
    manifest::Manifest,
    place::{Layout, expect},
    schema::{self, Migration},
};

/// Format after the last migration.
pub(crate) fn newest(migrations: &[Migration]) -> u32 {
    migrations
        .last()
        .map_or(1, |migration| migration.from.saturating_add(1))
}

/// Opens the database and brings it to the format after the last migration.
pub(crate) fn open_current(
    layout: &Layout,
    disk: &dyn Disk,
    manifest: &mut Manifest,
    migrations: &[Migration],
) -> Result<Connection> {
    let target = newest(migrations);
    if let Some(copy) = manifest.migrating.clone() {
        put_back(layout, disk, &copy)?;
        manifest.migrating = None;
        manifest.write(layout, disk)?;
    }
    let path = layout.database();
    let connection = database::open(&path, Access::Write)?;
    if connection.is_readonly("main")? {
        return Err(StoreError::ReadOnly(path));
    }
    let found = database::version(&connection)?;
    if found > target {
        return Err(StoreError::NewerFormat {
            found,
            supported: target,
        });
    }
    if found == 0 {
        return Err(StoreError::Damaged("the database has no format".into()));
    }
    let past = |migration: &&Migration| migration.from < found;
    let done: Vec<Migration> = migrations.iter().take_while(past).copied().collect();
    let next: Vec<Migration> = migrations.iter().skip_while(past).copied().collect();
    schema::check(&connection, &done)?;
    if next.is_empty() {
        if manifest.format != target {
            manifest.format = target;
            manifest.write(layout, disk)?;
        }
        return Ok(connection);
    }
    migrate(
        layout, disk, manifest, connection, found, target, &next, migrations,
    )
    .map_err(|cause| StoreError::MigrationFailed {
        from: found,
        cause: Box::new(cause),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "one caller, and each value is a separate fact"
)]
fn migrate(
    layout: &Layout,
    disk: &dyn Disk,
    manifest: &mut Manifest,
    mut connection: Connection,
    from: u32,
    target: u32,
    steps: &[Migration],
    all: &[Migration],
) -> Result<Connection> {
    let name = format!("format-{from}-{}.db", Timestamp::now().as_millis());
    copy(&connection, layout, disk, &layout.backups().join(&name))?;
    manifest.format = target;
    manifest.migrating = Some(name.clone());
    manifest.write(layout, disk)?;

    let changed = change(&mut connection, target, steps, all);
    let checked = changed.and_then(|()| {
        let problems = database::check_integrity(&connection)?;
        match problems.into_iter().next() {
            None => Ok(()),
            Some(problem) => Err(StoreError::Damaged(problem)),
        }
    });
    match checked {
        Ok(()) => {
            manifest.migrating = None;
            manifest.write(layout, disk)?;
            Ok(connection)
        }
        Err(cause) => {
            drop(connection);
            put_back(layout, disk, &name)?;
            manifest.format = from;
            manifest.migrating = None;
            manifest.write(layout, disk)?;
            Err(cause)
        }
    }
}

fn change(
    connection: &mut Connection,
    target: u32,
    steps: &[Migration],
    all: &[Migration],
) -> Result<()> {
    let transaction = connection.transaction()?;
    for step in steps {
        transaction.execute_batch(step.sql)?;
    }
    transaction.pragma_update(None, "user_version", target)?;
    schema::check(&transaction, all)?;
    if transaction
        .prepare("PRAGMA foreign_key_check")?
        .exists([])?
    {
        return Err(StoreError::Damaged("a migration broke a reference".into()));
    }
    transaction.commit()?;
    Ok(())
}

/// Writes a consistent copy of the database while others may keep writing to it.
///
/// The copy gets its name only when it is complete and on the device.
pub(crate) fn copy(
    connection: &Connection,
    layout: &Layout,
    disk: &dyn Disk,
    destination: &Path,
) -> Result<()> {
    let name = destination.file_name().unwrap_or_default();
    let temporary = layout.temporary().join(name);
    let result = write_copy(connection, disk, &temporary).and_then(|()| {
        disk.rename(&temporary, destination)
            .map_err(StoreError::io("write", destination))
    });
    if result.is_err() {
        let _ = disk.remove_file(&temporary);
    }
    result?;
    match destination.parent() {
        Some(folder) => disk
            .sync_folder(folder)
            .map_err(StoreError::io("flush", folder)),
        None => Ok(()),
    }
}

fn write_copy(connection: &Connection, disk: &dyn Disk, path: &Path) -> Result<()> {
    let target = path
        .to_str()
        .ok_or(StoreError::InvalidName("the folder path is not valid text"))?;
    connection.execute("VACUUM INTO ?1", [target])?;
    disk.flush(path).map_err(StoreError::io("flush", path))
}

/// Replaces the database with a copy from `backups/`, which stays where it is.
///
/// The manifest still notes the copy, so a crash in here is repaired by the next open.
fn put_back(layout: &Layout, disk: &dyn Disk, name: &str) -> Result<()> {
    let number = name
        .strip_prefix("format-")
        .and_then(|rest| rest.strip_suffix(".db"))
        .unwrap_or_default();
    // SECURITY: the name comes from the manifest, so it may only name a file in that folder.
    let is_safe = !number.is_empty()
        && number
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-');
    let copy = layout.backups().join(name);
    if !is_safe || !expect(disk, &copy, |kind| matches!(kind, Kind::File { .. }))? {
        return Err(StoreError::Damaged(
            "a format update was interrupted and its backup is missing".into(),
        ));
    }
    let temporary = layout.temporary().join("restored.db");
    remove_if_there(disk, &temporary)?;
    crate::disk::copy_file(disk, &copy, &temporary)?;
    // A log of the old file would otherwise be applied to the new one.
    remove_if_there(disk, &layout.database_log())?;
    remove_if_there(disk, &layout.database_shared())?;
    place(layout, disk, &temporary)
}

fn remove_if_there(disk: &dyn Disk, path: &Path) -> Result<()> {
    if disk
        .kind(path)
        .map_err(StoreError::io("inspect", path))?
        .is_some()
    {
        disk.remove_file(path)
            .map_err(StoreError::io("remove", path))?;
    }
    Ok(())
}

/// Closes the database and puts a finished file in its place.
pub(crate) fn swap(
    layout: &Layout,
    disk: &dyn Disk,
    connection: Connection,
    prepared: &Path,
) -> Result<()> {
    close(layout, disk, connection)?;
    place(layout, disk, prepared)
}

fn place(layout: &Layout, disk: &dyn Disk, prepared: &Path) -> Result<()> {
    let database = layout.database();
    disk.rename(prepared, &database)
        .map_err(StoreError::io("write", &database))?;
    disk.sync_folder(layout.root())
        .map_err(StoreError::io("flush", layout.root()))
}

/// Closes the last connection and makes sure that no log is left.
///
/// A leftover log would be applied to the file that takes the database's place.
fn close(layout: &Layout, disk: &dyn Disk, connection: Connection) -> Result<()> {
    connection.close().map_err(|(_, error)| error)?;
    let log = layout.database_log();
    let has_log = disk
        .kind(&log)
        .map_err(StoreError::io("inspect", &log))?
        .is_some_and(|kind| kind != Kind::File { size: 0 });
    if has_log {
        return Err(StoreError::Busy);
    }
    Ok(())
}
