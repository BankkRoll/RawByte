//! Starts the protocol lab from the command line.

use std::process::ExitCode;

fn main() -> ExitCode {
    rawbyte_lab_support::running::run("protocols", |options| async move {
        rawbyte_lab_protocols::start(&options).await
    })
}
