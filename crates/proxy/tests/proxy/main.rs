//! Sends through a real proxy and a real gate to servers on this machine, and compares what the
//! browser meant, what was recorded and what the server received.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "tests may fail loudly"
)]

mod forward;
mod hold;
mod http2;
mod inject;
mod lab;
mod listener;
mod modes;
mod outside;
mod recording;
mod secure;
mod socket;
mod support;
mod uploads;
