//! Where variables are looked up.

use std::collections::BTreeMap;

use rawbyte_core::{Timestamp, Untrusted};
use rawbyte_secrets::Secret;
use thiserror::Error;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{Path, Value};

/// A variable exists but has no usable value, for example an expired session.
///
/// The reason is fixed text, so it cannot carry a secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct LookupError(pub &'static str);

/// Something that can hold variables.
pub trait Source {
    /// Finds a variable. `Ok(None)` means that this source does not have it, so the search goes on.
    /// An error ends the search.
    fn find(&self, path: &Path) -> Result<Option<Value<'_>>, LookupError>;
}

/// Sources in lookup order: step, Flow, identity, environment, project.
///
/// Generated values come last, so they never hide a variable that someone defined.
#[derive(Clone, Copy, Default)]
pub struct Scopes<'a> {
    /// Values of the current step.
    pub step: Option<&'a dyn Source>,
    /// Values of the Flow, including earlier named responses.
    pub flow: Option<&'a dyn Source>,
    /// The active identity and named identities.
    pub identity: Option<&'a dyn Source>,
    /// The current environment.
    pub environment: Option<&'a dyn Source>,
    /// The project.
    pub project: Option<&'a dyn Source>,
    /// Values made on request, see [`Generated`].
    pub generated: Option<&'a dyn Source>,
}

impl Source for Scopes<'_> {
    fn find(&self, path: &Path) -> Result<Option<Value<'_>>, LookupError> {
        for source in [
            self.step,
            self.flow,
            self.identity,
            self.environment,
            self.project,
            self.generated,
        ]
        .into_iter()
        .flatten()
        {
            if let Some(value) = source.find(path)? {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }
}

enum Stored {
    Text(Vec<u8>),
    Target(Untrusted<Vec<u8>>),
    Secret(Secret),
}

/// A plain set of variables.
#[derive(Default)]
pub struct Variables {
    values: BTreeMap<Path, Stored>,
}

impl Variables {
    /// Creates an empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a value from the user or the app.
    pub fn set_text(&mut self, path: Path, value: impl Into<Vec<u8>>) {
        self.values.insert(path, Stored::Text(value.into()));
    }

    /// Sets a value that a target controlled.
    pub fn set_from_target(&mut self, path: Path, value: Untrusted<Vec<u8>>) {
        self.values.insert(path, Stored::Target(value));
    }

    /// Sets a secret.
    pub fn set_secret(&mut self, path: Path, value: Secret) {
        self.values.insert(path, Stored::Secret(value));
    }
}

impl Source for Variables {
    fn find(&self, path: &Path) -> Result<Option<Value<'_>>, LookupError> {
        Ok(self.values.get(path).map(|value| match value {
            Stored::Text(bytes) => Value::text(bytes.as_slice()),
            Stored::Target(value) => Value::from_target_ref(value),
            Stored::Secret(secret) => Value::secret(secret),
        }))
    }
}

/// Names that [`Generated`] knows.
const GENERATED: [&str; 4] = ["random.uuid", "time.unix", "time.unix_ms", "time.iso"];

/// Generated values: `random.uuid`, `time.unix`, `time.unix_ms` and `time.iso`.
///
/// Every use of `random.uuid` gives a new value. The time is fixed when this is created, so all
/// uses in one request agree.
#[derive(Clone, Copy, Debug)]
pub struct Generated {
    now: Timestamp,
}

impl Generated {
    /// Uses `now` for all time values.
    pub const fn at(now: Timestamp) -> Self {
        Self { now }
    }

    /// Every name with a value that it could have now.
    pub fn examples(&self) -> impl Iterator<Item = (&'static str, String)> {
        GENERATED
            .into_iter()
            .filter_map(|name| Some((name, self.text(name).ok()??)))
    }

    fn text(self, name: &str) -> Result<Option<String>, LookupError> {
        let millis = self.now.as_millis();
        Ok(Some(match name {
            "random.uuid" => Uuid::new_v4().to_string(),
            "time.unix" => millis.div_euclid(1000).to_string(),
            "time.unix_ms" => millis.to_string(),
            "time.iso" => OffsetDateTime::from_unix_timestamp_nanos(
                i128::from(millis).saturating_mul(1_000_000),
            )
            .ok()
            .and_then(|time| time.format(&Rfc3339).ok())
            .ok_or(LookupError("the current time has no ISO form"))?,
            _ => return Ok(None),
        }))
    }
}

impl Source for Generated {
    fn find(&self, path: &Path) -> Result<Option<Value<'_>>, LookupError> {
        let text = self.text(path.as_str())?;
        Ok(text.map(|text| Value::text(text.into_bytes())))
    }
}
