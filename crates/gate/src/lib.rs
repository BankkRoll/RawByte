//! The only way out of Rawbyte.
//!
//! Every outgoing connection passes [`Gate::connect`], which checks the stop switch, scope,
//! limits, name lookup and every resolved address before it opens a socket. Direct sockets are
//! banned in all other crates by lint and by `cargo xtask lint`.
//!
//! - [`host`]: one normal form for host names and addresses
//! - [`address`]: address ranges that need an explicit rule
//! - [`scope`]: scope rules and decisions
//! - [`path`]: path rules that resist encoding tricks
//! - [`limits`]: rate, concurrency and request budgets
//! - [`connect`]: the gate itself

pub mod address;
pub mod connect;
pub mod host;
pub mod limits;
pub mod path;
pub mod scope;

pub use connect::{ConnectionClass, Gate, GateError, GateStream, Resolve, SystemResolver};
pub use host::{Host, HostError};
pub use limits::{LimitError, Limits, Permit};
pub use scope::{Block, Decision, Rule, RuleError, Scheme, Scope, Target};
