//! The engine process.
//!
//! The desktop app starts it. Everything it needs arrives over standard input, because arguments
//! are visible to every program of the user.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::{env, future::Future, io::Write, path::Path, process::ExitCode, time::Duration};

use rawbyte_engine::Ended;

/// How long work that ignores the end may delay the exit.
const LAST_WAIT: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    match arguments.as_slice() {
        [] => serve(),
        [only] if only == "--version" => {
            say(concat!("rawbyte-engine ", env!("CARGO_PKG_VERSION"), "\n"))
        }
        [option, data] if option == "--quit" && Path::new(data).is_absolute() => {
            let ended = block_on(rawbyte_engine::end(Path::new(data))).unwrap_or(Ended::Unclear);
            let _ = say(&format!("{ended}\n"));
            code(ended)
        }
        _ => {
            // The exit code says the same when nobody reads the text.
            let _ = say(
                "The desktop app starts this program. Its options are --version and --quit \
                 with the full path of the engine's data folder.\n",
            );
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

/// IMPORTANT: the installer decides by these numbers, so they never change their meaning.
fn code(ended: Ended) -> ExitCode {
    ExitCode::from(match ended {
        Ended::NoneRuns => 0,
        Ended::InUse => 1,
        Ended::TimedOut => 3,
        Ended::Working => 4,
        Ended::Unclear => 5,
    })
}

fn serve() -> ExitCode {
    match block_on(rawbyte_engine::run(tokio::io::stdin(), tokio::io::stdout())) {
        Some(true) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn block_on<T>(work: impl Future<Output = T>) -> Option<T> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .ok()?;
    let result = runtime.block_on(work);
    runtime.shutdown_timeout(LAST_WAIT);
    Some(result)
}
