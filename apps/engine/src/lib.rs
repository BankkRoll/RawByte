//! The engine: the background process that owns projects, scope, the gate and every command.
//!
//! It is the trust boundary of the product. The desktop app is only a client, and a web view in it
//! can be attacked by the traffic it shows. Whatever arrives over a connection is therefore
//! checked here again.
//!
//! | Module | Responsibility |
//! | --- | --- |
//! | `start` | Start order, life cycle and shutdown |
//! | `instance` | One engine per user |
//! | `ending` | Asking the running engine to end, for the installer |
//! | `server` | Handshake, roles, calls, events and their limits |
//! | `controls` | The only holder of the gate's controls |
//! | `capture` | The proxy of the open project, and the certificate authority |
//! | `recorder` | Writes what passes the proxy into the project |
//! | `carried` | What the client reports about an exchange, as a project stores it |
//! | `policy` | Grants, scope answers and known secrets for the command layer |
//! | `commands` | Every command |
//! | `engine` | Shared state, opening and closing projects |
//! | `isolated` | Outside programs, in the sandbox or not at all |
//! | `find` | Text and regular expressions in one message, within a time limit |
//! | `record`, `heads` | Activity records and their last entries outside the project |
//! | `storage` | Threads of an open project |
//! | `settings` | Confirmed scope and limits |
//! | `leftovers` | What Rawbyte keeps on this computer, and removing it |

mod allowed;
mod capture;
mod carried;
mod commands;
mod controls;
mod ending;
mod engine;
mod files;
mod find;
mod heads;
mod instance;
mod isolated;
mod kept;
mod leftovers;
mod log;
mod policy;
mod record;
mod recorder;
mod replay;
mod server;
mod settings;
mod start;
mod storage;
#[cfg(test)]
mod testing;

pub use ending::{Ended, end};
pub use start::{Surroundings, run, run_in};
