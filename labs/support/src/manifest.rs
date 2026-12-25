//! What a tool should find in a lab, and what it should not.
//!
//! Every lab ships a `lab.toml` in this format. Tests of the lab read it, and so do tests of the
//! tools that scan the lab, so neither can drift from it unnoticed.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The only format version this code reads.
pub const FORMAT: u32 = 1;

/// Why a manifest was refused.
#[derive(Debug, Error)]
pub enum ManifestError {
    /// The text is not TOML or does not match the format.
    #[error("cannot read the manifest: {0}")]
    Syntax(#[from] toml::de::Error),
    /// The manifest contradicts itself.
    #[error("the manifest is inconsistent: {0}")]
    Inconsistent(String),
}

/// A parsed and checked `lab.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Format version.
    pub format: u32,
    /// Short name of the lab.
    pub name: String,
    /// What the lab is for.
    pub summary: String,
    /// How to start it.
    pub start: Start,
    /// How to return to the starting state.
    pub reset: Reset,
    /// Test accounts. All values are throwaway.
    #[serde(default, rename = "account")]
    pub accounts: Vec<Account>,
    /// Planted weaknesses: reported in vulnerable mode, silent in fixed mode.
    #[serde(default, rename = "expect")]
    pub expected: Vec<Expected>,
    /// Planted false positives: silent in both modes.
    #[serde(default, rename = "silent")]
    pub silent: Vec<Silent>,
    /// Results that are true but not planted, so a test neither needs nor forbids them.
    #[serde(default, rename = "tolerate")]
    pub tolerated: Vec<Tolerated>,
}

/// How to start a lab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// The command and its arguments. `{mode}` stands for the twin.
    pub command: Vec<String>,
    /// How a tool talks to the lab.
    pub transport: Transport,
}

/// How a tool talks to a lab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// Sockets, with the addresses in the ready line.
    Network,
    /// Standard input and output.
    Stdio,
}

/// How to return a lab to its starting state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "by", deny_unknown_fields)]
pub enum Reset {
    /// Send this request.
    Request {
        /// Request method.
        method: String,
        /// Request path.
        path: String,
        /// Header that the request must carry.
        header: String,
    },
    /// Start the lab again. It keeps no state between runs.
    Restart,
}

/// A throwaway test account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    /// Name used elsewhere in the manifest.
    pub name: String,
    /// Tenant the account belongs to.
    pub tenant: String,
    /// Role inside the tenant.
    pub role: String,
    /// Login name.
    pub email: String,
    /// Throwaway password.
    pub password: String,
    /// Paths of the objects that this account owns.
    #[serde(default)]
    pub owns: Vec<String>,
}

/// Where a weakness or false positive sits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    /// Request method, or the tool or protocol for a lab without HTTP.
    pub method: String,
    /// Path with real values, such as `/api/notes/2`.
    pub path: String,
    /// The input that matters, such as a query name, field, header or cookie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter: Option<String>,
}

/// A planted weakness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    /// Unique name of this entry.
    pub id: String,
    /// Check IDs. A tool must report at least one of them here.
    pub checks: Vec<String>,
    /// Check IDs that are also correct here, but not required.
    #[serde(default)]
    pub related: Vec<String>,
    /// Where it is.
    pub location: Location,
    /// Account that performs the attack, or none for an anonymous visitor.
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The proof that a report must contain.
    pub proof: String,
    /// Text that appears only when the weakness is real, where one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
}

/// A planted false positive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Silent {
    /// Unique name of this entry.
    pub id: String,
    /// Check IDs that must not be reported here.
    pub checks: Vec<String>,
    /// Where it is.
    pub location: Location,
    /// Account that meets it, or none for an anonymous visitor.
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// What looks suspicious, and why it is harmless.
    pub reason: String,
}

/// A true result that nobody planted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tolerated {
    /// Check IDs that a tool may report.
    pub checks: Vec<String>,
    /// Modes in which this holds.
    pub modes: Vec<crate::Mode>,
    /// Why the lab behaves this way.
    pub reason: String,
}

impl Manifest {
    /// Reads and checks a manifest.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let manifest: Self = toml::from_str(text)?;
        manifest.check().map_err(ManifestError::Inconsistent)?;
        Ok(manifest)
    }

    /// Finds an account by name.
    pub fn account(&self, name: &str) -> Option<&Account> {
        self.accounts.iter().find(|account| account.name == name)
    }

    fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("format {} is not supported", self.format));
        }
        if self.start.command.is_empty() {
            return Err("the start command is empty".to_owned());
        }
        let entries = self
            .expected
            .iter()
            .map(|e| (&e.id, &e.checks, &e.account))
            .chain(self.silent.iter().map(|s| (&s.id, &s.checks, &s.account)));
        let mut seen = BTreeSet::new();
        for (id, checks, account) in entries {
            if !seen.insert(id) {
                return Err(format!("{id} appears twice"));
            }
            if checks.is_empty() {
                return Err(format!("{id} names no check"));
            }
            if let Some(name) = account
                && self.account(name).is_none()
            {
                return Err(format!("{id} uses the unknown account {name}"));
            }
        }
        let checks = self
            .expected
            .iter()
            .flat_map(|e| e.checks.iter().chain(&e.related))
            .chain(self.silent.iter().flat_map(|s| &s.checks))
            .chain(self.tolerated.iter().flat_map(|t| &t.checks));
        for check in checks {
            if !is_check_id(check) {
                return Err(format!("{check} is not a check ID"));
            }
        }
        Ok(())
    }
}

/// Whether text has the form of a check ID, such as `WEB-C13`.
fn is_check_id(text: &str) -> bool {
    text.split_once("-C").is_some_and(|(area, number)| {
        !area.is_empty()
            && area.bytes().all(|b| b.is_ascii_uppercase())
            && number.len() >= 2
            && number.bytes().all(|b| b.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::{Manifest, ManifestError};

    const GOOD: &str = r#"
format = 1
name = "sample"
summary = "A sample."

[start]
command = ["sample", "--mode", "{mode}"]
transport = "network"

[reset]
by = "restart"

[[account]]
name = "mia"
tenant = "acme"
role = "member"
email = "mia@acme.test"
password = "lab-mia"

[[expect]]
id = "one"
checks = ["WEB-C13"]
location = { method = "GET", path = "/api/notes/2" }
as = "mia"
proof = "Another member's note is returned."
marker = "RAWBYTE-NOTE-MAX"

[[silent]]
id = "two"
checks = ["WEB-C14"]
location = { method = "GET", path = "/denied" }
reason = "The body denies access."
"#;

    #[test]
    fn reads_a_complete_manifest() {
        let manifest = Manifest::parse(GOOD).unwrap();
        assert_eq!(manifest.expected[0].account.as_deref(), Some("mia"));
        assert_eq!(manifest.account("mia").unwrap().tenant, "acme");
        assert!(manifest.account("bob").is_none());
    }

    #[test]
    fn refuses_contradictions() {
        for (from, to) in [
            ("format = 1", "format = 2"),
            ("id = \"two\"", "id = \"one\""),
            ("as = \"mia\"", "as = \"bob\""),
            ("[\"WEB-C13\"]", "[]"),
            ("WEB-C13", "WEB-13"),
            ("WEB-C14", "web-C14"),
            ("[\"sample\", \"--mode\", \"{mode}\"]", "[]"),
        ] {
            let text = GOOD.replacen(from, to, 1);
            assert_ne!(text, GOOD);
            assert!(
                matches!(Manifest::parse(&text), Err(ManifestError::Inconsistent(_))),
                "accepted {to}"
            );
        }
        let unknown = GOOD.replace("proof =", "prof =");
        assert!(matches!(
            Manifest::parse(&unknown),
            Err(ManifestError::Syntax(_))
        ));
    }
}
