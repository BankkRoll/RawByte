//! Typed identifiers.
//!
//! Each kind of object has its own type, so a finding ID cannot be passed where an exchange ID is
//! expected. The text form carries a prefix, such as `exc_0197...`, which keeps logs readable.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use thiserror::Error;
use uuid::Uuid;

/// Why a text value is not a valid identifier.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ParseIdError {
    /// The prefix belongs to another kind of object, or is missing.
    #[error("expected an identifier starting with `{expected}_`")]
    WrongKind {
        /// Prefix the caller expected.
        expected: &'static str,
    },
    /// The part after the prefix is not a valid value.
    #[error("the identifier is damaged")]
    Malformed,
}

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident => $prefix:literal;)+) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Uuid);

        impl $name {
            /// Prefix used in the text form.
            pub const PREFIX: &'static str = $prefix;

            /// Creates a new identifier that sorts by creation time.
            #[expect(clippy::new_without_default, reason = "a default identifier would hide a new object")]
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}_{}", Self::PREFIX, self.0.simple())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(self, f)
            }
        }

        impl FromStr for $name {
            type Err = ParseIdError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                parse(text, Self::PREFIX).map(Self)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer)?.parse().map_err(D::Error::custom)
            }
        }

        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "type": "string",
                    "pattern": concat!("^", $prefix, "_[0-9a-f]{32}$"),
                })
            }
        }
    )+};
}

ids! {
    /// One engagement and everything in it.
    ProjectId => "prj";
    /// One request with its response.
    ExchangeId => "exc";
    /// Ordered messages from one connection.
    StreamId => "str";
    /// A host, endpoint, app, repository or contract.
    AssetId => "ast";
    /// A test account and its session.
    IdentityId => "idn";
    /// A traffic rule.
    RuleId => "rul";
    /// A fuzz, scan, Flow, pack or agent job.
    RunId => "run";
    /// A pinned item of proof.
    EvidenceId => "evi";
    /// A claimed weakness and its review state.
    FindingId => "fnd";
    /// One recorded action.
    ActionId => "act";
    /// A request for a person's decision.
    ApprovalId => "apr";
    /// A paired MCP client.
    ClientId => "cli";
    /// A saved list of transforms with its versions.
    ChainId => "chn";
    /// A request that a person works on in Replay.
    ReplayTabId => "rtb";
    /// A group of requests in Replay.
    ReplayGroupId => "rgr";
    /// One send of a request in Replay.
    ReplayVersionId => "rvr";
    /// A line of versions in Replay.
    ReplayBranchId => "rbr";
}

/// Accepts only the exact text that `Display` produces, so one object never has two spellings.
fn parse(text: &str, prefix: &'static str) -> Result<Uuid, ParseIdError> {
    let value = text
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('_'))
        .ok_or(ParseIdError::WrongKind { expected: prefix })?;
    let canonical = value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !canonical {
        return Err(ParseIdError::Malformed);
    }
    Uuid::try_parse(value).map_err(|_| ParseIdError::Malformed)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{ExchangeId, FindingId, ParseIdError};

    #[test]
    fn text_form_round_trips() {
        let id = ExchangeId::new();
        assert_eq!(id.to_string().parse(), Ok(id));
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<ExchangeId>(&json).unwrap(), id);
    }

    #[test]
    fn rejects_an_id_of_another_kind() {
        let text = ExchangeId::new().to_string();
        assert_eq!(
            text.parse::<FindingId>(),
            Err(ParseIdError::WrongKind { expected: "fnd" })
        );
    }

    #[test]
    fn rejects_other_spellings_of_the_same_value() {
        let text = ExchangeId::new().to_string();
        let (_, value) = text.split_once('_').unwrap();
        let hyphenated = format!("exc_{}-{}", &value[..8], &value[8..]);
        for other in [text.to_uppercase(), hyphenated, format!("exc_{{{value}}}")] {
            assert!(other.parse::<ExchangeId>().is_err(), "accepted {other}");
        }
    }

    #[test]
    fn new_ids_sort_by_creation() {
        let ids: Vec<_> = (0..1000).map(|_| ExchangeId::new()).collect();
        assert!(ids.is_sorted());
    }

    #[cfg(feature = "schema")]
    #[test]
    fn the_schema_accepts_only_this_kind() {
        let schema = schemars::schema_for!(ExchangeId);
        assert_eq!(
            schema.get("pattern").unwrap(),
            &serde_json::json!("^exc_[0-9a-f]{32}$")
        );
        assert_eq!(schema.get("type").unwrap(), "string");
    }

    proptest! {
        #[test]
        fn parsing_never_panics(text in ".{0,80}") {
            let _ = text.parse::<ExchangeId>();
        }
    }
}
