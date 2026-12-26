//! What a change to a control would do, as a comparison of before and after.
//!
//! The command fills this from the stored state and the state it would store. A person reads it,
//! and the approval covers every part of it.

use std::fmt;

use rawbyte_core::Risk;
use serde::Serialize;

mod reach;

/// One value that would change.
#[derive(Clone, PartialEq, Eq)]
pub struct Difference {
    pub(crate) label: &'static str,
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
    /// The value is a scope rule, so its reach can be explained.
    pub(crate) is_scope_rule: bool,
}

impl Difference {
    /// A value that is replaced.
    pub fn changed(
        label: &'static str,
        before: impl Into<String>,
        after: impl Into<String>,
    ) -> Self {
        Self::new(label, Some(before.into()), Some(after.into()))
    }

    /// Something that would exist afterwards.
    pub fn added(label: &'static str, after: impl Into<String>) -> Self {
        Self::new(label, None, Some(after.into()))
    }

    /// Something that would be gone afterwards.
    pub fn removed(label: &'static str, before: impl Into<String>) -> Self {
        Self::new(label, Some(before.into()), None)
    }

    /// Compares two lists. What stays is left out.
    pub fn between(label: &'static str, before: &[String], after: &[String]) -> Vec<Self> {
        let missing_in = |all: &[String], value: &String| !all.contains(value);
        before
            .iter()
            .filter(|value| missing_in(after, value))
            .map(|value| Self::removed(label, value))
            .chain(
                after
                    .iter()
                    .filter(|value| missing_in(before, value))
                    .map(|value| Self::added(label, value)),
            )
            .collect()
    }

    const fn new(label: &'static str, before: Option<String>, after: Option<String>) -> Self {
        Self {
            label,
            before,
            after,
            is_scope_rule: false,
        }
    }

    /// The scope rule that this adds. What it opens is for the gate to say.
    pub(crate) fn added_rule(&self) -> Option<&str> {
        self.after
            .as_deref()
            .filter(|_| self.is_scope_rule && self.before.is_none())
    }
}

impl fmt::Debug for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Difference")
            .field("label", &self.label)
            .field("has_before", &self.before.is_some())
            .field("has_after", &self.after.is_some())
            .finish_non_exhaustive()
    }
}

/// Something that a person should notice before allowing an action. The text is fixed. The order is
/// the one in which a person sees them, the most important first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Caution {
    /// Someone would be able to do more without asking.
    MorePermission,
    /// An exclusion would end.
    ExclusionRemoved,
    /// A name imitates a name in the current scope, or has letters of another alphabet.
    LookalikeName,
    /// A scope rule covers this computer or a private network.
    PrivateAddress,
    /// A scope rule covers a service on which many different owners have names.
    SharedHost,
    /// A new scope rule has nothing in common with the ones that exist.
    UnrelatedDomain,
    /// A scope rule covers a range of addresses.
    AddressRange,
    /// A scope rule covers names that nobody listed.
    Wildcard,
    /// A limit would become looser.
    LimitRaised,
    /// Characters without a shape were replaced by their number.
    HiddenCharacters,
    /// Only the start and the end of a value are shown.
    LongText,
}

impl Caution {
    /// One plain sentence.
    pub const fn text(self) -> &'static str {
        match self {
            Self::Wildcard => "This covers every name below a domain, also ones not known yet.",
            Self::AddressRange => "This covers a whole range of addresses.",
            Self::PrivateAddress => "This reaches your own computer or a private network.",
            Self::SharedHost => {
                "Many different owners use this service. Their sites may be covered too."
            }
            Self::UnrelatedDomain => "This domain is not related to anything in the current scope.",
            Self::LookalikeName => "A name looks like another one, or has unusual letters.",
            Self::ExclusionRemoved => "Something that was excluded could be tested afterwards.",
            Self::LimitRaised => "A limit becomes looser.",
            Self::MorePermission => "More would be allowed without asking you.",
            Self::HiddenCharacters => "The text has invisible characters. They are shown as codes.",
            Self::LongText => "The text is long. Only its start and end are shown.",
        }
    }
}

/// The scope as text, for a comparison.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ScopeText {
    /// Rules that allow testing, as written.
    pub include: Vec<String>,
    /// Rules that forbid it, as written.
    pub exclude: Vec<String>,
    /// Everything else, such as the end date and the testing hours, with fixed labels.
    pub other: Vec<(&'static str, String)>,
}

impl fmt::Debug for ScopeText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScopeText")
            .field("include", &self.include.len())
            .field("exclude", &self.exclude.len())
            .field("other", &self.other.len())
            .finish()
    }
}

impl ScopeText {
    /// Every part with its length, so that no two scopes give the same bytes.
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut add = |text: &str| {
            bytes.extend_from_slice(&text.len().to_le_bytes());
            bytes.extend_from_slice(text.as_bytes());
        };
        for list in [&self.include, &self.exclude] {
            add(&list.len().to_string());
            for rule in list {
                add(rule);
            }
        }
        for (label, value) in &self.other {
            add(label);
            add(value);
        }
        bytes
    }
}

/// The parts of an action that come from a change of scope.
pub(crate) struct ScopeChange {
    pub(crate) differences: Vec<Difference>,
    pub(crate) cautions: Vec<Caution>,
    /// Nothing new becomes reachable.
    pub(crate) tightens: bool,
}

/// Compares two scopes.
///
/// It compares rules as written. A change that is narrower in effect but has a new rule counts as
/// wider, which is the safe direction.
pub(crate) fn scope_change(before: &ScopeText, after: &ScopeText) -> ScopeChange {
    let included = Difference::between("Testing allowed", &before.include, &after.include);
    let excluded = Difference::between("Excluded", &before.exclude, &after.exclude);
    let other: Vec<_> = Difference::between_pairs(&before.other, &after.other);
    let mut cautions: Vec<_> = included
        .iter()
        .filter_map(|difference| difference.after.as_deref())
        .flat_map(|rule| reach::cautions(rule, &before.include))
        .collect();
    let excludes_less = excluded.iter().any(|difference| difference.after.is_none());
    if excludes_less {
        cautions.push(Caution::ExclusionRemoved);
    }
    let tightens = !excludes_less
        && other.is_empty()
        && included.iter().all(|difference| difference.after.is_none());
    let differences = included
        .into_iter()
        .map(|difference| Difference {
            is_scope_rule: true,
            ..difference
        })
        .chain(excluded)
        .chain(other)
        .collect();
    ScopeChange {
        differences,
        cautions,
        tightens,
    }
}

impl Difference {
    fn between_pairs(
        before: &[(&'static str, String)],
        after: &[(&'static str, String)],
    ) -> Vec<Self> {
        let of = |all: &[(&'static str, String)], label: &str| -> Vec<String> {
            all.iter()
                .filter(|(name, _)| *name == label)
                .map(|(_, value)| value.clone())
                .collect()
        };
        let mut labels: Vec<_> = before
            .iter()
            .chain(after)
            .map(|(label, _)| *label)
            .collect();
        labels.sort_unstable();
        labels.dedup();
        labels
            .into_iter()
            .flat_map(|label| Self::between_values(label, of(before, label), of(after, label)))
            .collect()
    }

    /// Compares every value that has one label. The order counts, because it can matter for
    /// headers and hours.
    fn between_values(
        label: &'static str,
        mut before: Vec<String>,
        mut after: Vec<String>,
    ) -> Vec<Self> {
        if before == after {
            return Vec::new();
        }
        if before.len() <= 1 && after.len() <= 1 {
            return vec![Self::new(label, before.pop(), after.pop())];
        }
        let whole = (before.join(", "), after.join(", "));
        // One for one, so that a value that is there twice is not taken for the same as once.
        before.retain(|value| {
            let same = after.iter().position(|other| other == value);
            same.map(|index| after.remove(index)).is_none()
        });
        if before.is_empty() && after.is_empty() {
            return vec![Self::changed(label, whole.0, whole.1)];
        }
        let removed = before.into_iter().map(|value| Self::removed(label, value));
        removed
            .chain(after.into_iter().map(|value| Self::added(label, value)))
            .collect()
    }
}

/// Fixed statement that belongs to the answer when testing would be allowed somewhere new.
pub const PERMISSION_STATEMENT: &str =
    "By allowing this, you state that you have permission to test these targets.";

/// Plain word for a risk.
pub(crate) const fn risk_word(risk: Risk) -> &'static str {
    match risk {
        Risk::Passive => "passive",
        Risk::Low => "low",
        Risk::Medium => "medium",
        Risk::High => "high",
    }
}

#[cfg(test)]
mod tests;
