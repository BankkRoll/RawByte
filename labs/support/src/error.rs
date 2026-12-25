//! Why a lab could not start.

use std::{io, net::IpAddr};

use thiserror::Error;

/// Why a lab could not start.
#[derive(Debug, Error)]
pub enum LabError {
    /// The command line is wrong.
    #[error("{0}")]
    Usage(String),
    /// The address is not loopback and the flag that allows this is missing.
    #[error(
        "refusing to listen on {0}: this lab is vulnerable on purpose. \
         Add --allow-remote only on an isolated network that you own"
    )]
    NotLoopback(IpAddr),
    /// The operating system refused the address or port.
    #[error("cannot listen on {address}: {source}")]
    Listen {
        /// The address that was refused.
        address: std::net::SocketAddr,
        /// The original cause.
        source: io::Error,
    },
    /// The lab could not build its starting state.
    #[error("cannot prepare the lab: {0}")]
    Setup(String),
}

impl LabError {
    /// Wraps the cause of a failed preparation step.
    pub fn setup(cause: impl std::fmt::Display) -> Self {
        Self::Setup(cause.to_string())
    }
}
