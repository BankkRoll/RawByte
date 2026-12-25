//! What every practice lab shares.
//!
//! Labs are deliberately vulnerable, so the code that keeps them out of reach lives here, once:
//!
//! - [`options`]: start options, which refuse a non-loopback address without an explicit flag
//! - [`listen`]: the only place where a lab opens a listening socket
//! - [`guard`]: refuses requests for an unexpected host, which stops DNS rebinding
//! - [`control`]: reset and health endpoints
//! - [`running`]: a started lab, and the command-line loop around it
//! - [`manifest`]: what a tool should find in a lab, and what it should not
//! - [`client`]: a small HTTP client for lab tests that connects to loopback only

pub mod client;
pub mod control;
pub mod error;
pub mod guard;
pub mod listen;
pub mod manifest;
pub mod options;
pub mod running;

pub use error::LabError;
pub use manifest::Manifest;
pub use options::{Mode, Options};
pub use running::Running;
