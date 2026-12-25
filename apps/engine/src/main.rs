//! The engine process.
//!
//! The desktop app starts it. Everything it needs arrives over standard input, because arguments
//! are visible to every program of the user.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::{env, io::Write, process::ExitCode, time::Duration};

/// How long work that ignores the end may delay the exit.
const LAST_WAIT: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    match arguments.as_slice() {
        [] => run(),
        [only] if only == "--version" => {
            say(concat!("rawbyte-engine ", env!("CARGO_PKG_VERSION"), "\n"))
        }
        _ => {
            // The exit code says the same when nobody reads the text.
            let _ = say("The desktop app starts this program. Its only option is --version.\n");
            ExitCode::from(2)
        }
    }
}

fn say(text: &str) -> ExitCode {
    match std::io::stdout().write_all(text.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn run() -> ExitCode {
    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    else {
        return ExitCode::FAILURE;
    };
    let started = runtime.block_on(rawbyte_engine::run(tokio::io::stdin(), tokio::io::stdout()));
    runtime.shutdown_timeout(LAST_WAIT);
    if started {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
