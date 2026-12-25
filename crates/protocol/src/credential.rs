//! Proving who is on the other side of a connection.
//!
//! The app and the engine it started share a random credential. Neither ever sends it over the
//! connection. Each side proves that it knows the credential by hashing it together with random
//! values from both sides. A program that imitates the engine therefore learns nothing it could
//! use, and a recorded proof is worthless for the next connection.

use std::fmt;

use blake3::{Hash, Hasher};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use thiserror::Error;
use zeroize::Zeroizing;

const SIZE: usize = 32;
const PURPOSE: &str = "Rawbyte 2026 engine connection v1";

/// The operating system gave no random values, so no connection can be protected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("the operating system gave no random values")]
pub struct NoRandomness;

fn random() -> Result<[u8; SIZE], NoRandomness> {
    let mut bytes = [0; SIZE];
    getrandom::fill(&mut bytes).map_err(|_| NoRandomness)?;
    Ok(bytes)
}

fn read_hex<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; SIZE], D::Error> {
    let text = Zeroizing::new(String::deserialize(deserializer)?);
    // The text must never appear in the error, because it can be a credential.
    Hash::from_hex(text.as_bytes())
        .map(|hash| *hash.as_bytes())
        .map_err(|_| D::Error::custom("expected 64 hexadecimal digits"))
}

/// A secret that is good for one connection.
///
/// `Debug` never shows it, and its memory is cleared when it is dropped. It is serialized only in
/// the start message, which travels through the new engine's standard input, and in the welcome of
/// a connection that is already proven.
pub struct Credential(Zeroizing<[u8; SIZE]>);

impl Credential {
    /// Creates a random credential.
    pub fn generate() -> Result<Self, NoRandomness> {
        random().map(|bytes| Self(Zeroizing::new(bytes)))
    }

    /// Makes a second copy, for the other side.
    #[must_use]
    pub fn duplicate(&self) -> Self {
        Self(self.0.clone())
    }

    /// The text form as it travels, so that it can be searched for and removed from logs.
    pub fn reveal(&self) -> Zeroizing<String> {
        Zeroizing::new(Hash::from_bytes(*self.0).to_hex().as_str().to_owned())
    }

    /// Computes the proof of one side for one connection.
    fn prove(&self, side: Side, client: &Nonce, engine: &Nonce) -> Tag {
        let key = Zeroizing::new(blake3::derive_key(PURPOSE, &*self.0));
        let mut hasher = Hasher::new_keyed(&key);
        hasher.update(&[side as u8]);
        hasher.update(&crate::PROTOCOL.to_le_bytes());
        hasher.update(&client.0);
        hasher.update(&engine.0);
        Tag(hasher.finalize())
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credential")
    }
}

impl Serialize for Credential {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.reveal())
    }
}

impl<'de> Deserialize<'de> for Credential {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read_hex(deserializer).map(|bytes| Self(Zeroizing::new(bytes)))
    }
}

/// A random value that is used for one connection. It is not secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nonce([u8; SIZE]);

impl Nonce {
    /// Creates a random value.
    pub fn generate() -> Result<Self, NoRandomness> {
        random().map(Self)
    }
}

impl Serialize for Nonce {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&Hash::from_bytes(self.0).to_hex())
    }
}

impl<'de> Deserialize<'de> for Nonce {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read_hex(deserializer).map(Self)
    }
}

/// Which side a proof comes from. Without it, a proof could be sent back to its maker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Side {
    /// The program that connected.
    Client = 1,
    /// The program that listens.
    Engine = 2,
}

/// Shows that one side knows the credential, for one connection only.
///
/// SECURITY: two of them can only be compared through [`Tag::proves`], which takes the same time
/// wherever they differ.
#[derive(Clone, Copy, Debug)]
pub struct Tag(Hash);

impl Tag {
    /// Creates the proof of one side.
    pub fn new(credential: &Credential, side: Side, client: &Nonce, engine: &Nonce) -> Self {
        credential.prove(side, client, engine)
    }

    /// Checks a proof from the other side.
    pub fn proves(
        self,
        credential: &Credential,
        side: Side,
        client: &Nonce,
        engine: &Nonce,
    ) -> bool {
        // `blake3::Hash` compares in constant time.
        self.0 == credential.prove(side, client, engine).0
    }
}

impl Serialize for Tag {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_hex())
    }
}

impl<'de> Deserialize<'de> for Tag {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read_hex(deserializer).map(|bytes| Self(Hash::from_bytes(bytes)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Credential, Nonce, Side, Tag};

    #[test]
    fn a_proof_is_good_for_one_side_connection_and_credential() {
        let credential = Credential::generate().unwrap();
        let (client, engine) = (Nonce::generate().unwrap(), Nonce::generate().unwrap());
        let tag = Tag::new(&credential, Side::Client, &client, &engine);
        assert!(tag.proves(&credential, Side::Client, &client, &engine));

        let other = Nonce::generate().unwrap();
        assert!(!tag.proves(&credential, Side::Engine, &client, &engine));
        assert!(!tag.proves(&credential, Side::Client, &other, &engine));
        assert!(!tag.proves(&credential, Side::Client, &client, &other));
        assert!(!tag.proves(&credential, Side::Client, &engine, &client));
        let stranger = Credential::generate().unwrap();
        assert!(!tag.proves(&stranger, Side::Client, &client, &engine));
    }

    #[test]
    fn the_credential_appears_in_no_message_about_it() {
        let credential = Credential::generate().unwrap();
        let text = credential.reveal();
        assert_eq!(text.len(), 64);
        assert!(!format!("{credential:?} {credential:#?}").contains(text.as_str()));

        let damaged = format!("\"{}x\"", text.as_str());
        let error = serde_json::from_str::<Credential>(&damaged).unwrap_err();
        assert!(!format!("{error:?} {error}").contains(&text[..16]));
    }

    #[test]
    fn only_the_exact_form_is_read() {
        let text = Credential::generate().unwrap().reveal();
        for wrong in [
            String::new(),
            text[1..].to_owned(),
            format!("{}0", text.as_str()),
            format!("0x{}", &text[2..]),
            "\u{e9}".repeat(32),
        ] {
            let json = serde_json::to_string(&wrong).unwrap();
            assert!(serde_json::from_str::<Nonce>(&json).is_err(), "{wrong}");
        }
    }
}
