//! Runs one outside program in the strongest isolation that the system offers, or does not run it.
//!
//! The program gets copies of itself and of the named inputs, one private folder, a short fixed
//! environment and nothing else. It has no network. If the caller gives an [`Exit`], a small
//! forwarder inside the sandbox passes connections to that exit and to nothing else.
//!
//! There is no setting that turns a part of the isolation off. A part that cannot be set up is a
//! [`StartError::Isolation`], and nothing runs. Limits are enforced from outside, and when one is
//! reached the whole process tree ends.
//!
//! ```no_run
//! # async fn example() -> Result<(), rawbyte_sandbox::StartError> {
//! use rawbyte_sandbox::{Program, Sandbox, Setup, Task, Word};
//!
//! let sandbox = Sandbox::open(Setup {
//!     folder: "/home/me/.local/share/rawbyte/runs".into(),
//!     helper: "/usr/lib/rawbyte/rawbyte-sandbox-helper".into(),
//! })
//! .await?;
//! let task = Task::new(Program::copied("/opt/tools/scanner"))
//!     .input("targets.txt", "/home/me/project", "targets.txt")
//!     .argument("--list")
//!     .argument(Word::input("targets.txt"));
//! let finished = sandbox.start(task).await?.wait().await;
//! println!("{:?}", finished.outcome);
//! # Ok(())
//! # }
//! ```
//!
//! # Modules
//!
//! - `task`, `limits`: what to run and how much it may use
//! - `path`, `folder`: opening files without being led elsewhere, and the private folder
//! - `exit`: the one way out
//! - `run`, `output`: supervision, and reading output with limits
//! - `report`: results, refusals, and what the isolation covers here
//! - `system`: one folder for each operating system
//! - [`helper`]: what the small program next to the engine does

mod exit;
mod folder;
pub mod helper;
mod limits;
mod output;
mod path;
mod report;
mod run;
mod sandbox;
mod system;
mod task;

pub use exit::{Credential, Exit, Stream, Way};
pub use folder::{FileError, Files};
pub use limits::Limits;
pub use output::{Chunk, Source};
pub use path::PathError;
pub use report::{
    Area, Cover, Finished, Isolation, Limit, Outcome, Part, StartError, StopReason, Usage,
};
pub use run::{Run, Stopper};
pub use sandbox::{Sandbox, Setup};
pub use task::{Program, Task, Word};
