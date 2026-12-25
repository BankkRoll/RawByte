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
//! | `server` | Handshake, roles, calls, events and their limits |
//! | `controls` | The only holder of the gate's controls |
//! | `policy` | Grants, scope answers and known secrets for the command layer |
//! | `commands` | Every command |
//! | `engine` | Shared state, opening and closing projects |
//! | `record`, `heads` | Activity records and their last entries outside the project |
//! | `storage` | Threads of an open project |
//! | `settings` | Confirmed scope and limits |

mod commands;
mod controls;
mod engine;
mod files;
mod heads;
mod instance;
mod log;
mod policy;
mod record;
mod server;
mod settings;
mod start;
mod storage;

pub use start::run;
