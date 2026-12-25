//! The certificate authority of one install, and the certificates it issues for intercepted hosts.
//!
//! - [`Authority`] is created once per install. Its certificate is public and lies in a folder.
//!   Its private key lives in a [`KeyStore`], which the application connects to the keychain of
//!   the system.
//! - [`LeafName`] is a checked host name or IP address that a certificate can be issued for.
//! - [`Authority::server_config`] gives the TLS settings that answer a client in place of a host.
//!
//! # The private key
//!
//! SECURITY: whoever holds this key can pretend to be any website to a computer that trusts the
//! authority. No function returns it, no error or debug text contains it, and it never reaches a
//! file. It is in the memory of this process while an [`Authority`] exists.
//!
//! # When something is missing
//!
//! The user may have told the system to trust the authority. So it is never replaced without being
//! asked: when the key or the certificate is missing, damaged or belongs to another one,
//! [`Authority::open_or_create`] fails and says which. [`Authority::replace`] starts over.
//!
//! # Cryptography
//!
//! AWS-LC through `aws-lc-rs`, the same as for connections to targets, and always passed on
//! explicitly. Every key is ECDSA on P-256, which all current clients accept and which takes well
//! under a millisecond to create.

mod authority;
mod cache;
mod certificate;
mod error;
mod folder;
mod key;
mod name;
mod server;
#[cfg(test)]
mod tests;

pub use authority::{Authority, Replaced};
pub use certificate::Fingerprint;
pub use error::{IssueError, OpenError};
pub use key::{KeyStore, KeyStoreError};
pub use name::{LeafName, NameError};
