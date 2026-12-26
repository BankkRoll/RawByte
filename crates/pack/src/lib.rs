//! The manifest of a pack.
//!
//! Every pack has a file named [`FILE_NAME`] at its top. It says who made the pack, which Rawbyte
//! it fits, which files belong to it and what it asks a person for.
//!
//! SECURITY: a pack comes from a stranger, and a person decides by what the manifest says. So
//! nothing in it is ever skipped: an unknown field, permission or kind of check makes the whole
//! manifest invalid. A manifest also asks only. What a pack may do is decided by the person who
//! installs it, and enforced by the command layer and the sandbox.
//!
//! - [`Manifest::read`]: the only way to a [`Manifest`]
//! - `text`: names, versions and paths with fixed forms
//!
//! The JSON schema for authors is `packages/sdk/pack.schema.json`. A test keeps it current.

mod text;

use std::collections::BTreeSet;

use rawbyte_core::Risk;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use text::{Checksum, FilePath, Label, PackId, ToolName, Version};

/// Name of the manifest in a pack.
pub const FILE_NAME: &str = "rawbyte-pack.json";
/// The format that this version reads.
pub const FORMAT: u32 = 1;
/// Largest manifest in bytes.
pub const MAX_BYTES: usize = 1024 * 1024;
/// Largest number of checks, tools or files.
pub const MAX_ITEMS: usize = 5_000;

/// What a pack is and what it asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Manifest {
    /// Version of this file format. Always 1 for now.
    pub format: u32,
    /// Stable name, as `publisher.pack` in small letters.
    pub id: PackId,
    /// Version of the pack.
    pub version: Version,
    /// Name for people.
    pub name: Label,
    /// Who publishes it. This is a claim until a signature proves it.
    pub publisher: Label,
    /// License as an SPDX expression, such as `MIT OR Apache-2.0`.
    pub license: Label,
    /// Versions of Rawbyte that it fits.
    pub rawbyte: Compatibility,
    /// Everything that it asks for. A pack without permissions only sees what it is started with.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// Its checks.
    #[serde(default)]
    pub checks: Vec<Check>,
    /// Outside programs that it needs. A person installs them.
    #[serde(default)]
    pub tools: Vec<ToolName>,
    /// Every other file of the pack. A file that is not listed does not belong to it.
    #[serde(default)]
    pub files: Vec<File>,
}

/// Versions of Rawbyte that a pack fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Compatibility {
    /// The first version.
    pub from: Version,
    /// The first version that it no longer fits, when that is known.
    #[serde(default)]
    pub before: Option<Version>,
}

impl Compatibility {
    /// Whether a version of Rawbyte is one of them.
    pub fn fits(&self, rawbyte: Version) -> bool {
        rawbyte >= self.from && self.before.is_none_or(|before| rawbyte < before)
    }
}

/// One thing that a pack asks for.
///
/// There is no permission for a file, a socket or the environment, because no pack ever gets one,
/// and none for a change of scope or a secret, because only a person may do that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Permission {
    /// Read the traffic and results of the project.
    ReadProject {},
    /// Add findings, tags and notes, which can be undone.
    ChangeProject {},
    /// Send requests through the gate, in scope only.
    Send {
        /// The highest risk of its requests.
        risk: Risk,
    },
    /// Start one of the listed tools in the sandbox.
    RunTool {
        /// Its name in `tools`.
        tool: ToolName,
    },
}

/// One check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// Its name, such as `WEB-C01`.
    pub id: ToolName,
    /// How it is written.
    pub kind: CheckKind,
    /// Its file, which `files` must list too.
    pub file: FilePath,
}

/// How a check is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CheckKind {
    /// A template without code.
    Template,
    /// A Flow.
    Flow,
    /// A script.
    Script,
    /// A compiled WebAssembly module.
    Wasm,
}

/// One file of the pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct File {
    /// Where it lies in the pack, with `/` between folders.
    pub path: FilePath,
    /// Its size in bytes.
    pub size: u64,
    /// BLAKE3 of its content, as 64 small hexadecimal digits.
    pub blake3: Checksum,
}

/// Why a manifest cannot be used.
#[derive(Debug, Error)]
pub enum ManifestError {
    /// It is too large to be read.
    #[error("the manifest is larger than {} KiB", MAX_BYTES >> 10)]
    TooLarge,
    /// It was made for a newer Rawbyte.
    #[error("the manifest has format {0}, and this Rawbyte reads format {FORMAT}")]
    OtherFormat(u32),
    /// A field is missing, unknown or has a wrong form.
    #[error("the manifest is not valid: {0}")]
    Invalid(#[from] serde_json::Error),
    /// Two parts contradict each other.
    #[error("the manifest is not valid: {0}")]
    Contradiction(&'static str),
}

impl Manifest {
    /// Reads and checks a manifest.
    ///
    /// # Errors
    ///
    /// When anything in it is unknown, missing or contradicts another part. Nothing is repaired.
    pub fn read(bytes: &[u8]) -> Result<Self, ManifestError> {
        /// Read first, so that a newer manifest gets a clear answer and not "unknown field".
        #[derive(Deserialize)]
        struct Start {
            format: u32,
        }

        if bytes.len() > MAX_BYTES {
            return Err(ManifestError::TooLarge);
        }
        let start: Start = serde_json::from_slice(bytes)?;
        if start.format != FORMAT {
            return Err(ManifestError::OtherFormat(start.format));
        }
        let manifest: Self = serde_json::from_slice(bytes)?;
        match manifest.contradiction() {
            Some(problem) => Err(ManifestError::Contradiction(problem)),
            None => Ok(manifest),
        }
    }

    fn contradiction(&self) -> Option<&'static str> {
        let sizes = [
            self.permissions.len(),
            self.checks.len(),
            self.tools.len(),
            self.files.len(),
        ];
        if sizes.iter().any(|size| *size > MAX_ITEMS) {
            return Some("a list has too many entries");
        }
        let Compatibility { from, before } = self.rawbyte;
        if before.is_some_and(|before| before <= from) {
            return Some("it fits no version of Rawbyte");
        }
        // Windows and macOS do not tell `A` from `a`, so one file would replace the other.
        let paths: BTreeSet<_> = self.files.iter().map(|file| file.path.folded()).collect();
        if paths.len() != self.files.len() {
            return Some("two files have the same path");
        }
        if paths.contains(FILE_NAME) {
            return Some("the manifest cannot list itself");
        }
        let is_folder = |path: &String| {
            let inside = format!("{path}/");
            paths
                .range(inside.clone()..)
                .next()
                .is_some_and(|next| next.starts_with(&inside))
        };
        if paths.iter().any(is_folder) {
            return Some("one path is a file and a folder");
        }
        let ids: BTreeSet<_> = self.checks.iter().map(|check| check.id.folded()).collect();
        if ids.len() != self.checks.len() {
            return Some("two checks have the same name");
        }
        if !self
            .checks
            .iter()
            .all(|check| self.files.iter().any(|file| file.path == check.file))
        {
            return Some("the file of a check is not listed");
        }
        let tools: BTreeSet<_> = self.tools.iter().map(ToolName::folded).collect();
        if tools.len() != self.tools.len() {
            return Some("two tools have the same name");
        }
        for (index, permission) in self.permissions.iter().enumerate() {
            let is_same = |other: &Permission| match (permission, other) {
                (Permission::RunTool { tool }, Permission::RunTool { tool: other }) => {
                    tool == other
                }
                _ => std::mem::discriminant(permission) == std::mem::discriminant(other),
            };
            if self.permissions.iter().take(index).any(is_same) {
                return Some("a permission is asked for twice");
            }
            if let Permission::RunTool { tool } = permission
                && !self.tools.contains(tool)
            {
                return Some("a permission names a tool that is not listed");
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
