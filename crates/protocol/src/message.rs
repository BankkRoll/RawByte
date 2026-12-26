//! Messages after the handshake.

use rawbyte_core::{
    CommandError,
    id::{ApprovalId, ProjectId},
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

/// Calls that one connection may have running. Further ones are refused until one ends.
pub const MAX_CALLS: usize = 32;

/// Every message from a client.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientMessage {
    /// Runs a command.
    Call(Call),
    /// Describes what a call would do, without doing it.
    Forecast(Call),
    /// Stops a call. It is always accepted, also when the call has ended.
    Cancel(Cancel),
}

/// One command with its input.
///
/// SECURITY: there is no field for who is calling. Unknown fields are refused, so a claim is an
/// error and not silently ignored.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    /// Chosen by the client. The answer carries it, and it must not belong to a running call.
    pub id: u64,
    /// Command name.
    pub command: String,
    /// Input exactly as the client wrote it.
    pub input: Box<RawValue>,
    /// Project that the client is looking at. The call is refused when another one is open, so a
    /// late click can never act on the wrong project. Left out for commands about the engine and
    /// the list of projects.
    #[serde(default)]
    pub project: Option<ProjectId>,
    /// Name of this attempt. Repeating a call with it returns the first result.
    #[serde(default)]
    pub operation: Option<String>,
}

/// Names the call to stop.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cancel {
    /// The call's identifier.
    pub id: u64,
}

/// Every message from the engine.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum EngineMessage {
    /// A call succeeded.
    Reply(Reply),
    /// A call failed.
    Failed(Failed),
    /// A call waits for the person.
    Asking(Asking),
    /// Something happened.
    Event(Event),
}

/// Says which confirmation a call waits for. The call goes on after the answer.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asking {
    /// The call's identifier.
    pub id: u64,
    /// The confirmation.
    pub approval: ApprovalId,
}

/// The result of a call.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    /// The call's identifier.
    pub id: u64,
    /// The result as JSON.
    pub result: Box<RawValue>,
}

/// The error of a call.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failed {
    /// The call's identifier.
    pub id: u64,
    /// What went wrong.
    pub error: CommandError,
}

/// Something that a client may want to show.
///
/// An event only names what to read again. It carries no data, so a lost one never leaves a client
/// with a wrong picture that it takes for complete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    /// This part of the engine's state changed.
    Changed {
        /// What to read again.
        topic: Topic,
    },
    /// The client was too slow, so events were dropped. Read everything again.
    Missed {
        /// How many were dropped.
        count: u64,
    },
    /// The engine is closing on purpose.
    Closing {},
}

/// A part of the engine's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// Stop switch, open project and health.
    Engine,
    /// The list of projects.
    Projects,
    /// Scope and limits.
    Scope,
    /// Exchanges, labels and evidence.
    Traffic,
    /// The proxy: whether it runs, what waits for a decision and what failed.
    Capture,
    /// The activity record.
    Activity,
    /// Open confirmations.
    Approvals,
    /// What a person allowed for all actions of a kind.
    Rules,
    /// Running jobs.
    Jobs,
    /// Saved transform chains.
    Chains,
    /// Requests in Replay, their drafts, versions and groups.
    Replay,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ClientMessage, EngineMessage, Event};

    fn reads(json: &serde_json::Value) -> bool {
        serde_json::from_str::<ClientMessage>(&json.to_string()).is_ok()
    }

    #[test]
    fn a_call_cannot_say_who_is_calling() {
        let call = json!({ "call": { "id": 1, "command": "a.b", "input": {} } });
        assert!(reads(&call));
        for (field, value) in [
            ("actor", json!({ "kind": "user" })),
            ("caller", json!("user")),
            ("role", json!("app")),
            ("run", json!("run_1")),
            ("on_ask", json!("return")),
            ("approval", json!("apr_1")),
        ] {
            let mut claim = call.clone();
            claim["call"][field] = value;
            assert!(!reads(&claim), "{field} was accepted");
        }
        let beside = json!({
            "call": { "id": 1, "command": "a.b", "input": {} },
            "actor": { "kind": "user" }
        });
        assert!(!reads(&beside));
    }

    #[test]
    fn a_field_given_twice_is_refused() {
        let twice = r#"{"call":{"id":1,"command":"a.b","command":"c.d","input":{}}}"#;
        assert!(serde_json::from_str::<ClientMessage>(twice).is_err());
    }

    #[test]
    fn the_input_keeps_its_exact_text() {
        let text = r#"{"call":{"id":1,"command":"a.b","input":{ "n": 1.0, "n":2 }}}"#;
        let ClientMessage::Call(call) = serde_json::from_str(text).unwrap() else {
            panic!("not a call");
        };
        assert_eq!(call.input.get(), r#"{ "n": 1.0, "n":2 }"#);
    }

    #[test]
    fn events_refuse_unknown_fields_too() {
        let read = |event| {
            let message = json!({ "event": event }).to_string();
            serde_json::from_str::<EngineMessage>(&message).is_ok()
        };
        assert!(read(json!({ "kind": "closing" })));
        assert!(!read(json!({ "kind": "closing", "now": true })));
        assert!(!read(
            json!({ "kind": "changed", "topic": "traffic", "x": 1 })
        ));
        assert_eq!(
            serde_json::to_value(Event::Missed { count: 2 }).unwrap(),
            json!({ "kind": "missed", "count": 2 })
        );
    }
}
