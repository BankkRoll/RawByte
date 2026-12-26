//! Tells the interface at once that something it shows has changed.

use rawbyte_core::id::ProjectId;
use serde::Serialize;
use tokio::sync::broadcast;

/// Events kept for a slow listener. A listener that missed some reads everything again.
const QUEUE: usize = 256;

/// What to read again. An event carries no content, so it can neither leak nor be out of date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "changed", content = "project", rename_all = "snake_case")]
pub enum Event {
    /// A confirmation was opened, answered or ended, or asking was paused or resumed.
    Approvals(ProjectId),
    /// A question was opened, answered or ended.
    Questions(ProjectId),
    /// A rule was added, used or ended.
    Rules(ProjectId),
    /// A job started, moved to another state or finished. Progress has its own channel.
    Jobs(ProjectId),
}

/// Sends events. Clones share one channel.
#[derive(Clone)]
pub struct Events(broadcast::Sender<Event>);

impl Default for Events {
    fn default() -> Self {
        Self(broadcast::channel(QUEUE).0)
    }
}

impl Events {
    /// Listens from now on. After [`broadcast::error::RecvError::Lagged`] read everything again.
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.0.subscribe()
    }

    pub(crate) fn send(&self, event: Event) {
        // Without a listener there is nobody to tell.
        let _ = self.0.send(event);
    }
}
