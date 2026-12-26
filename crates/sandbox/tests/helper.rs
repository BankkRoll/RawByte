//! The helper program, built for the escape tests of this crate.

use std::process::ExitCode;

fn main() -> ExitCode {
    rawbyte_sandbox::helper::main()
}
