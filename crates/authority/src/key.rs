//! Private keys, and where the one of the authority is kept.

use std::{error::Error, sync::Arc};

use aws_lc_rs::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _},
};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use rcgen::{PKCS_ECDSA_P256_SHA256, PublicKeyData, SignatureAlgorithm, SigningKey};

use rustls::{crypto::aws_lc_rs::sign::any_ecdsa_type, pki_types::PrivatePkcs8KeyDer};

use crate::OpenError;

/// Any error of a [`KeyStore`]. Its text must never contain the key.
pub type KeyStoreError = Box<dyn Error + Send + Sync>;

/// Keeps the private key of one authority, in the keychain of the system.
///
/// IMPORTANT: implement this only over the system keychain, or over memory in tests. It must
/// always use the same entry for the same certificate folder, and another entry for another
/// folder.
///
/// Calls may wait for a person who is asked to unlock the keychain.
pub trait KeyStore {
    /// Reads the key. `None` means that there is no entry, and nothing else: an authority is
    /// created then. A keychain that is locked or refuses must give an error.
    fn load(&self) -> Result<Option<Secret>, KeyStoreError>;

    /// Creates or replaces the entry.
    fn save(&self, key: &Secret, log: &dyn AccessLog) -> Result<(), KeyStoreError>;

    /// Removes the entry. Succeeds when there is none.
    fn remove(&self) -> Result<(), KeyStoreError>;
}

/// A private key, of the authority or of a leaf. It has no `Debug`, and no function that returns
/// the private half.
pub(crate) struct PrivateKey(EcdsaKeyPair);

impl PrivateKey {
    pub(crate) fn generate() -> Option<Self> {
        EcdsaKeyPair::generate(&ECDSA_P256_SHA256_ASN1_SIGNING)
            .map(Self)
            .ok()
    }

    /// Prepares the key for use in handshakes.
    pub(crate) fn for_handshakes(&self) -> Option<Arc<dyn rustls::sign::SigningKey>> {
        // `Document` clears its memory when it is dropped, and this only borrows from it.
        let document = self.0.to_pkcs8v1().ok()?;
        any_ecdsa_type(&PrivatePkcs8KeyDer::from(document.as_ref()).into()).ok()
    }

    pub(crate) fn load(
        keys: &dyn KeyStore,
        log: &dyn AccessLog,
    ) -> Result<Option<Self>, OpenError> {
        let Some(secret) = keys.load().map_err(OpenError::KeyStore)? else {
            return Ok(None);
        };
        secret
            .expose(AccessReason::Transform, log, |value| {
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, value)
            })
            .map(|key| Some(Self(key)))
            .map_err(|_| OpenError::KeyDamaged)
    }

    /// Stores the key and reads it back, so that a certificate is never published for a key that
    /// the keychain lost.
    pub(crate) fn save(&self, keys: &dyn KeyStore, log: &dyn AccessLog) -> Result<(), OpenError> {
        let label = Label::new("authority", "key").map_err(|_| OpenError::Cryptography)?;
        let value = self.0.to_pkcs8v1().map_err(|_| OpenError::Cryptography)?;
        let secret = Secret::new(label, value.as_ref().to_vec());
        keys.save(&secret, log).map_err(OpenError::KeyStore)?;
        match Self::load(keys, log) {
            Ok(Some(stored)) if stored.public() == self.public() => Ok(()),
            Ok(_) | Err(OpenError::KeyDamaged) => Err(OpenError::NotStored),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn public(&self) -> &[u8] {
        self.0.public_key().as_ref()
    }
}

impl PublicKeyData for PrivateKey {
    fn der_bytes(&self) -> &[u8] {
        self.public()
    }

    fn algorithm(&self) -> &'static SignatureAlgorithm {
        &PKCS_ECDSA_P256_SHA256
    }
}

impl SigningKey for PrivateKey {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rcgen::Error> {
        self.0
            .sign(&SystemRandom::new(), message)
            .map(|signature| signature.as_ref().to_vec())
            .map_err(|_| rcgen::Error::RingUnspecified)
    }
}
