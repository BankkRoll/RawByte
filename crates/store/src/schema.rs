//! The database layout of every format version.
//!
//! `FORMAT.md` explains the tables. A published version never changes: a new layout gets a new
//! number and a [`Migration`] that leads to it.

use rusqlite::Connection;

use crate::error::{Result, StoreError};

/// Format that this version writes.
pub(crate) const FORMAT_VERSION: u32 = 2;

/// One step from a format to the next.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Migration {
    /// Format the step starts from. It leads to the number after it.
    pub(crate) from: u32,
    /// Statements that change the layout and move the data.
    pub(crate) sql: &'static str,
}

/// Every step, oldest first.
pub(crate) const MIGRATIONS: &[Migration] = &[Migration {
    from: 1,
    sql: CHAINS_AND_REPLAY,
}];

/// Marks the file as a Rawbyte project in SQLite's own header.
pub(crate) const APPLICATION_ID: i32 = 0x5242_5954;

const FORMAT_1: &str = "
CREATE TABLE exchanges (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    started INTEGER NOT NULL,
    duration_ms INTEGER,
    scheme TEXT,
    host TEXT,
    host_key TEXT,
    port INTEGER,
    protocol TEXT,
    tls TEXT,
    ip TEXT,
    process TEXT,
    device TEXT,
    source TEXT,
    identity TEXT,
    role TEXT,
    tenant TEXT,
    run TEXT,
    in_scope INTEGER,
    redirected_from TEXT,
    connection TEXT CHECK (length(CAST(connection AS BLOB)) <= 32768),
    color TEXT,
    method TEXT NOT NULL,
    method_key TEXT NOT NULL,
    path TEXT NOT NULL,
    path_key TEXT NOT NULL,
    query TEXT,
    request_type TEXT,
    request_size INTEGER NOT NULL,
    auth INTEGER NOT NULL,
    grpc_method TEXT,
    status INTEGER,
    response_type TEXT,
    response_type_key TEXT,
    response_size INTEGER,
    redirect TEXT,
    title TEXT
) STRICT;
CREATE INDEX exchanges_started ON exchanges (started, seq);
CREATE INDEX exchanges_host ON exchanges (host_key, started, seq);
CREATE INDEX exchanges_host_up ON exchanges (host_key, started DESC, seq DESC);
CREATE INDEX exchanges_status ON exchanges (status, started, seq);
CREATE INDEX exchanges_status_up ON exchanges (status, started DESC, seq DESC);
CREATE INDEX exchanges_method ON exchanges (method_key, started, seq);
CREATE INDEX exchanges_method_up ON exchanges (method_key, started DESC, seq DESC);
CREATE INDEX exchanges_path ON exchanges (path_key, started, seq);
CREATE INDEX exchanges_duration ON exchanges (duration_ms, started, seq);
CREATE INDEX exchanges_response_size ON exchanges (response_size, started, seq);
CREATE INDEX exchanges_request_type ON exchanges (
    substr(request_type, 1, instr(request_type || ';', ';') - 1), started, seq);
CREATE INDEX exchanges_response_type ON exchanges (
    substr(response_type, 1, instr(response_type || ';', ';') - 1), started, seq);
CREATE INDEX exchanges_response_type_key ON exchanges (response_type_key, started, seq);
CREATE INDEX exchanges_response_type_up ON exchanges (response_type_key, started DESC, seq DESC);
CREATE INDEX exchanges_run ON exchanges (run, seq) WHERE run IS NOT NULL;
CREATE INDEX exchanges_redirected ON exchanges (redirected_from) WHERE redirected_from IS NOT NULL;
CREATE INDEX exchanges_identity ON exchanges (identity COLLATE NOCASE, seq) WHERE identity IS NOT NULL;

CREATE TABLE bodies (
    id INTEGER PRIMARY KEY,
    hash BLOB NOT NULL UNIQUE CHECK (length(hash) = 32),
    size INTEGER NOT NULL,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    is_compressed INTEGER NOT NULL CHECK (is_compressed IN (0, 1)),
    content BLOB,
    CHECK ((size <= 16384) = (content IS NOT NULL))
) STRICT;

CREATE TABLE messages (
    id INTEGER PRIMARY KEY,
    exchange INTEGER NOT NULL REFERENCES exchanges (seq) ON DELETE CASCADE,
    side INTEGER NOT NULL CHECK (side IN (0, 1, 2, 3)),
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    head BLOB NOT NULL,
    body BLOB REFERENCES bodies (hash),
    body_size INTEGER NOT NULL,
    wire_size INTEGER NOT NULL,
    completeness INTEGER NOT NULL,
    UNIQUE (exchange, side)
) STRICT;
CREATE INDEX messages_body ON messages (body) WHERE body IS NOT NULL;
CREATE TRIGGER messages_never_change BEFORE UPDATE ON messages
BEGIN SELECT RAISE(ABORT, 'stored messages never change'); END;

CREATE TABLE streams (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    exchange INTEGER REFERENCES exchanges (seq) ON DELETE CASCADE,
    identity TEXT,
    protocol TEXT NOT NULL,
    closed INTEGER
) STRICT;
CREATE INDEX streams_exchange ON streams (exchange) WHERE exchange IS NOT NULL;

CREATE TABLE stream_messages (
    id INTEGER PRIMARY KEY,
    stream INTEGER NOT NULL REFERENCES streams (seq) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    time INTEGER NOT NULL,
    direction INTEGER NOT NULL CHECK (direction IN (0, 1)),
    kind TEXT NOT NULL,
    content BLOB,
    body BLOB REFERENCES bodies (hash),
    size INTEGER NOT NULL,
    wire_size INTEGER NOT NULL,
    completeness INTEGER NOT NULL,
    UNIQUE (stream, position),
    CHECK (content IS NULL OR body IS NULL)
) STRICT;
CREATE INDEX stream_messages_time ON stream_messages (time, id);
CREATE INDEX stream_messages_body ON stream_messages (body) WHERE body IS NOT NULL;
CREATE TRIGGER stream_messages_never_change BEFORE UPDATE ON stream_messages
BEGIN SELECT RAISE(ABORT, 'stored messages never change'); END;

CREATE TABLE labels (
    id INTEGER PRIMARY KEY,
    exchange INTEGER NOT NULL REFERENCES exchanges (seq) ON DELETE CASCADE,
    field TEXT NOT NULL,
    value TEXT NOT NULL,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    UNIQUE (exchange, field, value)
) STRICT;
CREATE INDEX labels_value ON labels (field, value COLLATE NOCASE, exchange);

CREATE TABLE evidence (
    id TEXT PRIMARY KEY,
    exchange INTEGER NOT NULL REFERENCES exchanges (seq) ON DELETE RESTRICT,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    content_hash BLOB NOT NULL CHECK (length(content_hash) = 32),
    note TEXT NOT NULL
) STRICT;
CREATE INDEX evidence_exchange ON evidence (exchange);

CREATE TABLE removed (
    id TEXT PRIMARY KEY,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    reason TEXT NOT NULL
) STRICT;

CREATE TABLE activity (
    id INTEGER PRIMARY KEY,
    project TEXT NOT NULL,
    sequence INTEGER NOT NULL,
    action TEXT NOT NULL,
    time INTEGER NOT NULL,
    command TEXT NOT NULL,
    body TEXT NOT NULL,
    previous BLOB NOT NULL CHECK (length(previous) = 32),
    hash BLOB NOT NULL CHECK (length(hash) = 32),
    UNIQUE (project, sequence)
) STRICT;
CREATE INDEX activity_action ON activity (action);
CREATE INDEX activity_time ON activity (time);
CREATE TRIGGER activity_never_changes BEFORE UPDATE ON activity
BEGIN SELECT RAISE(ABORT, 'the activity record is append-only'); END;
CREATE TRIGGER activity_is_never_deleted BEFORE DELETE ON activity
BEGIN SELECT RAISE(ABORT, 'the activity record is append-only'); END;
CREATE TRIGGER activity_has_no_gaps BEFORE INSERT ON activity
WHEN NEW.sequence IS NOT (
        SELECT coalesce(max(sequence), 0) + 1 FROM activity WHERE project = NEW.project)
    OR EXISTS (SELECT 1 FROM activity WHERE id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'the activity record has no gaps'); END;

CREATE TABLE index_queue (
    exchange INTEGER PRIMARY KEY REFERENCES exchanges (seq) ON DELETE CASCADE
) STRICT;

CREATE VIRTUAL TABLE search USING fts5 (
    request_head, request_body, response_head, response_body, parameters, notes,
    content = '', contentless_delete = 1, detail = column,
    tokenize = 'trigram case_sensitive 1'
);

CREATE TABLE stream_queue (
    message INTEGER PRIMARY KEY REFERENCES stream_messages (id) ON DELETE CASCADE
) STRICT;

CREATE VIRTUAL TABLE stream_search USING fts5 (
    content,
    content = '', contentless_delete = 1, detail = none,
    tokenize = 'trigram case_sensitive 1'
);
";

/// Format 2 adds saved transform chains and the requests of Replay.
const CHAINS_AND_REPLAY: &str = "
CREATE TABLE chains (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL
) STRICT;

CREATE TABLE chain_versions (
    id INTEGER PRIMARY KEY,
    chain INTEGER NOT NULL REFERENCES chains (seq) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    name TEXT NOT NULL,
    step_count INTEGER NOT NULL,
    steps TEXT NOT NULL,
    UNIQUE (chain, version)
) STRICT;
CREATE TRIGGER chain_versions_never_change BEFORE UPDATE ON chain_versions
BEGIN SELECT RAISE(ABORT, 'saved versions never change'); END;

CREATE TABLE replay_groups (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    name TEXT NOT NULL,
    color TEXT
) STRICT;

CREATE TABLE replay_tabs (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    in_group INTEGER REFERENCES replay_groups (seq) ON DELETE SET NULL,
    position INTEGER NOT NULL,
    is_closed INTEGER NOT NULL CHECK (is_closed IN (0, 1)),
    is_active INTEGER NOT NULL CHECK (is_active IN (0, 1)),
    name TEXT,
    color TEXT,
    ignored TEXT NOT NULL,
    method TEXT NOT NULL,
    host TEXT NOT NULL,
    path TEXT NOT NULL,
    draft TEXT NOT NULL,
    revision INTEGER NOT NULL,
    base INTEGER REFERENCES replay_versions (seq) ON DELETE SET NULL
) STRICT;
CREATE INDEX replay_tabs_position ON replay_tabs (position, seq);
CREATE INDEX replay_tabs_group ON replay_tabs (in_group) WHERE in_group IS NOT NULL;
CREATE INDEX replay_tabs_base ON replay_tabs (base) WHERE base IS NOT NULL;

CREATE TABLE replay_branches (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    tab INTEGER NOT NULL REFERENCES replay_tabs (seq) ON DELETE CASCADE,
    name TEXT NOT NULL,
    UNIQUE (tab, name)
) STRICT;

CREATE TABLE replay_versions (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    changed INTEGER NOT NULL,
    actor TEXT NOT NULL,
    tab INTEGER NOT NULL REFERENCES replay_tabs (seq) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    branch INTEGER NOT NULL REFERENCES replay_branches (seq) ON DELETE CASCADE,
    parent INTEGER REFERENCES replay_versions (seq) ON DELETE CASCADE,
    name TEXT,
    draft TEXT NOT NULL,
    result TEXT NOT NULL,
    UNIQUE (tab, number)
) STRICT;
CREATE INDEX replay_versions_branch ON replay_versions (branch);
CREATE INDEX replay_versions_parent ON replay_versions (parent) WHERE parent IS NOT NULL;
CREATE TRIGGER replay_versions_never_change
BEFORE UPDATE OF id, created, tab, number, branch, parent, draft, result ON replay_versions
BEGIN SELECT RAISE(ABORT, 'a send never changes'); END;
";

/// Creates the layout of the given steps in an empty database.
pub(crate) fn create(connection: &Connection, migrations: &[Migration]) -> Result<u32> {
    connection.execute_batch(FORMAT_1)?;
    let mut version = 1;
    for migration in migrations {
        if migration.from != version {
            return Err(StoreError::Damaged("a migration step is missing".into()));
        }
        connection.execute_batch(migration.sql)?;
        version = version.saturating_add(1);
    }
    Ok(version)
}

/// Fails unless the database has exactly the tables, indexes and triggers of its version.
///
/// SECURITY: a project from someone else may carry an extra trigger or a changed view. Comparing
/// the whole layout refuses both, along with a file that lost the triggers which protect the
/// activity record.
pub(crate) fn check(connection: &Connection, migrations: &[Migration]) -> Result<()> {
    let model = Connection::open_in_memory()?;
    create(&model, migrations)?;
    let expected = objects(&model)?;
    let found = objects(connection)?;
    if let Some(name) = found
        .iter()
        .find(|object| !expected.contains(object))
        .or_else(|| expected.iter().find(|object| !found.contains(object)))
        .map(|object| object.1.clone())
    {
        return Err(StoreError::Damaged(format!(
            "`{}` in the database is not what its format describes",
            name.escape_debug()
        )));
    }
    Ok(())
}

type Object = (String, String, Option<String>);

fn objects(connection: &Connection) -> Result<Vec<Object>> {
    // Statistics are written by SQLite itself and only guide its choice of index.
    let mut statement = connection.prepare(
        "SELECT type, name, sql FROM sqlite_schema
         WHERE name NOT IN ('sqlite_stat1', 'sqlite_stat4') ORDER BY type, name LIMIT 1000",
    )?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{check, create};

    fn database() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        create(&connection, &[]).unwrap();
        connection
    }

    #[test]
    fn accepts_its_own_layout() {
        let connection = database();
        connection.execute_batch("ANALYZE").unwrap();
        check(&connection, &[]).unwrap();
    }

    #[test]
    fn refuses_every_change_to_the_layout() {
        for change in [
            "CREATE TRIGGER extra AFTER INSERT ON exchanges BEGIN DELETE FROM labels; END",
            "CREATE VIEW extra AS SELECT 1",
            "DROP TRIGGER activity_never_changes",
            "DROP INDEX exchanges_host",
            "ALTER TABLE evidence ADD COLUMN more TEXT",
            "DROP TRIGGER messages_never_change;
             CREATE TRIGGER messages_never_change BEFORE UPDATE ON messages BEGIN SELECT 1; END",
        ] {
            let connection = database();
            connection.execute_batch(change).unwrap();
            assert!(check(&connection, &[]).is_err(), "{change}");
        }
    }

    #[test]
    fn the_activity_table_refuses_every_change() {
        let connection = database();
        let add = |sequence: i64| {
            format!(
                "INTO activity VALUES (NULL, 'p', {sequence}, 'a', 0, 'c', '{{}}', zeroblob(32), zeroblob(32))"
            )
        };
        connection
            .execute_batch(&format!("INSERT {}", add(1)))
            .unwrap();
        connection
            .execute_batch(&format!("INSERT {}", add(2)))
            .unwrap();
        for statement in [
            "UPDATE activity SET body = 'x'".to_owned(),
            "UPDATE OR REPLACE activity SET sequence = 1 WHERE sequence = 2".to_owned(),
            "DELETE FROM activity".to_owned(),
            "DELETE FROM activity WHERE sequence = 2".to_owned(),
            format!("INSERT OR REPLACE {}", add(1)),
            format!("REPLACE {}", add(2)),
            format!("INSERT {}", add(2)),
            format!("INSERT {}", add(4)),
            format!("INSERT {}", add(0)),
            // A right sequence that takes the row of another entry.
            format!("INSERT OR REPLACE {}", add(3).replace("NULL", "1")),
        ] {
            assert!(connection.execute_batch(&statement).is_err(), "{statement}");
        }
        let count: i64 = connection
            .query_row("SELECT count(*) FROM activity", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }
}
