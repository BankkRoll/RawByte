//! Why the authority could not be used.

use std::io;

use rawbyte_core::{CommandError, ErrorCode};
use thiserror::Error;

use crate::KeyStoreError;

/// Why the authority could not be opened, created, replaced or removed.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum OpenError {
    /// There is a certificate, but no private key for it.
    #[error("the private key of the certificate authority is missing from the keychain")]
    KeyMissing,
    /// The stored private key cannot be read.
    #[error("the private key of the certificate authority is damaged")]
    KeyDamaged,
    /// There is a private key, but no certificate for it.
    #[error("the certificate of the certificate authority is missing")]
    CertificateMissing,
    /// The certificate cannot be read, was changed, or is not one that this crate makes.
    #[error("the certificate of the certificate authority is damaged")]
    CertificateDamaged,
    /// The certificate belongs to another private key.
    #[error("the certificate and the private key of the certificate authority do not match")]
    Mismatch,
    /// The certificate has expired.
    #[error("the certificate authority has expired")]
    Expired,
    /// Another process is opening the same authority and did not finish in time.
    #[error("another Rawbyte process is using the certificate authority")]
    Busy,
    /// The keychain failed. The source is the error of the [`crate::KeyStore`].
    #[error("the keychain could not be used for the certificate authority")]
    KeyStore(#[source] KeyStoreError),
    /// The keychain accepted the key, but did not give the same one back.
    #[error("the keychain did not keep the private key of the certificate authority")]
    NotStored,
    /// The certificate folder could not be read or written.
    #[error("the folder of the certificate authority could not be used")]
    Folder(#[from] io::Error),
    /// Creating a key or a signature failed.
    #[error("the certificate authority could not be created")]
    Cryptography,
}

impl OpenError {
    /// Whether [`crate::Authority::replace`] is the way out. Ask the user first, because every
    /// browser and system that trusts the old authority has to be set up again.
    pub const fn needs_replacement(&self) -> bool {
        matches!(
            self,
            Self::KeyMissing
                | Self::KeyDamaged
                | Self::CertificateMissing
                | Self::CertificateDamaged
                | Self::Mismatch
                | Self::Expired
        )
    }
}

impl From<&OpenError> for CommandError {
    fn from(error: &OpenError) -> Self {
        let code = match error {
            OpenError::Busy => ErrorCode::Conflict,
            _ => ErrorCode::Internal,
        };
        let reply = Self::before_send(code, error.to_string());
        if error.needs_replacement() {
            reply.with_next("Create a new certificate authority, then trust it again.")
        } else {
            reply
        }
    }
}

/// Why no certificate was issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum IssueError {
    /// The clock is before or after the lifetime of the authority.
    #[error("the certificate authority is not valid at the current time of this computer")]
    OutsideValidity,
    /// Creating a key or a signature failed.
    #[error("the certificate could not be created")]
    Cryptography,
}
