use std::{fs, path::Path};

use rawbyte_core::{Actor, id::RunId};

use super::{USER, add, capture::entry, contents, project, raw};
use crate::{
    Project, Side, StoreError,
    disk::{Disk, Kind, SystemDisk},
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
    let id = add(
        &mut project,
        REQUEST,
        Some(b"HTTP/1.1 200 OK\r\n\r\nanswer"),
    );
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
    let id = add(&mut project, REQUEST, None);
    let reader = project.reader().unwrap();
    let hash = reader
        .message(id, Side::Request)
        .unwrap()
        .unwrap()
        .body
        .unwrap()
        .hash;
    fs::write(project.bodies().layout().body(&hash), b"junk").unwrap();
    assert_eq!(reader.back_up(parent.path()).unwrap().unreadable, [hash]);
}

#[test]
fn a_snapshot_is_restored_with_its_bodies_and_the_whole_activity_record() {
    let (_parent, mut project) = project();
    let old = add(&mut project, REQUEST, None);
    let first = entry(project.id(), None, "{\"n\":1}");
    project.append_activity(&first).unwrap();
    let snapshot = project.snapshot("before cleanup", USER).unwrap();

    let second = entry(project.id(), Some((1, first.hash)), "{\"n\":2}");
    project.append_activity(&second).unwrap();
    let new = add(&mut project, b"POST /new HTTP/1.1\r\n\r\nnew body", None);
    let preview = project
        .preview_cleanup(&crate::CleanupRule::KeepNewest(0))
        .unwrap();
    let result = project.run_cleanup(&preview, "x", USER).unwrap();
    assert_eq!((result.removed, result.bodies.files), (2, 1));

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
        let disk = crate::disk::faults::FaultyDisk::healthy();
        disk.actions_left
            .store(step, std::sync::atomic::Ordering::SeqCst);
        let shared: std::sync::Arc<dyn Disk> = std::sync::Arc::new(disk);
        assert!(Project::create_on(parent.path(), "Test", &shared).is_err());
    }
    assert!(library::list(parent.path()).unwrap().is_empty());
}
