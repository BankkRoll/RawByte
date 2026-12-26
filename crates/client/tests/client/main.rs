//! Sends through a real gate to servers on this machine, and looks at what those servers receive.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "tests may fail loudly"
)]

mod browsing;
mod exact;
mod follow;
mod handshake;
mod hostile;
mod reuse;
mod scope;
mod stop;
mod support;
mod tls;
mod uploads;
