//! Starts the agent lab from the command line.

use std::process::ExitCode;

fn main() -> ExitCode {
    rawbyte_lab_support::running::run("agent", |options| async move {
        rawbyte_lab_agent::start(&options).await
    })
}
