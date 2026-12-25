//! Secret values that cannot be printed by accident, and removal of secrets from text.
//!
//! - [`Secret`] holds one value, shows only its label, and clears its memory when dropped.
//! - [`Redactor`] replaces known secrets in any bytes, including their common encodings.
//!
//! A [`Secret`] cannot be printed, stored or copied:
//!
//! ```compile_fail,E0277
//! # fn show(secret: rawbyte_secrets::Secret) {
//! println!("{secret}");
//! # }
//! ```
//!
//! ```compile_fail,E0277
//! # fn store(secret: rawbyte_secrets::Secret) {
//! let _ = serde_json::to_string(&secret);
//! # }
//! ```
//!
//! ```compile_fail,E0599
//! # fn copy(secret: rawbyte_secrets::Secret) {
//! let _ = secret.clone();
//! # }
//! ```
//!
//! ```compile_fail,E0369
//! # fn compare(a: rawbyte_secrets::Secret, b: rawbyte_secrets::Secret) {
//! let _ = a == b;
//! # }
//! ```

mod redact;
mod secret;
mod view;

pub use redact::Redactor;
pub use secret::{AccessLog, AccessReason, Label, LabelError, Secret};
