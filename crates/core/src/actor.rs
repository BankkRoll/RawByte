//! Who performed an action.

use serde::Serialize;

use crate::id::{ClientId, RunId};

/// The source of a command.
///
/// SECURITY: this type deliberately does not implement `Deserialize`. The engine sets the actor
/// from the connection a command arrived on. If a caller could send one, an agent could claim to
/// be the user.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Actor {
    /// The person using the app or their own terminal.
    User,
    /// A user script.
    Script {
        /// Script name from the project.
        name: String,
    },
    /// An installed pack.
    Pack {
        /// Pack identifier from its manifest.
        name: String,
    },
    /// The built-in agent.
    Agent {
        /// Run that produced the command.
        run: RunId,
    },
    /// An outside program connected through MCP.
    McpClient {
        /// Paired client.
        client: ClientId,
    },
}

impl Actor {
    /// Whether this is a person. Only a person may approve, change scope or reveal a secret.
    pub const fn is_person(&self) -> bool {
        matches!(self, Self::User)
    }
}

#[cfg(test)]
mod tests {
    use super::Actor;
    use crate::id::{ClientId, RunId};

    #[test]
    fn only_the_user_is_a_person() {
        assert!(Actor::User.is_person());
        for actor in [
            Actor::Script { name: "s".into() },
            Actor::Pack { name: "p".into() },
            Actor::Agent { run: RunId::new() },
            Actor::McpClient {
                client: ClientId::new(),
            },
        ] {
            assert!(!actor.is_person(), "{actor:?}");
        }
    }

    #[test]
    fn records_name_the_kind() {
        let json = serde_json::to_value(Actor::Pack { name: "web".into() }).unwrap();
        assert_eq!(json, serde_json::json!({"kind": "pack", "name": "web"}));
    }
}
