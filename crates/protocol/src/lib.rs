//! How a client on this machine talks to the engine.
//!
//! - [`transport`]: a named pipe or Unix socket that only this user can open. There is no TCP port,
//!   so a website cannot reach it.
//! - [`frame`]: messages with a length in front and a hard limit
//! - [`credential`]: proving who is on the other side without sending the credential
//! - [`handshake`]: versions, proofs and refusals, before anything else is accepted
//! - [`message`]: calls, replies and events
//! - [`start`]: what the app and a new engine tell each other over standard input and output
//! - [`client`]: starts the engine, watches it and calls commands. The app's backend uses only this
//!
//! SECURITY: no message has a field for the actor. The engine decides who is calling from the
//! connection.

pub mod client;
pub mod credential;
pub mod frame;
pub mod handshake;
pub mod message;
pub mod start;
pub mod transport;

/// Version of everything in this crate. The app and the engine must have the same one.
///
/// Both are installed together, so there is nothing to negotiate. A difference means that one of
/// them was updated while the other was still running.
pub const PROTOCOL: u32 = 1;
