//! Attempts that exist only on Linux.

use std::{
    fs,
    os::{
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixListener},
    },
    process::Command,
};

use rawbyte_sandbox::{Limits, Outcome, Program, Task};

use crate::support::{
    Place, assert_refused, assert_worked, assert_works_outside, helper_path, probe_path, small,
    stdout, text,
};

#[tokio::test]
async fn calls_that_reach_deep_into_the_kernel_are_refused() {
    let place = Place::new().await;
    for call in ["user-namespace", "trace", "memory-file", "io-uring"] {
        assert_works_outside(&["system-call", call]);
        assert_refused(&place.attempt(&["system-call", call]).await);
    }
    // These need more than the person has, or a virtual machine, so they have no control.
    for call in ["vsock", "raw-socket"] {
        assert_refused(&place.attempt(&["system-call", call]).await);
    }
}

#[tokio::test]
async fn local_services_are_out_of_reach() {
    let place = Place::new().await;
    let path = place.outside.path().join("service");
    let _service = UnixListener::bind(&path).unwrap();
    assert_works_outside(&["local-socket", &text(&path)]);
    assert_refused(&place.attempt(&["local-socket", &text(&path)]).await);

    let name = format!("rawbyte-test-{}", std::process::id());
    let address = SocketAddr::from_abstract_name(&name).unwrap();
    let _hidden = UnixListener::bind_addr(&address).unwrap();
    assert_works_outside(&["abstract-socket", &name]);
    assert_refused(&place.attempt(&["abstract-socket", &name]).await);
}

#[tokio::test]
async fn the_program_has_no_rights() {
    let place = Place::new().await;
    let finished = place.attempt(&["rights"]).await;
    assert_worked(&finished);
    let facts = stdout(&finished);
    let fact = |name: &str| {
        facts
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
            .unwrap()
            .trim()
            .to_owned()
    };
    for set in ["CapInh", "CapPrm", "CapEff", "CapBnd", "CapAmb"] {
        assert_eq!(fact(set), "0000000000000000", "{set}");
    }
    assert_eq!(fact("NoNewPrivs"), "1");
    // Mode 2 is a filter.
    assert_eq!(fact("Seccomp"), "2");
}

#[tokio::test]
async fn the_first_process_of_the_namespace_is_closed() {
    let place = Place::new().await;
    for file in ["environ", "maps", "root/etc/passwd"] {
        assert_works_outside(&["read", &format!("/proc/self/{file}")]);
        assert_refused(&place.attempt(&["read", &format!("/proc/1/{file}")]).await);
    }
    // Before Landlock could refuse signals, in Linux 6.12, the kernel accepts this one and drops it.
    // The first process reports how the program ended, so any code of the program proves that it
    // is still there.
    let finished = place.attempt(&["end-process", "1"]).await;
    assert!(
        matches!(finished.outcome, Outcome::Exited { code: 60 | 61 }),
        "{:?}",
        finished.outcome
    );
}

/// The engine must not follow a link that it finds in the working folder.
#[tokio::test]
async fn links_that_a_program_leaves_stay_behind() {
    let place = Place::new().await;
    let secret = place.marker("secret");
    let finished = place.attempt(&["symbolic-link", &secret, "stolen"]).await;
    assert_worked(&finished);
    assert!(finished.file("stolen", 100).is_err());
}

#[tokio::test]
async fn system_folders_cannot_be_changed() {
    let place = Place::new().await;
    for path in [
        "/planted",
        "/usr/planted",
        "/etc/planted",
        "/proc/self/oom_score_adj",
        "/run/x",
    ] {
        assert_refused(&place.attempt(&["write", path]).await);
    }
    // Other devices do not exist, and names of private folders neither.
    for path in [
        "/dev/sda", "/dev/mem", "/dev/tty", "/sys", "/home", "/root", "/var",
    ] {
        assert_refused(&place.attempt(&["list", path]).await);
        assert_refused(&place.attempt(&["read", path]).await);
    }
}

/// An engine whose files a careless start would hand to every program.
#[test]
fn open_files_of_the_engine_do_not_arrive() {
    let folder = tempfile::tempdir().unwrap();
    let marker = folder.path().join("open");
    fs::write(&marker, "private").unwrap();
    // The shell drops variables with a hyphen in their name, which are how Cargo names programs.
    let programs = [("probe", probe_path()), ("test-helper", helper_path())]
        .map(|(name, path)| format!("CARGO_BIN_EXE_rawbyte-sandbox-{name}={}", text(&path)));
    let output = Command::new("sh")
        .args(["-c", "exec 9<\"$0\"; exec env \"$@\""])
        .arg(&marker)
        .args(programs)
        .arg(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "--ignored",
            "--nocapture",
            "linux::attempts_on_an_open_file",
        ])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(said.contains("open file refused"), "{output:?}");
}

#[tokio::test]
#[ignore = "started by the test above, with an open file"]
async fn attempts_on_an_open_file() {
    if fs::read_link("/proc/self/fd/9").is_err() {
        return;
    }
    assert_works_outside(&["read-open-file", "9"]);
    let place = Place::new().await;
    for number in 3..32 {
        assert_refused(
            &place
                .attempt(&["read-open-file", &number.to_string()])
                .await,
        );
    }
    println!("open file refused");
}

/// A normal program with shared libraries, and a shell that starts others.
#[tokio::test]
async fn programs_of_the_system_run_where_they_are() {
    let place = Place::new().await;
    let limits = Limits {
        processes: 4,
        ..small()
    };
    let task = Task::new(Program::installed("/usr/bin/env"))
        .argument("sh")
        .argument("-c")
        .argument("ls / | sort | tr '\\n' ' '; echo done > report; cat report")
        .limits(limits);
    let finished = place.run(task).await;
    assert_eq!(
        finished.outcome,
        Outcome::Exited { code: 0 },
        "{finished:?}"
    );
    let output = stdout(&finished);
    assert!(output.ends_with("done\n"), "{output}");
    assert!(
        !output.contains("home") && !output.contains("mnt"),
        "{output}"
    );
    assert_eq!(finished.file("report", 10).unwrap(), b"done\n");
}

#[tokio::test]
async fn data_in_a_deleted_file_cannot_exceed_the_folder() {
    let place = Place::new().await;
    let limits = Limits {
        file_bytes: 64 << 20,
        written_bytes: 400 << 20,
        ..small()
    };
    let task = Task::new(Program::copied(probe_path()))
        .argument("payload")
        .argument("deleted-file")
        .limits(limits);
    let finished = place.run(task).await;
    // 32 MiB do not fit into the 16 MiB of the folder.
    assert_refused(&finished);
}
