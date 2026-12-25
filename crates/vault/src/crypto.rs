//! Turns a passphrase into a key, and encrypts the content of the vault with it.

use argon2::{Algorithm, Argon2, Block, Params, Version};
use aws_lc_rs::{
    aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey},
    hkdf::{self, HKDF_SHA256},
    rand,
};
use zeroize::Zeroizing;

use crate::VaultError;

/// Fewest characters of a passphrase.
pub const MIN_PASSPHRASE_CHARACTERS: usize = 12;

/// Largest passphrase in bytes.
pub const MAX_PASSPHRASE_BYTES: usize = 1024;

const MAGIC: &[u8; 16] = b"RAWBYTE VAULT 1\n";
const KEY_BYTES: usize = 32;
const SALT_BYTES: usize = 32;
const TAG_BYTES: usize = 16;
const LABEL: &[u8] = b"rawbyte vault";

/// Accepted costs. Below them a guess is too cheap (the lower ends are the weakest setting that
/// OWASP recommends), and above them a changed file could exhaust this computer.
const MEMORY_KIB: std::ops::RangeInclusive<u32> = 19 * 1024..=512 * 1024;
const PASSES: std::ops::RangeInclusive<u32> = 2..=10;
const LANES: std::ops::RangeInclusive<u32> = 1..=8;

/// Four times the memory that RFC 9106 recommends for ordinary computers.
#[cfg(not(test))]
const NEW_COST: [u32; 3] = [256 * 1024, 3, 4];

/// The cheapest accepted setting, because tests derive many keys.
#[cfg(test)]
const NEW_COST: [u32; 3] = [19 * 1024, 2, 1];

/// A key that is wiped when it is dropped.
pub(crate) type KeyBytes = Zeroizing<[u8; KEY_BYTES]>;

/// The readable start of the file: how the passphrase becomes a key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Header {
    memory_kib: u32,
    passes: u32,
    lanes: u32,
    salt: [u8; SALT_BYTES],
}

impl Header {
    pub(crate) const BYTES: usize = MAGIC.len() + 12 + SALT_BYTES;

    pub(crate) fn new() -> Result<Self, VaultError> {
        let [memory_kib, passes, lanes] = NEW_COST;
        Ok(Self {
            memory_kib,
            passes,
            lanes,
            salt: random()?,
        })
    }

    pub(crate) fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        let parts = [
            &MAGIC[..],
            &self.memory_kib.to_le_bytes(),
            &self.passes.to_le_bytes(),
            &self.lanes.to_le_bytes(),
            &self.salt,
        ]
        .concat();
        for (to, from) in bytes.iter_mut().zip(parts) {
            *to = from;
        }
        bytes
    }

    /// Splits a file into its header and the encrypted rest.
    pub(crate) fn read(content: &[u8]) -> Result<(Self, &[u8]), VaultError> {
        fn parse(content: &[u8]) -> Option<(Header, &[u8])> {
            let rest = content.strip_prefix(MAGIC)?;
            let (memory_kib, rest) = rest.split_first_chunk()?;
            let (passes, rest) = rest.split_first_chunk()?;
            let (lanes, rest) = rest.split_first_chunk()?;
            let (salt, rest) = rest.split_first_chunk()?;
            let header = Header {
                memory_kib: u32::from_le_bytes(*memory_kib),
                passes: u32::from_le_bytes(*passes),
                lanes: u32::from_le_bytes(*lanes),
                salt: *salt,
            };
            Some((header, rest))
        }
        parse(content).ok_or(VaultError::Damaged)
    }

    /// Derives the key of the vault.
    ///
    /// SECURITY: the limits are checked before any memory is taken, because someone may have
    /// changed the file.
    pub(crate) fn derive(&self, passphrase: &[u8]) -> Result<KeyBytes, VaultError> {
        let is_accepted = MEMORY_KIB.contains(&self.memory_kib)
            && PASSES.contains(&self.passes)
            && LANES.contains(&self.lanes);
        if !is_accepted {
            return Err(VaultError::Damaged);
        }
        let failed = |_| VaultError::Encryption("the passphrase could not be used");
        let params = Params::new(self.memory_kib, self.passes, self.lanes, Some(KEY_BYTES))
            .map_err(failed)?;
        let mut memory = Vec::new();
        memory
            .try_reserve_exact(params.block_count())
            .map_err(|_| VaultError::Encryption("there is not enough free memory"))?;
        memory.resize(params.block_count(), Block::default());
        // It leads to the key without the cost, so it is wiped.
        let mut memory = Zeroizing::new(memory);
        let mut key = KeyBytes::default();
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into_with_memory(
                passphrase,
                &self.salt,
                &mut *key,
                memory.as_mut_slice(),
            )
            .map_err(failed)?;
        Ok(key)
    }
}

/// Checks a new passphrase. An existing one is only tried.
pub(crate) fn check_new(passphrase: &[u8]) -> Result<(), VaultError> {
    let text = std::str::from_utf8(passphrase)
        .map_err(|_| VaultError::InvalidPassphrase("it is not valid text"))?;
    if text.chars().count() < MIN_PASSPHRASE_CHARACTERS {
        Err(VaultError::InvalidPassphrase(
            "it is shorter than 12 characters",
        ))
    } else if text.len() > MAX_PASSPHRASE_BYTES {
        Err(VaultError::InvalidPassphrase(
            "it is longer than 1024 bytes",
        ))
    } else {
        Ok(())
    }
}

fn random<const N: usize>() -> Result<[u8; N], VaultError> {
    let mut bytes = [0; N];
    rand::fill(&mut bytes)
        .map_err(|_| VaultError::Encryption("the system gave no random bytes"))?;
    Ok(bytes)
}

struct KeySize;

impl hkdf::KeyType for KeySize {
    fn len(&self) -> usize {
        KEY_BYTES
    }
}

fn cipher(key: &KeyBytes, salt: &[u8]) -> Result<LessSafeKey, VaultError> {
    let mut once = KeyBytes::default();
    hkdf::Salt::new(HKDF_SHA256, salt)
        .extract(&**key)
        .expand(&[LABEL], KeySize)
        .and_then(|output| output.fill(&mut *once))
        .and_then(|()| UnboundKey::new(&CHACHA20_POLY1305, &*once))
        .map(LessSafeKey::new)
        .map_err(|_| VaultError::Encryption("a key could not be used"))
}

/// The nonce is always zero, because every key is used for one message.
fn nonce() -> Nonce {
    Nonce::assume_unique_for_key([0; 12])
}

/// Encrypts the content with a key of its own, and binds it to the header.
pub(crate) fn seal(key: &KeyBytes, header: &[u8], plain: &[u8]) -> Result<Vec<u8>, VaultError> {
    seal_with(random()?, key, header, plain)
}

fn seal_with(
    salt: [u8; SALT_BYTES],
    key: &KeyBytes,
    header: &[u8],
    plain: &[u8],
) -> Result<Vec<u8>, VaultError> {
    // Encrypted in place, so no other copy of the content is made here.
    let mut content = Vec::with_capacity(plain.len().saturating_add(TAG_BYTES));
    content.extend_from_slice(plain);
    cipher(key, &salt)?
        .seal_in_place_append_tag(nonce(), Aad::from(header), &mut content)
        .map_err(|_| VaultError::Encryption("the vault could not be encrypted"))?;
    Ok([&salt[..], &content].concat())
}

/// Decrypts the content. `None` means another key or a changed file.
pub(crate) fn unseal(
    key: &KeyBytes,
    header: &[u8],
    sealed: &[u8],
) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
    let Some((salt, body)) = sealed.split_first_chunk::<SALT_BYTES>() else {
        return Ok(None);
    };
    let mut plain = Zeroizing::new(body.to_vec());
    let Ok(size) = cipher(key, salt)?
        .open_in_place(nonce(), Aad::from(header), &mut plain)
        .map(|plain| plain.len())
    else {
        return Ok(None);
    };
    plain.truncate(size);
    Ok(Some(plain))
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::{Header, KeyBytes, seal_with, unseal};
    use crate::VaultError;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().fold(String::new(), |mut text, byte| {
            write!(text, "{byte:02x}").unwrap();
            text
        })
    }

    #[test]
    fn known_answers() {
        // Made with argon2-cffi and the Python package `cryptography`.
        let header = Header {
            memory_kib: 256 * 1024,
            passes: 3,
            lanes: 4,
            salt: [7; 32],
        };
        let key = header.derive(b"correct horse battery").unwrap();
        assert_eq!(
            hex(&*key),
            "024d266b9f18dea76f82111453b9dd25dd5def937ba933b5cd3e692c3c31308f"
        );
        let key = KeyBytes::new([1; 32]);
        let sealed = seal_with([2; 32], &key, b"header", b"content").unwrap();
        assert_eq!(
            hex(&sealed[32..]),
            "4674e29d298a87b0c93258a8853653a8a537f5d4161065"
        );
        let opened = unseal(&key, b"header", &sealed).unwrap().unwrap();
        assert_eq!(&**opened, b"content");
    }

    #[test]
    fn costs_outside_the_limits_are_refused_at_once() {
        let good = Header {
            memory_kib: 19 * 1024,
            passes: 2,
            lanes: 1,
            salt: [0; 32],
        };
        assert!(good.derive(b"x").is_ok());
        for (memory_kib, passes, lanes) in [
            (19 * 1024 - 1, 2, 1),
            (512 * 1024 + 1, 2, 1),
            (u32::MAX, 2, 1),
            (19 * 1024, 1, 1),
            (19 * 1024, 11, 1),
            (19 * 1024, u32::MAX, 1),
            (19 * 1024, 2, 0),
            (19 * 1024, 2, 9),
        ] {
            let header = Header {
                memory_kib,
                passes,
                lanes,
                ..good
            };
            assert!(matches!(header.derive(b"x"), Err(VaultError::Damaged)));
        }
    }
}
