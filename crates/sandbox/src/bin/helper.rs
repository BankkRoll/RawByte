//! The small program that Rawbyte's sandbox needs next to the engine.

use std::process::ExitCode;

fn main() -> ExitCode {
    rawbyte_sandbox::helper::main()
}
