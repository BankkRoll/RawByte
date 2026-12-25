//! Keeps the list of files that may touch sockets or resolve names.
//!
//! Clippy bans those types everywhere, but any file could switch the lint off for itself. This
//! check fails when a file outside the reviewed list does so.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::process::Failure;

/// Reviewed exceptions: file and reason. A change here needs two approvals.
const ALLOWED: &[(&str, &str)] = &[
    (
        "crates/gate/src/connect.rs",
        "the gate opens every outgoing connection",
    ),
    (
        "crates/gate/tests/connections.rs",
        "the tests run loopback servers to see what really arrives",
    ),
];

const LINTS: &[&str] = &["disallowed_types", "disallowed_methods"];
const ROOTS: &[&str] = &["apps", "crates", "packs", "xtask"];

pub(crate) fn check() -> Result<(), Failure> {
    let mut files = Vec::new();
    for root in ROOTS {
        collect(Path::new(root), &mut files)
            .map_err(|error| Failure::new(format!("cannot read {root}: {error}")))?;
    }
    let mut problems = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file)
            .map_err(|error| Failure::new(format!("cannot read {}: {error}", file.display())))?;
        let name = file.to_string_lossy().replace('\\', "/");
        problems.extend(find_problem(&name, &text));
    }
    if problems.is_empty() {
        println!("ok       network access");
        Ok(())
    } else {
        Err(Failure::new(format!(
            "network rules are broken:\n  - {}",
            problems.join("\n  - ")
        )))
    }
}

fn collect(folder: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        if entry.file_type()?.is_dir() {
            if name != "node_modules" && name != "target" {
                collect(&path, files)?;
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    Ok(())
}

fn find_problem(name: &str, text: &str) -> Option<String> {
    let reviewed = ALLOWED.iter().any(|(file, _)| *file == name);
    if reviewed || name == "xtask/src/network.rs" {
        return None;
    }
    LINTS
        .iter()
        .find(|lint| text.contains(&format!("clippy::{lint}")))
        .map(|lint| format!("{name} changes clippy::{lint} without being a reviewed exception"))
}

#[cfg(test)]
mod tests {
    use super::find_problem;

    const BYPASS: &str = "#![allow(clippy::disallowed_types)]\nuse std::net::TcpStream;";

    #[test]
    fn rejects_a_file_that_switches_the_ban_off() {
        assert!(find_problem("crates/store/src/lib.rs", BYPASS).is_some());
        assert!(find_problem("crates/gate/src/scope.rs", BYPASS).is_some());
    }

    #[test]
    fn accepts_reviewed_and_ordinary_files() {
        assert!(find_problem("crates/gate/src/connect.rs", BYPASS).is_none());
        assert!(find_problem("crates/store/src/lib.rs", "fn main() {}").is_none());
    }
}
