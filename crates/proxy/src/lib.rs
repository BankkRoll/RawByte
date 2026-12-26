//! The intercepting proxy: it receives a person's browser on this computer and shows its traffic.
//!
//! - It listens on loopback only, and has no other socket. Every connection to a server comes from
//!   the gate, and every request in scope goes through `rawbyte-client`, which checks each way in
//!   which a server could read it.
//! - Browsing outside the scope keeps working. It is neither tested nor captured: HTTPS stays
//!   encrypted from end to end, and only facts such as host and size are recorded.
//! - What the browser meant, what is recorded and what is sent are the same bytes. A request with
//!   two readings is refused instead of repaired.
//!
//! # What slows down first
//!
//! There is no queue that can grow, and nothing is dropped to keep up. When something is slow:
//!
//! 1. The next read from the server waits until the current piece is recorded and the browser took
//!    it, so TCP or HTTP/2 slows the server down.
//! 2. New requests wait for a free slot, and large uploads wait for free memory.
//! 3. New connections wait in the operating system.
//!
//! If a request cannot be recorded, it is refused. If a later write fails, traffic goes on
//! and [`Event::NotRecorded`] names the exchange.
//!
//! # Modules
//!
//! - `listen`: the only socket
//! - [`Inside`]: the same proxy for one sandboxed tool, without a socket
//! - `wire`, `http1`, `split`, `websocket`: reading bytes without changing them
//! - `connection`, `secure`, `http2`: the side of the browser
//! - `socks`, `reverse`: other ways in than an HTTP proxy
//! - `route`: what is in scope, and which connections a request may use
//! - `exchange`, `socket`: captured traffic
//! - `direct`: browsing outside the scope
//! - [`Intercept`]: what waits for a decision
//! - `inject`: new messages on an open `WebSocket`
//! - [`Recorder`]: what the engine implements to store it

mod browser;
mod connection;
mod direct;
mod exchange;
mod failure;
mod http1;
mod http2;
mod inject;
mod inside;
mod intercept;
mod listen;
mod proxy;
mod record;
mod reverse;
mod route;
mod secure;
mod settings;
mod shared;
mod shares;
mod socket;
mod socks;
mod split;
mod websocket;
mod wire;

pub use failure::{Failure, Problem};
pub use http1::Malformed;
pub use inject::{ConfirmedInjection, InjectError, Injection, Injector, OpenSocket};
pub use inside::{Inside, NotForTools};
pub use intercept::{
    Action, Content, DecideError, Direction, Filter, Intercept, Reply, Switches, Waiting, WhenOff,
};
pub use listen::Loopback;
pub use proxy::{Parts, Proxy, StartError};
pub use record::{
    Ending, Event, Facts, Fate, Opening, Outcome, OutsideReason, Part, Piece, Protocol, Recorder,
    Recording, SocketMessage,
};
pub use route::{Confirmed, Decider};
pub use settings::{Limits, Mode, Settings, Source};
