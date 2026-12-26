//! What a transform is called, what it needs and what it does to data.

use std::borrow::Cow;

use serde::Serialize;

use crate::{Args, Sink, TransformError, args::ArgValue};

/// Groups shown in the transform library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Text forms of the same bytes, such as URL encoding and Base64.
    Encoding,
    /// Compression and decompression.
    Compression,
    /// Hashes, message authentication codes and signatures.
    HashAndSignature,
    /// Encryption with a key the user provides.
    Encryption,
    /// JSON, XML, YAML, CSV and binary document formats.
    StructuredData,
    /// Changes to plain text or bytes.
    Text,
    /// Times and identifiers.
    TimeAndIdentity,
    /// Added by a script or pack.
    Custom,
}

/// Input that a transform can work on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Accepts {
    /// Any bytes. With default parameters the transform never rejects its input.
    AnyBytes,
    /// Valid UTF-8 text.
    Text,
    /// One format, named in the summary.
    Format,
}

/// Type of a parameter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParamKind {
    /// Any bytes.
    Text,
    /// A whole number within a range.
    Integer {
        /// Smallest allowed value.
        min: i64,
        /// Largest allowed value.
        max: i64,
    },
    /// On or off.
    Switch,
    /// One of a fixed set of words.
    Choice {
        /// Allowed words.
        options: Vec<Cow<'static, str>>,
    },
    /// A key or password. It can only be given as the name of a stored secret, so a saved chain
    /// never contains the key itself.
    Key,
}

/// One parameter of a transform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Param {
    /// Stable name.
    pub name: Cow<'static, str>,
    /// Type and allowed values.
    #[serde(flatten)]
    pub kind: ParamKind,
    /// Value used when none is given. A parameter without one is required.
    pub default: Option<ArgValue>,
    /// Short explanation.
    pub summary: Cow<'static, str>,
}

/// Everything known about a transform without running it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Definition {
    /// Stable name. Saved chains and templates depend on it.
    pub name: Cow<'static, str>,
    /// Shorter names that mean the same.
    pub aliases: Vec<Cow<'static, str>>,
    /// Library group.
    pub group: Group,
    /// Short explanation.
    pub summary: Cow<'static, str>,
    /// Accepted input.
    pub accepts: Accepts,
    /// Parameters in positional order.
    pub params: Vec<Param>,
    /// Transform that undoes this one. When `lossy` is set, the result means the same but may be
    /// spelled differently.
    pub inverse: Option<Cow<'static, str>>,
    /// Whether the exact input can be lost.
    pub lossy: bool,
    /// Why this is only for analyzing existing systems, for outdated algorithms.
    pub legacy: Option<Cow<'static, str>>,
    /// Whether the result is one reading of several, because the input does not say which one is
    /// meant.
    pub is_guess: bool,
}

impl Definition {
    /// Starts a definition that accepts any bytes, has no parameters and cannot be reversed.
    pub fn new(
        name: impl Into<Cow<'static, str>>,
        group: Group,
        summary: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
            group,
            summary: summary.into(),
            accepts: Accepts::AnyBytes,
            params: Vec::new(),
            inverse: None,
            lossy: true,
            legacy: None,
            is_guess: false,
        }
    }

    /// Whether another transform undoes this one.
    pub const fn is_reversible(&self) -> bool {
        self.inverse.is_some()
    }

    /// Adds a shorter name.
    #[must_use]
    pub fn alias(mut self, alias: &'static str) -> Self {
        self.aliases.push(alias.into());
        self
    }

    /// Restricts the accepted input.
    #[must_use]
    pub const fn accepts(mut self, accepts: Accepts) -> Self {
        self.accepts = accepts;
        self
    }

    /// Declares that `inverse` restores the exact input.
    #[must_use]
    pub fn undone_by(mut self, inverse: impl Into<Cow<'static, str>>) -> Self {
        self.inverse = Some(inverse.into());
        self.lossy = false;
        self
    }

    /// Declares that `inverse` restores the meaning of the input but not always its exact bytes.
    #[must_use]
    pub fn roughly_undone_by(mut self, inverse: impl Into<Cow<'static, str>>) -> Self {
        self.inverse = Some(inverse.into());
        self.lossy = true;
        self
    }

    /// Marks an outdated algorithm.
    #[must_use]
    pub fn legacy(mut self, reason: &'static str) -> Self {
        self.legacy = Some(reason.into());
        self
    }

    /// Marks a result that is one reading of several.
    #[must_use]
    pub const fn guess(mut self) -> Self {
        self.is_guess = true;
        self
    }

    /// Adds a parameter the caller must give.
    #[must_use]
    pub fn required(
        mut self,
        name: impl Into<Cow<'static, str>>,
        kind: ParamKind,
        summary: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.params.push(Param {
            name: name.into(),
            kind,
            default: None,
            summary: summary.into(),
        });
        self
    }

    /// Adds a parameter with a default value.
    #[must_use]
    pub fn optional(
        mut self,
        name: impl Into<Cow<'static, str>>,
        kind: ParamKind,
        default: impl Into<ArgValue>,
        summary: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.params.push(Param {
            name: name.into(),
            kind,
            default: Some(default.into()),
            summary: summary.into(),
        });
        self
    }
}

impl ParamKind {
    pub(crate) fn choice(options: &[&'static str]) -> Self {
        Self::Choice {
            options: options.iter().map(|&option| option.into()).collect(),
        }
    }
}

/// An operation on bytes.
///
/// Scripts and packs add their own by implementing this trait and passing it to
/// [`Registry::register`](crate::Registry::register).
pub trait Transform: Send + Sync {
    /// Name, parameters and properties.
    fn definition(&self) -> &Definition;

    /// Writes the result of transforming `input` to `output`.
    ///
    /// The input may be a secret, so an implementation must not log it or keep a copy.
    fn apply(
        &self,
        args: &Args<'_>,
        input: &[u8],
        output: &mut Sink<'_>,
    ) -> Result<(), TransformError>;
}
