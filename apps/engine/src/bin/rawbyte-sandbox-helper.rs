//! The small program that the sandbox needs beside the engine.
//!
//! It is part of this package, so that no build of the engine can be without it.

use std::process::ExitCode;

fn main() -> ExitCode {
    rawbyte_sandbox::helper::main()
}
