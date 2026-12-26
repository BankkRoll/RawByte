//! Reads one file of another tool from standard input and writes its messages to standard output.
//!
//! The engine starts it in the sandbox for each import.

use std::{env, io, process::ExitCode};

fn main() -> ExitCode {
    let mut arguments = env::args().skip(1);
    let (Some(format), None) = (arguments.next(), arguments.next()) else {
        return ExitCode::from(2);
    };
    let output = io::BufWriter::new(io::stdout().lock());
    match rawbyte_import::work(&format, io::stdin().lock(), output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
