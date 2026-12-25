//! Runs the outside scanners with the settings that CI uses.
//!
//! The settings are given here in full, because a scanner that picks up a file from the
//! repository could be switched off by the change it is meant to check.

use std::{fs, path::Path};

use crate::process::{Failure, capture, run};

const SECRET_RULES: &str = ".github/gitleaks.toml";
const SECRET_EXCEPTIONS: &str = ".gitleaksignore";
const INVENTORY: &str = "target/sbom";

/// Checks dependencies: advisories, licenses, sources and banned packages.
pub(crate) fn audit() -> Result<(), Failure> {
    run("cargo", &["deny", "--locked", "--all-features", "check"])?;
    run("pnpm", &["audit", "--audit-level", "moderate"])?;
    run("pnpm", &["licenses:check"])
}

/// Searches every commit for secrets, not only the current files.
pub(crate) fn secrets() -> Result<(), Failure> {
    let shallow = capture("git", &["rev-parse", "--is-shallow-repository"])?;
    if shallow.trim() != "false" {
        return Err(Failure::new(
            "this copy lacks the older commits; run `git fetch --unshallow` first",
        ));
    }
    if Path::new(SECRET_EXCEPTIONS).exists() {
        return Err(Failure::new(format!(
            "remove {SECRET_EXCEPTIONS}; reviewed exceptions belong in {SECRET_RULES}"
        )));
    }
    // Without other options, gitleaks reads the full history of every branch.
    run(
        "gitleaks",
        &[
            "git",
            "--config",
            SECRET_RULES,
            "--ignore-gitleaks-allow",
            "--redact",
            "--no-banner",
            ".",
        ],
    )
}

/// Lints the workflows for mistakes, injection and excess permissions.
pub(crate) fn workflows() -> Result<(), Failure> {
    run("actionlint", &["-color"])?;
    let mut args = vec![
        "--no-config",
        "--no-ignores",
        "--strict-collection",
        "--pedantic",
    ];
    // The online checks look up action versions, which needs a GitHub token.
    if std::env::var_os("GH_TOKEN").is_none() {
        args.push("--offline");
    }
    args.push(".github");
    run("zizmor", &args)
}

/// Writes the bill of materials for Rust and npm, from both lockfiles.
pub(crate) fn inventory() -> Result<(), Failure> {
    fs::create_dir_all(INVENTORY)
        .map_err(|error| Failure::new(format!("cannot create {INVENTORY}: {error}")))?;
    run(
        "syft",
        &[
            "scan",
            "dir:.",
            "--source-name",
            "rawbyte",
            "--exclude",
            "./target",
            "--exclude",
            "**/node_modules",
            "--exclude",
            "./.github",
            "--output",
            &format!("cyclonedx-json={INVENTORY}/rawbyte.cdx.json"),
            "--output",
            &format!("spdx-json={INVENTORY}/rawbyte.spdx.json"),
        ],
    )
}
