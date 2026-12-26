use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use rawbyte_core::id::ExchangeId;

use super::{USER, add, capture::entry, project, raw, with_large_body};
use crate::{
    LabelKind, NewStream, NewStreamMessage, Project, Side, StoreError, StreamContent,
    disk::{Disk, SystemDisk, faults::FaultyDisk},
    schema::{FORMAT_VERSION, MIGRATIONS, Migration},
};

/// The format after the current one, which only these tests know.
const NEXT: u32 = FORMAT_VERSION + 1;

const GOOD: &[Migration] = &[
    MIGRATIONS[0],
    Migration {
        from: FORMAT_VERSION,
        sql: "ALTER TABLE exchanges ADD COLUMN note TEXT; UPDATE exchanges SET note = 'moved';",
    },
];
/// The second statement fails after the first one changed data.
const BROKEN: &[Migration] = &[
    MIGRATIONS[0],
    Migration {
        from: FORMAT_VERSION,
        sql: "ALTER TABLE exchanges ADD COLUMN note TEXT; UPDATE exchanges SET nothing = 1;",
    },
];
const LOSES_REFERENCES: &[Migration] = &[
    MIGRATIONS[0],
    Migration {
        from: FORMAT_VERSION,
        sql: "PRAGMA defer_foreign_keys = ON; UPDATE exchanges SET seq = seq + 1000;",
    },
];
/// It ends the transaction, so the change is final before it is checked.
const ESCAPES: &[Migration] = &[
    MIGRATIONS[0],
    Migration {
        from: FORMAT_VERSION,
        sql: "DELETE FROM labels; COMMIT; BEGIN; PRAGMA user_version = 3; COMMIT; BEGIN; SELECT * FROM missing;",
    },
];

const REQUEST: &[u8] = b"POST /a?b=c HTTP/1.1\r\nHost: a\r\nhost: B\r\n\r\nrequest body \x00\xff";
const RESPONSE: &[u8] =
    b"HTTP/1.1 201 Created\nContent-Type: text/html\n\n<title>Sample</title>r\xe9sponse";

fn open(folder: &Path, migrations: &'static [Migration]) -> Result<Project, StoreError> {
    Project::open_on(folder, Arc::new(SystemDisk), migrations)
}

fn stored(name: &str) -> (tempfile::TempDir, PathBuf, ExchangeId) {
    let parent = tempfile::tempdir().unwrap();
    let mut project = Project::create(parent.path(), name).unwrap();
    let id = add(&mut project, REQUEST, Some(RESPONSE));
    project.add_label(id, LabelKind::Tag, "kept", USER).unwrap();
    let folder = project.folder().to_owned();
    drop(project);
    (parent, folder, id)
}

fn backups(folder: &Path) -> usize {
    fs::read_dir(folder.join("backups")).unwrap().count()
}

#[test]
fn a_project_moves_to_the_next_format() {
    let (_parent, folder, id) = stored("Old");
    let project = open(&folder, GOOD).unwrap();
    let note: String = project
        .connection
        .query_row("SELECT note FROM exchanges", [], |row| row.get(0))
        .unwrap();
    assert_eq!(note, "moved");
    assert_eq!(
        raw(&project.reader().unwrap(), id, Side::Request).unwrap(),
        REQUEST
    );
    assert_eq!(backups(&folder), 1);
    drop(project);

    // This version does not know the next format, so it now refuses the project.
    assert!(matches!(
        Project::open(&folder),
        Err(StoreError::NewerFormat { found: NEXT, .. })
    ));
    drop(open(&folder, GOOD).unwrap());
    assert_eq!(backups(&folder), 1, "a current project is not copied again");
}

#[test]
fn a_failed_migration_leaves_the_project_usable() {
    for (name, migrations) in [
        ("broken", BROKEN),
        ("references", LOSES_REFERENCES),
        ("escapes", ESCAPES),
    ] {
        let (_parent, folder, id) = stored(name);
        let error = open(&folder, migrations).unwrap_err();
        assert!(
            matches!(
                error,
                StoreError::MigrationFailed {
                    from: FORMAT_VERSION,
                    ..
                }
            ),
            "{name}: {error}"
        );
        let project = Project::open(&folder).unwrap();
        let reader = project.reader().unwrap();
        assert_eq!(
            raw(&reader, id, Side::Response).unwrap(),
            RESPONSE,
            "{name}"
        );
        assert_eq!(
            reader.labels(id).unwrap(),
            [("tag".into(), "kept".into())],
            "{name}"
        );
        assert!(project.verify().unwrap().is_healthy(), "{name}");
    }
}

#[test]
fn a_disk_failure_at_any_step_of_a_migration_loses_nothing() {
    for (name, migrations) in [("good", GOOD), ("escapes", ESCAPES)] {
        for step in 0..25 {
            let (_parent, folder, id) = stored(name);
            let disk = FaultyDisk::healthy();
            disk.actions_left
                .store(step, std::sync::atomic::Ordering::SeqCst);
            let shared: Arc<dyn Disk> = Arc::new(disk);
            drop(Project::open_on(&folder, shared, migrations));
            // Either format may be there now, but the next version must open it with all data.
            let project =
                open(&folder, GOOD).unwrap_or_else(|error| panic!("{name}, step {step}: {error}"));
            let reader = project.reader().unwrap();
            assert_eq!(raw(&reader, id, Side::Request).unwrap(), REQUEST);
            assert!(project.verify().unwrap().is_healthy());
        }
    }
}

#[test]
fn a_crash_between_manifest_and_database_is_continued() {
    let (_parent, folder, id) = stored("Half");
    let manifest = folder.join("rawbyte.json");
    let text = fs::read_to_string(&manifest).unwrap();
    let raised = text.replace(
        &format!("\"format\": {FORMAT_VERSION}"),
        &format!("\"format\": {NEXT}"),
    );
    assert_ne!(raised, text);
    fs::write(&manifest, raised).unwrap();
    // The manifest reader of this version stops at the current format, as an older engine would.
    assert!(matches!(
        Project::open(&folder),
        Err(StoreError::NewerFormat { .. })
    ));
    let project = open(&folder, GOOD).unwrap();
    assert!(project.reader().unwrap().exchange(id).is_ok());
}

#[test]
fn a_manifest_cannot_name_a_backup_elsewhere() {
    let (parent, folder, id) = stored("Hostile");
    fs::write(parent.path().join("other.db"), b"x").unwrap();
    let manifest = folder.join("rawbyte.json");
    let text = fs::read_to_string(&manifest).unwrap();
    for name in [
        "../../other.db",
        "format-/../../../other.db",
        "",
        "format-1-5.db",
        "C:other.db",
    ] {
        let noted = text.replacen('{', &format!("{{\"migrating\": {name:?},"), 1);
        fs::write(&manifest, noted).unwrap();
        assert!(
            matches!(open(&folder, GOOD), Err(StoreError::Damaged(_))),
            "{name}"
        );
    }
    fs::write(&manifest, text).unwrap();
    assert!(
        Project::open(&folder)
            .unwrap()
            .reader()
            .unwrap()
            .exchange(id)
            .is_ok()
    );
}

fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/format-1")
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Opens the project that was written when format 1 was made. It must stay readable forever.
#[test]
fn the_sample_of_format_1_opens() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("sample");
    copy(&sample(), &folder);
    let project = Project::open(&folder).unwrap();
    assert_eq!(project.name(), "Sample of format 1");
    let reader = project.reader().unwrap();
    let query = rawbyte_query::parse("tag:kept sort:time", rawbyte_query::Area::Traffic).unwrap();
    let page = reader
        .search(&query, &crate::SearchOptions::default())
        .unwrap();
    let id = page.exchanges[0].id;
    assert_eq!(raw(&reader, id, Side::Request).unwrap(), REQUEST);
    assert_eq!(raw(&reader, id, Side::Response).unwrap(), RESPONSE);
    let large = page.exchanges[1].id;
    assert_eq!(
        raw(&reader, large, Side::Request).unwrap(),
        with_large_body("large ")
    );
    assert_eq!(reader.evidence(id).unwrap()[0].note, "proof");
    let stream = reader.streams(id).unwrap()[0];
    let messages = reader.stream_messages(stream, 0, 10).unwrap();
    assert_eq!(
        messages[0].content,
        StreamContent::Inline(b"hello".to_vec())
    );
    assert_eq!(
        reader.activity(project.id(), 0, 10).unwrap()[0].body,
        "{\"sample\": true}"
    );
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
#[ignore = "writes samples/format-1, which must never change after the format is released"]
fn write_the_sample() {
    let (_parent, mut project) = project();
    project.rename("Sample of format 1").unwrap();
    let id = add(&mut project, REQUEST, Some(RESPONSE));
    project.add_label(id, LabelKind::Tag, "kept", USER).unwrap();
    project.pin_evidence(id, "proof", USER).unwrap();
    let large = add(&mut project, &with_large_body("large "), None);
    project
        .add_label(large, LabelKind::Tag, "kept", USER)
        .unwrap();
    let stream = NewStream {
        exchange: Some(id),
        identity: Some("admin".into()),
        protocol: "websocket".into(),
    };
    let stream = project.add_stream(&stream, USER).unwrap();
    let message = NewStreamMessage {
        time: rawbyte_core::Timestamp::now(),
        direction: crate::Direction::Sent,
        kind: "text",
        bytes: b"hello",
        limit: None,
        cut_from: None,
    };
    project.add_stream_message(stream, &message, USER).unwrap();
    let first = entry(project.id(), None, "{\"sample\": true}");
    project.append_activity(&first).unwrap();
    project.index_some(10).unwrap();
    let folder = project.folder().to_owned();
    project.close().unwrap();
    assert!(!sample().exists(), "remove the old sample on purpose first");
    copy(&folder, &sample());
    fs::remove_file(sample().join("project.lock")).unwrap();
}
