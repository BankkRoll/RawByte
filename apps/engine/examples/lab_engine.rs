//! The engine for tests: the real one, with a keychain in memory and authorities from files.
//!
//! ```text
//! lab_engine [<certificate in DER form>...]
//! ```
//!
//! It trusts only the certificates in these files, and leaves nothing in the keychain of the person
//! who runs the tests. It is no part of the installed program.

use std::{env, process::ExitCode, sync::Arc};

use rawbyte_client::Trust;
use rawbyte_engine::{Surroundings, run_in};
use rawbyte_keychain::MemoryKeychain;

#[tokio::main]
async fn main() -> ExitCode {
    let files: Result<Vec<_>, _> = env::args_os().skip(1).map(std::fs::read).collect();
    let Ok(files) = files else {
        return ExitCode::FAILURE;
    };
    let Ok(trust) = Trust::only(files.iter().map(Vec::as_slice)) else {
        return ExitCode::FAILURE;
    };
    let surroundings = Surroundings {
        keychain: Arc::new(MemoryKeychain::new()),
        authorities: Some(trust),
    };
    if run_in(surroundings, tokio::io::stdin(), tokio::io::stdout()).await {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
