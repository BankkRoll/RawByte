//! The only way out of Rawbyte.
//!
//! Every outgoing connection passes the gate, which checks the stop switch, scope, program rules,
//! limits, name lookup and every resolved address before it opens a socket. Direct sockets are
//! banned in all other crates by lint and by `cargo xtask lint`.
//!
//! The gate comes as three values. [`Gate`] is given to tools and opens connections in scope only.
//! [`Control`] stays with the engine: it changes the scope, limits and stop switch. [`Browsing`]
//! exists once and belongs to the proxy: it opens connections for a person's own browsing.
//!
//! - [`host`]: one normal form for host names and addresses
//! - [`address`]: address ranges that need an explicit rule
//! - [`target`]: targets, and reading them from a URL
//! - [`scope`]: scope rules and decisions
//! - [`path`]: path rules that resist encoding tricks
//! - [`hours`]: testing hours in the program's time zone
//! - [`policy`]: kinds of test and required headers
//! - [`limits`]: rate, concurrency and request budgets
//! - [`upstream`]: proxies that receive only checked addresses
//! - [`stop`]: keeping the stopped state across a restart
//! - [`connect`]: sockets and name lookup
//! - [`gate`]: the gate itself
//! - [`stream`]: open connections and the requests on them
//! - [`explain`]: every check for one target, for people and tools

pub mod address;
pub mod connect;
pub mod explain;
pub mod gate;
pub mod host;
pub mod hours;
pub mod limits;
pub mod path;
pub mod policy;
pub mod scope;
pub mod stop;
pub mod stream;
pub mod target;
pub mod upstream;

pub use address::SpecialRange;
pub use connect::{Lookup, Resolve, SystemResolver};
pub use explain::{Explanation, Outcome, Query, Verdict};
pub use gate::{
    Browsing, ConnectionClass, Control, Gate, GateError, NotAPerson, ResumeError, Setup,
};
pub use host::{Host, HostError};
pub use hours::{Day, HoursError, TestingHours, Window};
pub use limits::{LimitError, Limits};
pub use policy::{Header, HeaderError, RequiredHeader, TestKind};
pub use scope::{Block, Decision, Rule, RuleError, RuleHasPath, Scope};
pub use stop::{StartState, StopStore, Stopped};
pub use stream::{GateStream, MessagePermit, RequestPermit, Requests};
pub use target::{Scheme, Target, UrlError};
pub use upstream::{
    ProxyProtocol, ReducedChecks, SignIn, SignInError, Upstream, UpstreamProblem, Upstreams, Way,
};
