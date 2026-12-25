//! Child processes, started with argument lists and never through a shell string.

use std::{fmt, process::Command};

/// A task failure with a message meant for a person.
#[derive(Debug)]
pub(crate) struct Failure(String);

impl Failure {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Prints a passed check, or fails with every problem it found.
pub(crate) fn report(check: &str, problems: &[String]) -> Result<(), Failure> {
    if problems.is_empty() {
        println!("ok       {check}");
        return Ok(());
    }
    Err(Failure::new(format!(
        "{check}: {} to fix\n  - {}",
        problems.len(),
        problems.join("\n  - ")
    )))
}

fn command(program: &str) -> Command {
    // COMPAT: npm installs pnpm as a `.cmd` shim, which Windows does not find by bare name.
    if cfg!(windows) && program == "pnpm" {
        Command::new("pnpm.cmd")
    } else {
        Command::new(program)
    }
}

/// Runs a program with the terminal attached and fails on a non-zero exit.
pub(crate) fn run(program: &str, args: &[&str]) -> Result<(), Failure> {
    println!("> {program} {}", args.join(" "));
    let status = command(program)
        .args(args)
        .status()
        .map_err(|error| Failure::new(format!("cannot start {program}: {error}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(Failure::new(format!(
            "{program} {} failed ({status})",
            args.join(" ")
        )))
    }
}

/// Runs a program and returns its standard output.
pub(crate) fn capture(program: &str, args: &[&str]) -> Result<String, Failure> {
    let output = command(program)
        .args(args)
        .output()
        .map_err(|error| Failure::new(format!("cannot start {program}: {error}")))?;
    if !output.status.success() {
        return Err(Failure::new(format!(
            "{program} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| Failure::new(format!("{program} returned text that is not UTF-8")))
}
