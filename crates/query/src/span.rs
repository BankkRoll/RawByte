//! Positions in the query text.

use serde::{Deserialize, Serialize};

/// A range of bytes in the query text. Both ends fall between characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    /// First byte.
    pub start: usize,
    /// First byte after the range.
    pub end: usize,
}

impl Span {
    /// Creates a range.
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// The smallest range that covers both.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        Self::new(self.start.min(other.start), self.end.max(other.end))
    }

    /// The covered text, or nothing when the range does not fit the text.
    pub fn slice(self, text: &str) -> &str {
        text.get(self.start..self.end).unwrap_or_default()
    }

    /// The same range counted in UTF-16 units, which is how JavaScript indexes text.
    #[must_use]
    pub fn to_utf16(self, text: &str) -> Self {
        let units = |end: usize| text.get(..end).unwrap_or(text).encode_utf16().count();
        Self::new(units(self.start), units(self.end))
    }
}

/// A part of the tree with its position.
///
/// Two located values are equal when the values are equal. Positions do not count, so a tree
/// equals the tree parsed from its formatted text.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Located<T> {
    /// The part itself.
    pub value: T,
    /// Where it stands in the text. Empty for a tree that was not parsed.
    #[serde(default)]
    pub span: Span,
}

impl<T> Located<T> {
    /// Attaches a position.
    pub const fn new(value: T, span: Span) -> Self {
        Self { value, span }
    }
}

impl<T> From<T> for Located<T> {
    fn from(value: T) -> Self {
        Self::new(value, Span::default())
    }
}

impl<T: PartialEq> PartialEq for Located<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T: Eq> Eq for Located<T> {}

#[cfg(test)]
mod tests {
    use super::Span;

    #[test]
    fn utf16_positions_match_javascript() {
        let text = "é😀x";
        assert_eq!(Span::new(2, 6).slice(text), "😀");
        assert_eq!(Span::new(2, 6).to_utf16(text), Span::new(1, 3));
        assert_eq!(Span::new(6, 7).to_utf16(text), Span::new(3, 4));
        assert_eq!(Span::new(1, 99).slice(text), "");
    }
}
