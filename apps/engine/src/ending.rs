//! Asks the running engine to end, so that an installer can replace its file.
//!
//! The engine decides. Nothing here ends a process by force.

use std::{env, fmt, path::Path, time::Duration};

use rawbyte_protocol::{
    PROTOCOL,
    credential::Nonce,
    frame::{self, MAX_HANDSHAKE},
    handshake::{Answer, ClientKind, Means, Opening, Proof, Refusal},
    transport::{Peer, connect},
};
use tokio::time::{Instant, sleep, timeout_at};

use crate::instance::Instance;

/// How long the whole request may take.
const LIMIT: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_millis(100);

/// What came of asking the engine to end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// No engine runs for this data folder any more.
    NoneRuns,
    /// An app is connected or about to be, so nothing was ended.
    InUse,
    /// The engine did not end in time. It may still end.
    TimedOut,
    /// Work runs without an app, so nothing was ended.
    Working,
    /// The data folder cannot be read, or the running engine does not accept this program.
    Unclear,
}

impl fmt::Display for Ended {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoneRuns => "No engine runs.",
            Self::InUse => "Rawbyte is open. Nothing was ended.",
            Self::TimedOut => "The engine did not end in time.",
            Self::Working => "Work is still running. Nothing was ended.",
            Self::Unclear => "The engine could not be asked to end.",
        })
    }
}

/// Asks this user's engine for `data` to end and waits until its process is gone.
///
/// It takes at most 20 seconds and creates nothing.
pub async fn end(data: &Path) -> Ended {
    let deadline = Instant::now().checked_add(LIMIT);
    let deadline = deadline.unwrap_or_else(Instant::now);
    let mut asked: Option<Peer> = None;
    loop {
        match Instance::is_claimed(data) {
            // The lock is free a moment before the process is gone, and until then the system
            // keeps the program file from being replaced.
            Ok(false) if !asked.as_ref().is_some_and(Peer::is_running) => return Ended::NoneRuns,
            Ok(_) => {}
            Err(_) => return Ended::Unclear,
        }
        if asked.is_none()
            && let Ok(Some(address)) = Instance::address(data)
        {
            match timeout_at(deadline, ask(&address)).await {
                Ok(Reaction::Agreed(peer)) => asked = Some(peer),
                Ok(Reaction::Refused(ended)) => return ended,
                Ok(Reaction::Gone) => {}
                Err(_) => return Ended::TimedOut,
            }
        }
        if Instant::now() >= deadline {
            return Ended::TimedOut;
        }
        sleep(PAUSE).await;
    }
}

enum Reaction {
    Agreed(Peer),
    Refused(Ended),
    /// It closes already, or its address is out of date.
    Gone,
}

async fn ask(address: &str) -> Reaction {
    let Ok(stream) = connect(address).await else {
        return Reaction::Gone;
    };
    // SECURITY: another program could have opened a channel and written its address. Believing its
    // answer would let an installer go on while the engine still runs.
    let own = env::current_exe();
    let peer = match (stream.peer(), own) {
        (Ok(peer), Ok(own)) if peer.runs(&own) => peer,
        _ => return Reaction::Refused(Ended::Unclear),
    };
    let Ok(nonce) = Nonce::generate() else {
        return Reaction::Refused(Ended::Unclear);
    };
    let opening = Opening {
        protocol: PROTOCOL,
        client: ClientKind::Ending,
        means: Means::Program,
        nonce,
    };
    let (mut read, mut write) = stream.split();
    let answered = async {
        frame::send(&mut write, &opening, MAX_HANDSHAKE).await?;
        match frame::receive(&mut read, MAX_HANDSHAKE).await? {
            Answer::Challenge(_) => {}
            other => return Ok(other),
        }
        frame::send(&mut write, &Proof { tag: None }, MAX_HANDSHAKE).await?;
        frame::receive(&mut read, MAX_HANDSHAKE).await
    };
    match answered.await {
        Err(_) => Reaction::Gone,
        Ok(Answer::Ending {}) => Reaction::Agreed(peer),
        Ok(Answer::Refused(refused)) => match refused.reason {
            Refusal::InUse => Reaction::Refused(Ended::InUse),
            Refusal::Working => Reaction::Refused(Ended::Working),
            Refusal::Closing => Reaction::Agreed(peer),
            Refusal::Version | Refusal::NotAllowed | Refusal::Protocol => {
                Reaction::Refused(Ended::Unclear)
            }
        },
        Ok(Answer::Challenge(_) | Answer::Welcome(_)) => Reaction::Refused(Ended::Unclear),
    }
}
