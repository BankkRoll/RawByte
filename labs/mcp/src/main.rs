//! Runs the MCP lab on standard input and output.
//!
//! Standard output carries protocol messages only, so this program prints no ready line. The
//! address and port options do nothing here.

use std::process::ExitCode;

use rawbyte_lab_mcp::serve;
use rawbyte_lab_support::{LabError, running};
use tokio::io::{BufReader, stdin, stdout};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            running::say(&format!("error: {error}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), LabError> {
    let Some(options) = running::parse("mcp")? else {
        return Ok(());
    };
    let runtime = tokio::runtime::Runtime::new().map_err(LabError::setup)?;
    let result = runtime.block_on(async {
        let session = serve(BufReader::new(stdin()), stdout(), options.mode);
        match options.exit_after {
            Some(time) => tokio::time::timeout(time, session).await.unwrap_or(Ok(())),
            None => session.await,
        }
    });
    // A read from standard input cannot be interrupted, so the runtime must not wait for it.
    runtime.shutdown_background();
    result.map_err(LabError::setup)
}
