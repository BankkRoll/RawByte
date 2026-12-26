//! Projects on disk.
//!
//! A project is a folder with a SQLite database for everything structured, and compressed body
//! files named by their content. `FORMAT.md` in this crate describes it for other programs.
//!
//! All calls are synchronous. An asynchronous engine runs them on threads of its own:
//!
//! - [`Project`] is the only writer. Keep it on one thread.
//! - [`Bodies`] stores message bodies from any thread, before the project hears about them.
//! - [`Reader`] searches and reads from any thread without waiting for the writer.
//!
//! ```
//! use rawbyte_core::{Actor, Timestamp};
//! use rawbyte_query::{Area, parse};
//! use rawbyte_store::{Context, NewExchange, Project, SearchOptions, Side};
//!
//! # let parent = tempfile::tempdir()?;
//! let mut project = Project::create(parent.path(), "Client A")?;
//!
//! let mut request = project.bodies().message_writer(None);
//! request.push(b"GET /admin HTTP/1.1\r\nHost: app.example\r\n\r\n")?;
//! let id = project.add_exchange(
//!     &NewExchange {
//!         started: Timestamp::now(),
//!         duration: None,
//!         context: Context::default(),
//!         connection: None,
//!         request: request.finish(true)?,
//!         response: None,
//!     },
//!     &Actor::User,
//! )?;
//!
//! let reader = project.reader()?;
//! let page = reader.search(&parse("path~admin", Area::Traffic)?, &SearchOptions::default())?;
//! assert_eq!(page.exchanges[0].id, id);
//! assert!(reader.message(id, Side::Response)?.is_none());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod activity;
mod bodies;
mod chain;
mod cleanup;
mod compile;
mod connection;
mod database;
mod decode;
mod derive;
mod disk;
mod error;
mod evidence;
mod exchange;
mod flag;
mod index;
pub mod library;
mod literals;
mod manifest;
mod message;
mod migrate;
mod place;
mod project;
mod record;
mod replay;
mod schema;
mod search;
mod snapshot;
mod stream;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
mod verify;

pub use activity::ActivityEntry;
pub use bodies::{Bodies, BodyHash, BodyReader, BodyRef, MAX_SMALL_BODY, Removal};
pub use chain::{ChainSummary, ChainVersion, SavedChain};
pub use cleanup::{CleanupPreview, CleanupResult, CleanupRule};
pub use connection::{
    Certificate, ConnectionDetails, MAX_CERTIFICATE_ENTRIES, MAX_CONNECTION_TEXT, MAX_TRAILERS,
    OutsideFacts, RedirectStep, Timings, TlsFacts,
};
pub use decode::Decoded;
pub use error::{Result, StoreError};
pub use evidence::Evidence;
pub use exchange::{
    Completion, Context, Exchange, LabelKind, MAX_TEXT_BYTES, NewExchange, RecordedActor, Side,
};
pub use flag::SavedFlag;
pub use index::IndexStatus;
pub use message::{
    Completeness, Head, Header, MAX_HEAD_BYTES, Message, MessageWriter, StoredMessage,
};
pub use project::{Project, Reader};
pub use record::MAX_SEARCHED_BYTES;
pub use replay::{
    NewReplayTab, NewReplayVersion, ReplayBranch, ReplayChange, ReplayDraft, ReplayGroup,
    ReplayList, ReplayTab, ReplayVersion, StartLine,
};
pub use search::{Cancel, Count, Cursor, FoundMessage, MAX_PAGE, MessagePage, Page, SearchOptions};
pub use snapshot::{Snapshot, SnapshotId};
pub use stream::{
    Direction, MAX_INLINE_BYTES, NewStream, NewStreamMessage, Stream, StreamContent, StreamMessage,
};
pub use verify::Report;
