//! The first messages of a connection. Nothing else is accepted until they are done.
//!
//! 1. The client sends an [`Opening`]: its version, what it is and a random value.
//! 2. The engine sends an [`Answer::Challenge`] with its own random value and proof, or refuses.
//! 3. The client checks that proof, then sends its own [`Proof`].
//! 4. The engine sends an [`Answer::Welcome`] or refuses. A client that only wants the engine to
//!    end receives [`Answer::Ending`] in place of a welcome.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    PROTOCOL,
    credential::{Credential, Nonce, Tag},
    frame::{self, FrameError},
};

/// What kind of program connects.
///
/// It is only a request to be treated as one. The engine gives a role after the proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    /// The desktop app.
    App,
    /// The command line. Not accepted yet.
    CommandLine,
    /// The server for MCP clients. Not accepted yet.
    Mcp,
    /// The engine's own program, started to end the engine. It can do nothing else.
    Ending,
}

/// How a client proves itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Means {
    /// It knows the current credential.
    Credential,
    /// It is the same program file as the app that started the engine. This is how a new app
    /// takes over after the old one crashed.
    Program,
}

/// The first message from a client.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    /// The client's [`PROTOCOL`].
    pub protocol: u32,
    /// What connects.
    pub client: ClientKind,
    /// How it proves itself.
    pub means: Means,
    /// Random value for this connection.
    pub nonce: Nonce,
}

impl Opening {
    /// Reads the first message.
    ///
    /// The version is read on its own first. A newer client can have fields that this engine does
    /// not know, and it must still hear that the versions differ.
    pub fn read(content: &[u8]) -> Result<Self, OpeningError> {
        #[derive(Deserialize)]
        struct OnlyVersion {
            protocol: u32,
        }
        let OnlyVersion { protocol } = frame::decode(content)?;
        if protocol != PROTOCOL {
            return Err(OpeningError::Version(protocol));
        }
        Ok(frame::decode(content)?)
    }
}

/// Why a first message was not accepted.
#[derive(Debug, Error)]
pub enum OpeningError {
    /// The client speaks another version.
    #[error("the client uses protocol {0}")]
    Version(u32),
    /// It is not a first message.
    #[error(transparent)]
    Frame(#[from] FrameError),
}

/// The client's proof.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    /// Present when the client uses a credential.
    pub tag: Option<Tag>,
}

/// Every message from the engine during the handshake.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Answer {
    /// The client must prove itself.
    Challenge(Challenge),
    /// The connection is ready.
    Welcome(Welcome),
    /// The engine ends now. Nothing more follows.
    Ending {},
    /// The engine closes the connection.
    Refused(Refused),
}

/// The engine's random value and proof.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Challenge {
    /// Random value for this connection.
    pub nonce: Nonce,
    /// Present when the client uses a credential.
    pub tag: Option<Tag>,
}

/// The connection is ready.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    /// Credential for the next connection. The one used now has become worthless.
    pub next: Credential,
}

/// Why the engine closes a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The versions differ.
    Version,
    /// The proof is wrong, or this program is not allowed. The engine does not say which.
    NotAllowed,
    /// An app is already connected.
    InUse,
    /// No app is connected, but work runs that ending would destroy.
    Working,
    /// The first messages were wrong or too slow.
    Protocol,
    /// The engine is closing.
    Closing,
}

/// A refusal with the engine's version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    /// Why.
    pub reason: Refusal,
    /// The engine's [`PROTOCOL`].
    pub protocol: u32,
}

impl Refused {
    /// Refuses for this reason.
    pub const fn new(reason: Refusal) -> Self {
        Self {
            reason,
            protocol: PROTOCOL,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ClientKind, Means, Opening, OpeningError};
    use crate::{PROTOCOL, credential::Nonce};

    #[test]
    fn a_newer_client_is_told_about_the_version() {
        let newer = json!({ "protocol": PROTOCOL + 1, "client": "hologram", "extra": [1] });
        let error = Opening::read(newer.to_string().as_bytes()).unwrap_err();
        assert!(matches!(error, OpeningError::Version(found) if found == PROTOCOL + 1));
    }

    #[test]
    fn unknown_fields_are_refused_in_the_same_version() {
        let opening = Opening {
            protocol: PROTOCOL,
            client: ClientKind::App,
            means: Means::Credential,
            nonce: Nonce::generate().unwrap(),
        };
        let mut json = serde_json::to_value(&opening).unwrap();
        assert!(Opening::read(json.to_string().as_bytes()).is_ok());
        json["actor"] = json!({ "kind": "user" });
        assert!(matches!(
            Opening::read(json.to_string().as_bytes()),
            Err(OpeningError::Frame(_))
        ));
    }
}
