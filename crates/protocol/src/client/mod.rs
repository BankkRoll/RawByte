//! The client side: everything the app's backend needs to use the engine.
//!
//! [`Engine::start`] starts the engine, connects, and keeps both alive. [`Engine::call`] runs a
//! command. The credential, the channel's address and the process stay inside this module: no
//! public function returns them, so the backend cannot pass them to a web view by mistake.
//!
//! What happens when something breaks:
//!
//! | Event | Result |
//! | --- | --- |
//! | The connection breaks | A new one, proven with the credential from the last welcome |
//! | The engine ends unexpectedly | A new engine, at most [`MAX_RESTARTS`] times in [`RESTART_WINDOW`] |
//! | The app crashes | The engine keeps running. The next app finds it and takes over |
//! | The versions differ, or the engine refuses to run | [`State::Failed`] with the reason |

mod connection;
mod launch;
mod supervisor;

pub use connection::{AskingSender, ConnectError, Connection, Identity};
pub use launch::{Launch, LaunchError};
pub use supervisor::{
    Asked, Engine, MAX_RESTARTS, Notice, RESTART_WINDOW, Request, State, Unfinished,
};
