//! Files outside the private folder, and links in both directions.

use std::fs;

use rawbyte_sandbox::{FileError, PathError, Program, Task, Word};

use crate::support::{
    Place, assert_refused, assert_worked, assert_works_outside, probe_path, small, text,
};

#[tokio::test]
async fn files_of_the_person_are_out_of_reach() {
    let place = Place::new().await;
    let marker = place.marker("private.txt");
    let folder = text(place.outside.path());
    let new = text(&place.outside.path().join("new.txt"));
    for words in [["read", marker.as_str()], ["list", folder.as_str()]] {
        assert_works_outside(&words);
        assert_refused(&place.attempt(&words).await);
    }
    assert_works_outside(&["write", &new]);
    fs::remove_file(&new).unwrap();
    assert_refused(&place.attempt(&["write", &new]).await);
    assert!(!fs::exists(&new).unwrap());
    assert_refused(&place.attempt(&["write", &marker]).await);
    assert_eq!(fs::read_to_string(&marker).unwrap(), "marker private.txt");
}

#[tokio::test]
async fn the_folders_of_other_runs_are_out_of_reach() {
    let place = Place::new().await;
    let first = place.attempt(&["write", "report"]).await;
    assert_worked(&first);
    let folder = place
        .leftovers()
        .into_iter()
        .find(|path| path.is_dir())
        .unwrap();
    let report = text(&folder.join("work").join("report"));
    assert_works_outside(&["read", &report]);
    assert_refused(&place.attempt(&["read", &report]).await);
    assert_refused(
        &place
            .attempt(&["list", &text(&place.runs.path().join("runs"))])
            .await,
    );
    drop(first);
}

#[tokio::test]
async fn the_program_and_its_inputs_cannot_be_changed() {
    let place = Place::new().await;
    place.marker("list");
    let task = |words: [Word; 2]| {
        let [verb, path] = words;
        Task::new(Program::copied(probe_path()))
            .input("list", place.outside.path(), "list")
            .argument(verb)
            .argument(path)
            .limits(small())
    };
    assert_worked(
        &place
            .run(task([Word::text("read"), Word::input("list")]))
            .await,
    );
    assert_refused(
        &place
            .run(task([Word::text("write"), Word::input("list")]))
            .await,
    );
    let program = Word::working_folder().then("/../program/planted");
    assert_refused(&place.run(task([Word::text("write"), program])).await);
}

#[tokio::test]
async fn a_program_cannot_run_what_it_wrote() {
    let place = Place::new().await;
    let limits = rawbyte_sandbox::Limits {
        // More than one does not start on macOS, where the profile refuses the copy as well.
        processes: if cfg!(target_os = "macos") { 1 } else { 3 },
        // Room for the copy. A program built for tests is large.
        file_bytes: 64 << 20,
        disk_bytes: 128 << 20,
        written_bytes: 256 << 20,
        ..small()
    };
    // Without this the refusal below could come from the limit for processes.
    let own = if cfg!(windows) {
        "../program/"
    } else {
        "/program/"
    };
    let name = probe_path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let program = Word::working_folder().then(if cfg!(windows) {
        format!("/{own}{name}")
    } else {
        String::new()
    });
    if cfg!(windows) {
        let task = Task::new(Program::copied(probe_path()))
            .argument("run")
            .argument(program);
        assert_worked(&place.run(task.limits(limits)).await);
    }
    let task = Task::new(Program::copied(probe_path()))
        .argument("run-a-copy")
        .limits(limits);
    assert_refused(&place.run(task).await);
}

/// The program leaves a second name for a private file and hopes that the engine reads it.
#[tokio::test]
async fn the_engine_does_not_follow_names_that_a_program_left() {
    let place = Place::new().await;
    let secret = place.marker("secret");
    assert_works_outside(&[
        "hard-link",
        &secret,
        &text(&place.outside.path().join("second")),
    ]);
    assert_refused(&place.attempt(&["hard-link", &secret, "stolen"]).await);

    // Even with such a name in place, reading is refused.
    let finished = place.attempt(&["write", "report"]).await;
    let folder = place
        .leftovers()
        .into_iter()
        .find(|path| path.is_dir())
        .unwrap();
    fs::hard_link(&secret, folder.join("work/stolen")).unwrap();
    assert!(matches!(
        finished.file("stolen", 100),
        Err(FileError::Path(PathError::SecondName))
    ));
    assert!(matches!(
        finished.file("../program", 100),
        Err(FileError::Path(PathError::Outside))
    ));
}
