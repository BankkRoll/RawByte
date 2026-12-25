//! The error shape every command returns.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable error codes. Scripts depend on them, so a published code never changes meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ErrorCode {
    /// No command has this name, or the caller was not granted it.
    UnknownCommand,
    /// The input does not match the command's definition.
    InvalidInput,
    /// The input is larger than the command accepts.
    TooLarge,
    /// The caller may not do this.
    PermissionDenied,
    /// A person must decide first.
    ApprovalRequired,
    /// The approval was denied, has expired or no longer matches the action.
    ApprovalInvalid,
    /// The target is outside the confirmed scope.
    OutOfScope,
    /// A rate, concurrency or request limit was reached.
    LimitReached,
    /// Target traffic is stopped.
    Stopped,
    /// The caller cancelled the command.
    Cancelled,
    /// The command took too long.
    TimedOut,
    /// The object does not exist or was removed.
    NotFound,
    /// Someone else changed the object first.
    Conflict,
    /// The engine failed. The cause is in the local log.
    Internal,
}

/// Whether anything reached a target before the failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SentState {
    /// Nothing left the machine.
    Nothing,
    /// Some or all bytes were sent.
    Sent,
    /// The engine cannot tell.
    Unknown,
}

/// Whether running the same command again is safe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum RetrySafety {
    /// Repeating it has no extra effect.
    Safe,
    /// Repeating it could act twice.
    Unsafe,
    /// Repeating it cannot succeed until something changes.
    Pointless,
}

/// A failed command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Error)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[error("{reason}")]
pub struct CommandError {
    /// Stable code for programs.
    pub code: ErrorCode,
    /// Plain explanation for people. It never contains a secret or raw target data.
    pub reason: Cow<'static, str>,
    /// Whether anything reached a target.
    pub sent: SentState,
    /// Whether to try again.
    pub retry: RetrySafety,
    /// What the caller can do next.
    pub next: Option<Cow<'static, str>>,
}

impl CommandError {
    /// Creates an error for a command that failed before anything was sent.
    pub fn before_send(code: ErrorCode, reason: impl Into<Cow<'static, str>>) -> Self {
        Self {
            code,
            reason: reason.into(),
            sent: SentState::Nothing,
            retry: match code {
                ErrorCode::LimitReached
                | ErrorCode::Cancelled
                | ErrorCode::TimedOut
                | ErrorCode::Internal => RetrySafety::Safe,
                _ => RetrySafety::Pointless,
            },
            next: None,
        }
    }

    /// Adds the next allowed action.
    #[must_use]
    pub fn with_next(mut self, next: impl Into<Cow<'static, str>>) -> Self {
        self.next = Some(next.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandError, ErrorCode};

    #[test]
    fn json_form_is_stable() {
        let error = CommandError::before_send(ErrorCode::OutOfScope, "No rule includes this host.")
            .with_next("Ask a person to review the scope.");
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            serde_json::json!({
                "code": "out_of_scope",
                "reason": "No rule includes this host.",
                "sent": "nothing",
                "retry": "pointless",
                "next": "Ask a person to review the scope."
            })
        );
    }
}
