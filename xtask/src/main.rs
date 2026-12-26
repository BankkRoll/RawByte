//! Development tasks for the Rawbyte repository.
//!
//! CI runs these same tasks, so a green local run means a green CI run.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line tool reports to the terminal"
)]

mod commits;
mod configuration;
mod layers;
mod network;
mod process;
mod repository;
mod scans;
mod setup;
mod unsafe_code;
mod workflows;

use std::process::ExitCode;

use process::{Failure, capture, run};

const HELP: &str = "\
Usage: cargo xtask <task>

  setup            Check tools and install packages
  dev              Run the desktop app with live reload
  test             Run all tests
  test rust        Run only the Rust tests
  test interface   Run only the interface tests
  lint             Run formatting, lint, type and structure checks
  style            Run the parts of lint that build no Rust code
  clippy           Run only the Rust lints
  rules            Run only the quick structure checks from lint
  build            Build the release app
  commits <range>  Check commit messages, such as origin/main..HEAD
  commits --message <file>
                   Check one message, for the commit hook

Security scans, which need the tools that `setup` lists:

  audit            Check dependencies for advisories, licenses and sources
  secrets          Search the whole Git history for secrets
  workflows        Check the workflows for injection and excess permissions
  unsafe-report    Count unsafe code in each dependency
  sbom             Write the bill of materials to target/sbom";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = enter_root().and_then(|()| start(&args));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("error: {failure}");
            ExitCode::FAILURE
        }
    }
}

/// Every task uses paths from the repository root, wherever it was started.
fn enter_root() -> Result<(), Failure> {
    let root = capture("git", &["rev-parse", "--show-toplevel"])?;
    std::env::set_current_dir(root.trim_end_matches(['\r', '\n']))
        .map_err(|error| Failure::new(format!("cannot open the repository root: {error}")))
}

fn start(args: &[&str]) -> Result<(), Failure> {
    match args {
        ["setup"] => setup::setup(),
        ["dev"] => develop(),
        ["test"] => test_rust().and_then(|()| test_interface()),
        ["test", "rust"] => test_rust(),
        ["test", "interface"] => test_interface(),
        ["lint"] => style().and_then(|()| lint_rust()),
        ["style"] => style(),
        ["clippy"] => lint_rust(),
        ["rules"] => rules(),
        ["build"] => run("pnpm", &["--filter", "@rawbyte/desktop", "bundle"]),
        ["commits", "--message", file] => commits::check_file(file),
        ["commits", range] => commits::check_range(range),
        ["audit"] => scans::audit(),
        ["secrets"] => scans::secrets(),
        ["workflows"] => scans::workflows(),
        ["unsafe-report"] => unsafe_code::print_report(),
        ["sbom"] => scans::inventory(),
        [] | ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(Failure::new(format!(
            "unknown task: {}\n\n{HELP}",
            other.join(" ")
        ))),
    }
}

/// Builds the interface, because the desktop crate embeds it when it is compiled.
fn build_interface() -> Result<(), Failure> {
    run("pnpm", &["-r", "--if-present", "build"])
}

/// The app looks for the engine, and the engine for its helper, only in its own folder.
fn develop() -> Result<(), Failure> {
    run("cargo", &["build", "--package", "rawbyte-engine", "--bins"])?;
    run("pnpm", &["--filter", "@rawbyte/desktop", "tauri", "dev"])
}

fn test_rust() -> Result<(), Failure> {
    build_interface()?;
    run(
        "cargo",
        &["test", "--workspace", "--locked", "--no-fail-fast"],
    )
}

fn test_interface() -> Result<(), Failure> {
    run("pnpm", &["-r", "--if-present", "test"])
}

fn style() -> Result<(), Failure> {
    run("cargo", &["fmt", "--all", "--check"])?;
    rules()?;
    run("pnpm", &["format:check"])?;
    run("pnpm", &["-r", "--if-present", "typecheck"])?;
    run("pnpm", &["-r", "--if-present", "lint"])
}

fn lint_rust() -> Result<(), Failure> {
    build_interface()?;
    run(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    )
}

/// Checks what no ordinary linter knows about this repository. Needs no build.
fn rules() -> Result<(), Failure> {
    layers::check()?;
    configuration::check()?;
    network::check()?;
    repository::check()?;
    workflows::check()
}
