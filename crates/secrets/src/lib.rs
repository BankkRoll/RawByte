//! Secret values that cannot be printed by accident, and removal of secrets from text.
//!
//! - [`Secret`] holds one value, shows only its label, and clears its memory when dropped.
//! - [`Redactor`] replaces known secrets in any bytes, including their common encodings.

mod redact;
mod secret;

pub use redact::Redactor;
pub use secret::{AccessLog, AccessReason, Label, LabelError, Secret};
