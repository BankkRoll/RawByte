//! Permission classes, risk levels and agent modes.

use serde::{Deserialize, Serialize};

/// What a command can affect. Every command declares exactly one class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum PermissionClass {
    /// Reads project data.
    Read,
    /// Changes local data and can be undone.
    Write,
    /// Sends traffic to a target.
    Send,
    /// Reveals a secret, or changes scope or permissions.
    Sensitive,
    /// Changes state on a target or deletes data for good.
    Destructive,
}

impl PermissionClass {
    /// Every class, from least to most sensitive.
    pub const ALL: [Self; 5] = [
        Self::Read,
        Self::Write,
        Self::Send,
        Self::Sensitive,
        Self::Destructive,
    ];
}

/// How risky a test is to the target. This is not the severity of a weakness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Sends nothing new to the target.
    Passive,
    /// Unlikely to affect the target.
    Low,
    /// Follows the active approval mode.
    Medium,
    /// Always asks.
    High,
}

/// How much the built-in agent may do without asking.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum AgentMode {
    /// No model calls.
    Off,
    /// Reads and suggests, but sends nothing.
    Watch,
    /// Proposes each request and waits.
    #[default]
    Ask,
    /// Runs safe tests in scope within limits.
    AutoInScope,
}
