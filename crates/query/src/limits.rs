//! The largest accepted query.
//!
//! Queries also come from agents, shared files and outside programs, so every cost is bounded.

/// Longest query, in bytes. The formatted form of a query also stays within it.
pub const MAX_LENGTH: usize = 8 * 1024;

/// Most parentheses and minus signs around one term.
pub const MAX_DEPTH: usize = 32;

/// Most terms, counting each entry of a list.
pub const MAX_TERMS: usize = 256;

/// Longest regular expression, in bytes.
pub const MAX_PATTERN_LENGTH: usize = 1000;

/// Most regular expressions in one query.
pub const MAX_PATTERNS: usize = 16;

/// Most memory for one compiled regular expression, in bytes.
pub const MAX_PATTERN_MEMORY: usize = 1024 * 1024;

/// Deepest nesting inside a regular expression.
pub const MAX_PATTERN_DEPTH: u32 = 50;

/// Largest `limit`.
pub const MAX_RESULTS: u32 = 100_000;

/// Largest number, size in bytes or duration in milliseconds. JavaScript holds it exactly.
pub const MAX_NUMBER: u64 = (1 << 53) - 1;

/// Most problems reported at once.
pub const MAX_PROBLEMS: usize = 20;

/// Most suggestions returned at once.
pub const MAX_SUGGESTIONS: usize = 100;
