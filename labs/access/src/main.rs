//! Starts the access lab from the command line.

use std::process::ExitCode;

fn main() -> ExitCode {
    rawbyte_lab_support::running::run("access", |options| async move {
        rawbyte_lab_access::start(&options).await
    })
}
