//! Opens the SQLite file with the settings that every connection needs.

use std::{net::IpAddr, path::Path, time::Duration};

use rusqlite::{
    Connection, OpenFlags, config::DbConfig, functions::FunctionFlags, limits::Limit,
    types::ValueRef,
};

use crate::{
    error::{Result, StoreError},
    schema::{self, APPLICATION_ID, Migration},
};

/// How long to wait for another connection of this engine. Writers are short.
const BUSY: Duration = Duration::from_secs(10);

/// Largest value SQLite may hold or return. Everything bigger lives in body files.
const MAX_VALUE_BYTES: i32 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    Create,
    Write,
    Read,
}

/// Opens a database file. The caller has already refused links in its place.
pub(crate) fn open(path: &Path, access: Access) -> Result<Connection> {
    let mode = match access {
        Access::Create => OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        Access::Write => OpenFlags::SQLITE_OPEN_READ_WRITE,
        Access::Read => OpenFlags::SQLITE_OPEN_READ_ONLY,
    };
    let flags = mode | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    // COMPAT: the default Windows file layer stops at 260 characters.
    #[cfg(windows)]
    let connection = Connection::open_with_flags_and_vfs(path, flags, c"win32-longpath")?;
    #[cfg(not(windows))]
    let connection = Connection::open_with_flags(path, flags)?;

    connection.busy_timeout(BUSY)?;
    connection.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_VALUE_BYTES)?;
    // SECURITY: the file may come from someone else. These settings stop its layout from calling
    // functions, and stop any statement from editing SQLite's internal tables.
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    connection.execute_batch(
        "PRAGMA cell_size_check = ON;
         PRAGMA foreign_keys = ON;
         PRAGMA recursive_triggers = ON;
         PRAGMA mmap_size = 0;
         PRAGMA cache_size = -65536;
         PRAGMA temp_store = MEMORY;",
    )?;
    add_functions(&connection)?;
    if access != Access::Read {
        // FULL makes a commit survive a power cut, not only a crash of this program.
        connection.execute_batch(
            "PRAGMA secure_delete = ON;
             PRAGMA synchronous = FULL;
             PRAGMA journal_size_limit = 67108864;",
        )?;
        let mode: String =
            connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        if mode != "wal" {
            return Err(StoreError::Damaged(
                "the database cannot use write-ahead logging here".into(),
            ));
        }
    }
    Ok(connection)
}

/// Adds the functions that searches use, so that SQL compares text and addresses exactly as the
/// query language defines.
fn add_functions(connection: &Connection) -> Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_DIRECTONLY;
    connection.create_scalar_function(c"fold", 1, flags, |context| {
        Ok(match context.get_raw(0) {
            ValueRef::Text(text) => {
                Some(String::from_utf8_lossy(&rawbyte_query::matching::fold(text)).into_owned())
            }
            _ => None,
        })
    })?;
    connection.create_scalar_function(c"address_key", 1, flags, |context| {
        Ok(match context.get_raw(0) {
            ValueRef::Text(text) => std::str::from_utf8(text)
                .ok()
                .and_then(|text| text.parse().ok())
                .map(address_key),
            _ => None,
        })
    })?;
    Ok(())
}

/// Bytes that sort like the address: IPv4 before IPv6, then by number.
pub(crate) fn address_key(address: IpAddr) -> Vec<u8> {
    match address {
        IpAddr::V4(address) => [&[4][..], &address.octets()].concat(),
        IpAddr::V6(address) => [&[6][..], &address.octets()].concat(),
    }
}

/// Fills a new database file with the current layout.
pub(crate) fn initialize(connection: &mut Connection, migrations: &[Migration]) -> Result<()> {
    let transaction = connection.transaction()?;
    let version = schema::create(&transaction, migrations)?;
    transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    transaction.pragma_update(None, "user_version", version)?;
    transaction.commit()?;
    Ok(())
}

/// Format version recorded in the database itself.
pub(crate) fn version(connection: &Connection) -> Result<u32> {
    let id: i32 = connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if id != APPLICATION_ID {
        return Err(StoreError::NotAProject(
            "`project.db` was not made by Rawbyte",
        ));
    }
    Ok(connection.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Full check of the database file. It reads everything, so a large project takes a while.
pub(crate) fn check_integrity(connection: &Connection) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let mut statement = connection.prepare("PRAGMA integrity_check(20)")?;
    for line in statement.query_map([], |row| row.get::<_, String>(0))? {
        let line = line?;
        if line != "ok" {
            problems.push(line);
        }
    }
    let mut statement = connection.prepare("PRAGMA foreign_key_check")?;
    let broken = statement.query_map([], |row| row.get::<_, String>(0))?;
    for table in broken.take(20) {
        problems.push(format!("a row in `{}` refers to a missing row", table?));
    }
    Ok(problems)
}
