//! Development tasks for the Rawbyte repository.
//!
//! CI runs these same tasks, so a green local run means a green CI run.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line tool reports to the terminal"
)]

mod commits;
mod layers;
mod network;
mod process;
mod setup;

use std::process::ExitCode;

use process::{Failure, run};

const HELP: &str = "\
Usage: cargo xtask <task>

  setup            Check tools and install packages
  dev              Run the desktop app with live reload
  test             Run all tests
  lint             Run formatting, lint, type and structure checks
  audit            Check dependencies for advisories, licenses and sources
  build            Build the release app
  commits <range>  Check commit subjects and sign-off, such as origin/main..HEAD";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["setup"] => setup::setup(),
        ["dev"] => run("pnpm", &["--filter", "@rawbyte/desktop", "tauri", "dev"]),
        ["test"] => test(),
        ["lint"] => lint(),
        ["audit"] => audit(),
        ["build"] => run("pnpm", &["--filter", "@rawbyte/desktop", "tauri", "build"]),
        ["commits", range] => commits::check_range(range),
        [] | ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(Failure::new(format!(
            "unknown task: {}\n\n{HELP}",
            other.join(" ")
        ))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("error: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn test() -> Result<(), Failure> {
    run("cargo", &["test", "--workspace", "--locked"])?;
    run("pnpm", &["-r", "--if-present", "test"])
}

fn lint() -> Result<(), Failure> {
    run("cargo", &["fmt", "--all", "--check"])?;
    run(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    layers::check()?;
    network::check()?;
    run("pnpm", &["format:check"])?;
    run("pnpm", &["-r", "--if-present", "typecheck"])?;
    run("pnpm", &["-r", "--if-present", "lint"])
}

fn audit() -> Result<(), Failure> {
    run("cargo", &["deny", "--locked", "check"])?;
    run("pnpm", &["audit", "--audit-level", "moderate"])?;
    run("pnpm", &["licenses:check"])
}
