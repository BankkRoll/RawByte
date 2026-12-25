//! A record made of a plain list of values.

use std::borrow::Cow;

use rawbyte_core::Timestamp;
use rawbyte_query::{Area, Evaluator, Field, FieldValue, Record, parse};

/// 2026-12-25T12:00:00Z
pub(crate) const NOW: Timestamp = Timestamp::from_millis(1_798_200_000_000);

#[derive(Clone, Debug, Default)]
pub(crate) struct Sample {
    pub(crate) values: Vec<(Field, FieldValue<'static>)>,
    pub(crate) texts: Vec<&'static str>,
}

impl Sample {
    pub(crate) fn with(mut self, field: Field, value: FieldValue<'static>) -> Self {
        self.values.push((field, value));
        self
    }
}

impl Record for Sample {
    fn values(&self, field: Field) -> Vec<FieldValue<'_>> {
        self.values
            .iter()
            .filter(|(name, _)| *name == field)
            .map(|(_, value)| value.clone())
            .collect()
    }

    fn indexed_text(&self) -> Vec<Cow<'_, [u8]>> {
        self.texts
            .iter()
            .map(|text| Cow::Borrowed(text.as_bytes()))
            .collect()
    }
}

/// Runs a query on one record. The query uses the first area that has every field in it.
pub(crate) fn matches(query: &str, record: &Sample) -> bool {
    let parsed = Area::ALL
        .iter()
        .find_map(|area| parse(query, *area).ok())
        .unwrap_or_else(|| panic!("{query}: {:?}", parse(query, Area::Traffic)));
    Evaluator::new(&parsed, NOW).unwrap().matches(record)
}
