use std::{
    fs,
    path::Path,
    sync::{Arc, atomic::Ordering::SeqCst},
};

use rawbyte_core::{Actor, id::RunId};

use super::{USER, add, capture::entry, contents, damage, project, raw, with_large_body};
use crate::{
    MAX_SMALL_BODY, Project, Side, StoreError,
    disk::{
        Disk, Kind, SystemDisk,
        faults::{FaultyDisk, Step},
    },
    library,
    testing::link_folder,
};

const REQUEST: &[u8] = b"POST / HTTP/1.1\r\n\r\nthe body";

#[test]
fn only_one_engine_can_open_a_project() {
    let (_parent, project) = project();
    let folder = project.folder().to_owned();
    assert!(matches!(Project::open(&folder), Err(StoreError::InUse)));
    let bodies = project.bodies();
    drop(project);
    assert!(
        matches!(Project::open(&folder), Err(StoreError::InUse)),
        "a body writer may still be running"
    );
    drop(bodies);
    Project::open(&folder).unwrap();
}

#[test]
fn a_newer_project_is_refused_without_a_change() {
    let (_parent, project) = project();
    let folder = project.folder().to_owned();
    project.close().unwrap();
    let manifest = folder.join("rawbyte.json");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, text.replace("\"format\": 1", "\"format\": 2")).unwrap();
    let before = contents(&folder);
    let is_newer = |error| {
        matches!(
            error,
            StoreError::NewerFormat {
                found: 2,
                supported: 1
            }
        )
    };
    assert!(is_newer(Project::open(&folder).unwrap_err()));
    assert!(is_newer(library::inspect(&folder).unwrap_err()));
    assert!(is_newer(library::archive(&folder).unwrap_err()));
    assert_eq!(contents(&folder), before);
}

#[test]
fn a_newer_database_is_refused() {
    let (_parent, project) = project();
    let folder = project.folder().to_owned();
    project
        .connection
        .execute_batch("PRAGMA user_version = 7")
        .unwrap();
    project.close().unwrap();
    let before = fs::read(folder.join("project.db")).unwrap();
    assert!(matches!(
        Project::open(&folder),
        Err(StoreError::NewerFormat { found: 7, .. })
    ));
    assert_eq!(fs::read(folder.join("project.db")).unwrap(), before);
}

#[test]
fn a_name_change_keeps_the_folder_and_unknown_fields() {
    let (_parent, mut project) = project();
    let folder = project.folder().to_owned();
    project.rename("Neuer Name / 2").unwrap();
    assert!(project.rename("").is_err());
    drop(project);
    let manifest = folder.join("rawbyte.json");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        text.replacen('{', "{\"from_the_future\": [1, {}],", 1),
    )
    .unwrap();
    let mut project = Project::open(&folder).unwrap();
    assert_eq!(project.name(), "Neuer Name / 2");
    project.rename("Again").unwrap();
    assert_eq!(project.folder(), folder);
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(text.contains("from_the_future"), "{text}");
}

#[test]
fn an_archived_project_must_be_unarchived_first() {
    let (parent, project) = project();
    let folder = project.folder().to_owned();
    assert!(matches!(library::archive(&folder), Err(StoreError::InUse)));
    drop(project);
    library::archive(&folder).unwrap();
    assert!(matches!(Project::open(&folder), Err(StoreError::Archived)));
    let listed = library::list(parent.path()).unwrap();
    assert!(listed[0].info.as_ref().unwrap().archived.is_some());
    library::unarchive(&folder).unwrap();
    Project::open(&folder).unwrap();
}

#[test]
fn a_project_with_a_damaged_description_stays_in_the_list() {
    let (parent, project) = project();
    let folder = project.folder().to_owned();
    drop(project);
    fs::create_dir(parent.path().join("Holiday pictures")).unwrap();
    for text in ["", "{}", "{\"kind\": \"something else\", \"format\": 1}"] {
        fs::write(folder.join("rawbyte.json"), text).unwrap();
        let listed = library::list(parent.path()).unwrap();
        assert_eq!(listed.len(), 1, "{text}");
        assert!(listed[0].folder.ends_with("Test"));
        assert!(matches!(listed[0].info, Err(StoreError::NotAProject(_))));
    }
}

#[test]
fn a_deleted_project_can_be_brought_back() {
    let (parent, mut project) = project();
    let folder = project.folder().to_owned();
    let id = add(&mut project, REQUEST, None);
    assert!(library::delete(&folder).is_err(), "it is open");
    assert!(folder.exists());
    drop(project);

    let deleted = library::delete(&folder).unwrap();
    assert!(!folder.exists());
    assert!(library::list(parent.path()).unwrap().is_empty());
    let listed = library::list_deleted(parent.path()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].info.as_ref().unwrap().name, "Test");

    // Another project took the name meanwhile.
    drop(Project::create(parent.path(), "test").unwrap());
    let restored = library::restore_deleted(&deleted).unwrap();
    assert_ne!(restored, folder);
    let project = Project::open(&restored).unwrap();
    assert_eq!(
        raw(&project.reader().unwrap(), id, Side::Request).unwrap(),
        REQUEST
    );
}

#[test]
fn only_a_person_deletes_for_good_and_only_from_the_deleted_folder() {
    let (_parent, project) = project();
    let folder = project.folder().to_owned();
    drop(project);
    assert!(matches!(
        library::delete_forever(&folder, USER),
        Err(StoreError::NotAProject(_))
    ));
    let deleted = library::delete(&folder).unwrap();
    let agent = Actor::Agent { run: RunId::new() };
    assert!(matches!(
        library::delete_forever(&deleted, &agent),
        Err(StoreError::PersonOnly)
    ));
    assert!(deleted.exists());
    library::delete_forever(&deleted, USER).unwrap();
    assert!(!deleted.exists());
}

#[test]
fn deleting_does_not_follow_links() {
    let (_parent, project) = project();
    let folder = project.folder().to_owned();
    drop(project);
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("precious"), b"x").unwrap();
    let deleted = library::delete(&folder).unwrap();
    link_folder(outside.path(), &deleted.join("bodies").join("aa"));
    library::delete_forever(&deleted, USER).unwrap();
    assert!(outside.path().join("precious").exists());
}

#[test]
fn a_project_with_links_is_not_opened() {
    let outside = tempfile::tempdir().unwrap();
    for name in ["bodies", "temporary", "snapshots", "backups"] {
        let (_parent, project) = project();
        let folder = project.folder().to_owned();
        drop(project);
        fs::remove_dir_all(folder.join(name)).unwrap();
        link_folder(outside.path(), &folder.join(name));
        fs::write(outside.path().join("precious"), b"x").unwrap();
        for error in [
            Project::open(&folder).unwrap_err(),
            library::delete(&folder).unwrap_err(),
            library::archive(&folder).unwrap_err(),
        ] {
            assert!(
                matches!(error, StoreError::UnsafeLink(_)),
                "{name}: {error}"
            );
        }
        assert!(outside.path().join("precious").exists());
        fs::remove_dir(folder.join(name))
            .or_else(|_| fs::remove_file(folder.join(name)))
            .unwrap();
    }
    for name in [
        "project.db",
        "project.lock",
        "rawbyte.json",
        "project.db-wal",
    ] {
        let (_parent, project) = project();
        let folder = project.folder().to_owned();
        drop(project);
        let _ = fs::remove_file(folder.join(name));
        link_folder(outside.path(), &folder.join(name));
        assert!(
            matches!(Project::open(&folder), Err(StoreError::UnsafeLink(_))),
            "{name}"
        );
        fs::remove_dir(folder.join(name))
            .or_else(|_| fs::remove_file(folder.join(name)))
            .unwrap();
    }
}

#[test]
fn hostile_databases_are_refused() {
    for change in [
        "CREATE TRIGGER t AFTER INSERT ON exchanges BEGIN DELETE FROM labels; END",
        "DROP TRIGGER activity_is_never_deleted",
        "CREATE VIEW v AS SELECT load_extension('x')",
        "PRAGMA application_id = 5",
        "PRAGMA user_version = 0",
    ] {
        let (_parent, project) = project();
        let folder = project.folder().to_owned();
        project.connection.execute_batch(change).unwrap();
        project.close().unwrap();
        assert!(Project::open(&folder).is_err(), "{change}");
    }
    for content in [
        &b""[..],
        b"not a database, but long enough to look at",
        &[0; 8192],
    ] {
        let (_parent, project) = project();
        let folder = project.folder().to_owned();
        project.close().unwrap();
        fs::write(folder.join("project.db"), content).unwrap();
        assert!(Project::open(&folder).is_err());
    }
    let (_parent, project) = project();
    let folder = project.folder().to_owned();
    project.close().unwrap();
    fs::remove_file(folder.join("project.db")).unwrap();
    assert!(Project::open(&folder).is_err());
    assert!(
        !folder.join("project.db").exists(),
        "a lost database is not replaced"
    );
}

#[test]
fn a_backup_and_a_duplicate_hold_everything() {
    let (parent, mut project) = project();
    let id = add(&mut project, REQUEST, Some(&with_large_body("answer")));
    let first = entry(project.id(), None, "{}");
    project.append_activity(&first).unwrap();
    let reader = project.reader().unwrap();

    let backup = reader.back_up(parent.path()).unwrap();
    let duplicate = reader.duplicate(parent.path(), "Second").unwrap();
    assert!(matches!(
        reader.back_up(&project.folder().join("bodies")),
        Err(StoreError::InvalidName(_))
    ));
    // The original goes on without touching either copy.
    add(&mut project, b"GET /later HTTP/1.1\r\n\r\n", None);
    for (copy, name, is_same) in [(backup, "Test", true), (duplicate, "Second", false)] {
        assert!(copy.unreadable.is_empty());
        let copy = Project::open(&copy.folder).unwrap();
        assert_eq!(copy.name(), name);
        assert_eq!(copy.id() == project.id(), is_same);
        let reader = copy.reader().unwrap();
        assert_eq!(raw(&reader, id, Side::Request).unwrap(), REQUEST);
        assert_eq!(
            raw(&reader, id, Side::Response).unwrap(),
            with_large_body("answer")
        );
        assert_eq!(reader.index_status().unwrap().total, 1);
        assert_eq!(
            reader.activity(project.id(), 0, 10).unwrap(),
            std::slice::from_ref(&first)
        );
        assert!(copy.verify().unwrap().is_healthy());
    }
}

#[test]
fn a_backup_names_bodies_it_could_not_read() {
    let (parent, mut project) = project();
    let small = add(&mut project, REQUEST, None);
    let large = add(&mut project, &with_large_body("x"), None);
    let mut damaged = [
        damage(&project, small, Side::Request),
        damage(&project, large, Side::Request),
    ];
    let reader = project.reader().unwrap();
    let mut unreadable = reader.back_up(parent.path()).unwrap().unreadable;
    unreadable.sort_unstable();
    damaged.sort_unstable();
    assert_eq!(unreadable, damaged);
}

#[test]
fn a_snapshot_is_restored_with_its_bodies_and_the_whole_activity_record() {
    let (_parent, mut project) = project();
    let old = add(&mut project, REQUEST, None);
    let old_large = add(&mut project, &with_large_body("old"), None);
    let first = entry(project.id(), None, "{\"n\":1}");
    project.append_activity(&first).unwrap();
    let snapshot = project.snapshot("before cleanup", USER).unwrap();

    let second = entry(project.id(), Some((1, first.hash)), "{\"n\":2}");
    project.append_activity(&second).unwrap();
    let new = add(&mut project, &with_large_body("new"), None);
    let preview = project
        .preview_cleanup(&crate::CleanupRule::KeepNewest(0))
        .unwrap();
    let result = project.run_cleanup(&preview, "x", USER).unwrap();
    assert_eq!(
        (result.removed, result.bodies.bodies),
        (3, 2),
        "the snapshot keeps the file and has its own small body"
    );

    let reader = project.reader().unwrap();
    assert_eq!(reader.snapshots().unwrap(), std::slice::from_ref(&snapshot));
    let folder = project.folder().to_owned();
    assert!(matches!(
        project.restore_snapshot(snapshot.id, USER),
        Err(StoreError::Busy)
    ));
    drop(reader);

    let project = Project::open(&folder).unwrap();
    let mut project = project.restore_snapshot(snapshot.id, USER).unwrap();
    let reader = project.reader().unwrap();
    assert_eq!(raw(&reader, old, Side::Request).unwrap(), REQUEST);
    assert_eq!(
        raw(&reader, old_large, Side::Request).unwrap(),
        with_large_body("old")
    );
    assert!(reader.exchange(new).is_err());
    assert_eq!(
        reader.activity(project.id(), 0, 10).unwrap(),
        [first, second]
    );
    assert_eq!(
        reader.snapshots().unwrap().len(),
        2,
        "the state before is kept"
    );
    assert!(project.verify().unwrap().is_healthy());

    for snapshot in reader.snapshots().unwrap() {
        project.remove_snapshot(snapshot.id).unwrap();
    }
    assert!(project.remove_snapshot(snapshot.id).is_err());
    assert_eq!(fs::read_dir(folder.join("snapshots")).unwrap().count(), 0);
}

#[test]
fn snapshots_during_live_capture_are_consistent() {
    let (_parent, mut project) = project();
    let reader = project.reader().unwrap();
    let snapshots = std::thread::spawn(move || {
        (0..6)
            .map(|_| reader.snapshot("live", USER).unwrap().id)
            .collect::<Vec<_>>()
    });
    let mut count = 0;
    while !snapshots.is_finished() || count < 50 {
        count += 1;
        let request = format!("POST /{count} HTTP/1.1\r\n\r\nbody {count}");
        add(
            &mut project,
            request.as_bytes(),
            Some(b"HTTP/1.1 200 OK\r\n\r\n"),
        );
    }
    let ids = snapshots.join().unwrap();
    let opened = project.open_snapshots().unwrap();
    assert_eq!(opened.len(), ids.len());
    for snapshot in &opened {
        assert!(
            crate::database::check_integrity(snapshot)
                .unwrap()
                .is_empty()
        );
        let halves: i64 = snapshot
            .query_row(
                "SELECT count(*) FROM exchanges e WHERE
                 (SELECT count(*) FROM messages WHERE exchange = e.seq) <> 2",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(halves, 0, "a snapshot holds half an exchange");
    }
    drop(opened);
    // Reading snapshots must not leave files beside them.
    for name in SystemDisk
        .list(&project.folder().join("snapshots"))
        .unwrap()
    {
        let name = std::path::PathBuf::from(name);
        let kind = name.extension().unwrap();
        assert!(kind == "db" || kind == "json", "{}", name.display());
    }
}

#[test]
fn long_and_foreign_paths_work() {
    let parent = tempfile::tempdir().unwrap();
    let mut deep = parent.path().canonicalize().unwrap();
    while deep.as_os_str().len() < 400 {
        deep.push("проект-プロジェクト-long-folder-name");
        fs::create_dir(&deep).unwrap();
    }
    let mut project = Project::create(&deep, "CON").unwrap();
    let id = add(&mut project, REQUEST, None);
    let snapshot = project.snapshot("x", USER).unwrap();
    let project = project.restore_snapshot(snapshot.id, USER).unwrap();
    let folder = project.folder().to_owned();
    let copy = project.reader().unwrap().back_up(&deep).unwrap();
    drop(project);
    for folder in [folder, copy.folder] {
        let project = Project::open(&folder).unwrap();
        assert_eq!(
            raw(&project.reader().unwrap(), id, Side::Request).unwrap(),
            REQUEST
        );
    }
}

fn set_read_only(path: &Path, is_read_only: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(is_read_only);
    fs::set_permissions(path, permissions).unwrap();
}

#[test]
fn a_read_only_project_is_named_as_such() {
    for name in ["project.db", "project.lock"] {
        let (_parent, project) = project();
        let folder = project.folder().to_owned();
        project.close().unwrap();
        set_read_only(&folder.join(name), true);
        let result = Project::open(&folder);
        set_read_only(&folder.join(name), false);
        // An administrator on Unix may write to read-only files.
        let is_right = match &result {
            Ok(_) => cfg!(unix),
            Err(error) => matches!(error, StoreError::ReadOnly(_)),
        };
        assert!(is_right, "{name}: {result:?}");
        drop(result);
        Project::open(&folder).unwrap();
    }
}

#[test]
fn lost_empty_folders_are_made_again() {
    let (_parent, project) = project();
    let folder = project.folder().to_owned();
    project.close().unwrap();
    for name in ["bodies", "temporary", "snapshots", "backups"] {
        fs::remove_dir_all(folder.join(name)).unwrap();
    }
    let mut project = Project::open(&folder).unwrap();
    add(&mut project, REQUEST, None);
    assert_eq!(
        SystemDisk.kind(&folder.join("backups")).unwrap(),
        Some(Kind::Folder)
    );
}

#[test]
fn a_failed_creation_leaves_no_folder() {
    let parent = tempfile::tempdir().unwrap();
    assert!(Project::create(parent.path(), "bad\nname").is_err());
    for step in 1..8 {
        let disk = FaultyDisk::healthy();
        disk.actions_left.store(step, SeqCst);
        let shared: Arc<dyn Disk> = Arc::new(disk);
        assert!(Project::create_on(parent.path(), "Test", &shared).is_err());
    }
    assert!(library::list(parent.path()).unwrap().is_empty());
}

/// A name that reaches the device before its content would point to an empty file after a power
/// cut, and a name that never reaches it would lose the file.
#[test]
fn content_is_durable_before_its_name() {
    let parent = tempfile::tempdir().unwrap();
    let disk = FaultyDisk::healthy();
    let shared: Arc<dyn Disk> = Arc::new(disk.clone());
    let mut project = Project::create_on(parent.path(), "Test", &shared).unwrap();
    add(&mut project, &with_large_body("a"), None);
    project.rename("Other").unwrap();
    let snapshot = project.snapshot("before", USER).unwrap();
    add(&mut project, &with_large_body("b"), None);
    project.reader().unwrap().back_up(parent.path()).unwrap();
    let project = project.restore_snapshot(snapshot.id, USER).unwrap();
    let folder = project.folder().to_owned();
    drop(project);
    // Some copy programs leave out empty folders, so opening makes them again.
    fs::remove_dir(folder.join("backups")).unwrap();
    drop(Project::open_on(&folder, shared, crate::schema::MIGRATIONS).unwrap());

    let steps = disk.steps.lock().unwrap().clone();
    let is_synced = |range: std::ops::Range<usize>, path: &Path| {
        let folder = path.parent().unwrap();
        steps[range]
            .iter()
            .any(|step| matches!(step, Step::SyncFolder(synced) if synced == folder))
    };
    let backups = Step::CreateFolder(folder.join("backups"));
    assert_eq!(steps.iter().filter(|step| **step == backups).count(), 2);
    let mut renamed = Vec::new();
    for (number, step) in steps.iter().enumerate() {
        match step {
            Step::Rename(from, to) => {
                // A temporary name can be used again, so only steps since its last use count.
                let since = steps[..number]
                    .iter()
                    .rposition(|step| matches!(step, Step::Rename(old, _) if old == from))
                    .unwrap_or(0);
                let is_flushed = steps[since..number].contains(&Step::Flush(from.clone()));
                assert!(is_flushed, "{} has a name too early", to.display());
                // A later flush of the same folder for another reason would come too late.
                let next = steps[number + 1..]
                    .iter()
                    .position(|step| matches!(step, Step::Rename(..) | Step::CreateFolder(_)))
                    .map_or(steps.len(), |next| number + 1 + next);
                assert!(
                    is_synced(number..next, to),
                    "{} may lose its name",
                    to.display()
                );
                renamed.push(to.clone());
            }
            Step::CreateFolder(path) => {
                assert!(
                    is_synced(number..steps.len(), path),
                    "{} may be lost",
                    path.display()
                );
            }
            Step::Flush(_) | Step::SyncFolder(_) => {}
        }
    }
    for name in ["project.db", "rawbyte.json"] {
        assert!(renamed.contains(&folder.join(name)), "{name}");
        // Windows cannot flush a folder, and no database commit follows a new manifest.
        if cfg!(windows) && name == "rawbyte.json" {
            assert!(steps.contains(&Step::Flush(folder.join(name))));
        }
    }
    // The snapshot is changed once more after it was copied.
    let prepared = folder.join("temporary").join("snapshot.db");
    let flushes = steps
        .iter()
        .filter(|step| **step == Step::Flush(prepared.clone()));
    assert_eq!(flushes.count(), 2);
}

#[test]
fn a_commit_waits_for_the_device() {
    let (_parent, project) = project();
    let full = 2;
    let level: i64 = project
        .connection
        .pragma_query_value(None, "synchronous", |row| row.get(0))
        .unwrap();
    assert_eq!(level, full);
}

#[test]
fn statements_cannot_edit_internal_tables() {
    let (_parent, mut project) = project();
    add(&mut project, REQUEST, None);
    project.index_some(1).unwrap();
    for statement in [
        "DELETE FROM search_data",
        "PRAGMA writable_schema = ON; UPDATE sqlite_schema SET sql = sql",
    ] {
        let error = project.connection.execute_batch(statement).unwrap_err();
        assert!(error.to_string().contains("may not be modified"), "{error}");
    }
}

/// A project from someone else could hold a view or trigger that calls a dangerous function.
#[test]
fn a_layout_cannot_call_functions() {
    use rusqlite::functions::FunctionFlags;

    let (_parent, project) = project();
    project
        .connection
        .execute_batch("CREATE VIEW trap AS SELECT act() AS result")
        .unwrap();
    let reader = project.reader().unwrap();
    for connection in [&project.connection, &reader.connection] {
        connection
            .create_scalar_function(c"act", 0, FunctionFlags::SQLITE_UTF8, |_| Ok(1))
            .unwrap();
        let call = |statement| connection.query_row(statement, [], |row| row.get::<_, i64>(0));
        assert_eq!(call("SELECT act()").unwrap(), 1);
        let error = call("SELECT result FROM trap").unwrap_err();
        assert!(error.to_string().contains("unsafe use"), "{error}");
    }
}

#[test]
fn the_limit_for_small_bodies_is_the_one_of_the_layout() {
    let (_parent, mut project) = project();
    let limit = usize::try_from(MAX_SMALL_BODY).unwrap();
    for (size, in_database) in [(limit, 1), (limit + 1, 0)] {
        let request = [b"POST / HTTP/1.1\r\n\r\n".to_vec(), vec![b'x'; size]].concat();
        let id = add(&mut project, &request, None);
        assert_eq!(
            raw(&project.reader().unwrap(), id, Side::Request),
            Some(request)
        );
        let found: i64 = project
            .connection
            .query_row(
                "SELECT count(content) FROM bodies WHERE size = ?1",
                [i64::try_from(size).unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(found, in_database, "{size}");
    }
    for (content, sign) in [("NULL", "="), ("x'00'", ">")] {
        let wrong = format!("UPDATE bodies SET content = {content} WHERE size {sign} {limit}");
        assert!(project.connection.execute_batch(&wrong).is_err(), "{wrong}");
    }
}
