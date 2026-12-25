//! AES and `ChaCha20` with a key the user provides.

use aes::{
    Aes128, Aes192, Aes256,
    cipher::{
        BlockModeDecrypt, BlockModeEncrypt, KeyInit, KeyIvInit, StreamCipher,
        block_padding::{NoPadding, Pkcs7},
    },
};
use aes_gcm::{
    AesGcm,
    aead::{Aead, Nonce, Payload, consts::U12},
};
use chacha20::ChaCha20;
use chacha20poly1305::{ChaCha20Poly1305, XChaCha20Poly1305};
use ctr::Ctr128BE;
use zeroize::Zeroizing;

use super::{Builtin, Outcome, builtin, key};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

const KEY_LENGTH: &str = "has the wrong length for this cipher";
const IV_LENGTH: &str = "must be 16 bytes, written as 32 hexadecimal digits";
/// Also covers a wrong key, because the two cannot be told apart.
const REJECTED: TransformError =
    TransformError::input("decryption failed: the key, a parameter or the data is wrong");

#[expect(
    clippy::too_many_lines,
    reason = "a flat table is easiest to read in one piece"
)]
pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        key::with_key(Definition::new(name, Group::Encryption, summary))
    };
    let iv = |definition: Definition| {
        definition.required("iv", ParamKind::Text, "Initial value of 16 bytes in hex")
    };
    let padded = |definition: Definition| {
        definition.optional(
            "padding",
            ParamKind::choice(&["pkcs7", "none"]),
            "pkcs7",
            "Without padding, the length must be a multiple of 16 bytes",
        )
    };
    let sealed = |definition: Definition| {
        definition
            .required(
                "nonce",
                ParamKind::Text,
                "Nonce in hex, used only once per key",
            )
            .optional(
                "associated",
                ParamKind::Text,
                "",
                "Extra data that is authenticated only",
            )
    };
    let ecb = "Equal blocks stay visible. Use it only to analyze systems that still do.";
    vec![
        builtin(
            padded(iv(define(
                "aes_cbc_encrypt",
                "Encrypt with AES in CBC mode",
            )))
            .undone_by("aes_cbc_decrypt"),
            cbc_encrypt,
        ),
        builtin(
            padded(iv(define("aes_cbc_decrypt", "Decrypt AES in CBC mode")))
                .accepts(Accepts::Format)
                .undone_by("aes_cbc_encrypt"),
            cbc_decrypt,
        ),
        builtin(
            padded(define("aes_ecb_encrypt", "Encrypt with AES in ECB mode"))
                .undone_by("aes_ecb_decrypt")
                .legacy(ecb),
            ecb_encrypt,
        ),
        builtin(
            padded(define("aes_ecb_decrypt", "Decrypt AES in ECB mode"))
                .accepts(Accepts::Format)
                .undone_by("aes_ecb_encrypt")
                .legacy(ecb),
            ecb_decrypt,
        ),
        builtin(
            iv(define("aes_ctr_encrypt", "Encrypt with AES in CTR mode"))
                .undone_by("aes_ctr_decrypt"),
            aes_ctr,
        ),
        builtin(
            iv(define("aes_ctr_decrypt", "Decrypt AES in CTR mode")).undone_by("aes_ctr_encrypt"),
            aes_ctr,
        ),
        builtin(
            sealed(define(
                "aes_gcm_encrypt",
                "Encrypt with AES in GCM mode and append the 16-byte tag",
            ))
            .undone_by("aes_gcm_decrypt"),
            |args, input, output| gcm(args, input, output, true),
        ),
        builtin(
            sealed(define(
                "aes_gcm_decrypt",
                "Check the tag and decrypt AES in GCM mode",
            ))
            .accepts(Accepts::Format)
            .undone_by("aes_gcm_encrypt"),
            |args, input, output| gcm(args, input, output, false),
        ),
        builtin(
            sealed(define(
                "chacha20_poly1305_encrypt",
                "Encrypt with ChaCha20-Poly1305 and append the 16-byte tag",
            ))
            .undone_by("chacha20_poly1305_decrypt"),
            |args, input, output| chacha20_poly1305(args, input, output, true),
        ),
        builtin(
            sealed(define(
                "chacha20_poly1305_decrypt",
                "Check the tag and decrypt ChaCha20-Poly1305",
            ))
            .accepts(Accepts::Format)
            .undone_by("chacha20_poly1305_encrypt"),
            |args, input, output| chacha20_poly1305(args, input, output, false),
        ),
        builtin(
            stream(define(
                "chacha20_encrypt",
                "Encrypt with ChaCha20 without a tag",
            ))
            .undone_by("chacha20_decrypt"),
            chacha20,
        ),
        builtin(
            stream(define("chacha20_decrypt", "Decrypt ChaCha20 without a tag"))
                .undone_by("chacha20_encrypt"),
            chacha20,
        ),
    ]
}

fn stream(definition: Definition) -> Definition {
    definition.required("nonce", ParamKind::Text, "Nonce of 12 bytes in hex")
}

const fn key_length() -> TransformError {
    TransformError::Parameter {
        name: std::borrow::Cow::Borrowed("key"),
        reason: KEY_LENGTH,
    }
}

fn is_padded(args: &Args<'_>) -> Result<bool, TransformError> {
    Ok(args.text("padding")? != "none")
}

fn check_blocks(input: &[u8]) -> Outcome {
    if input.len().is_multiple_of(16) {
        Ok(())
    } else {
        Err(TransformError::input(
            "without padding, the length must be a multiple of 16 bytes",
        ))
    }
}

fn encrypt_blocks(
    mode: impl BlockModeEncrypt,
    args: &Args<'_>,
    input: &[u8],
    output: &mut Sink<'_>,
) -> Outcome {
    if is_padded(args)? {
        output.put(&mode.encrypt_padded_vec::<Pkcs7>(input))
    } else {
        check_blocks(input)?;
        output.put(&mode.encrypt_padded_vec::<NoPadding>(input))
    }
}

fn decrypt_blocks(
    mode: impl BlockModeDecrypt,
    args: &Args<'_>,
    input: &[u8],
    output: &mut Sink<'_>,
) -> Outcome {
    let plain = if is_padded(args)? {
        mode.decrypt_padded_vec::<Pkcs7>(input)
    } else {
        check_blocks(input)?;
        mode.decrypt_padded_vec::<NoPadding>(input)
    };
    output.put(&Zeroizing::new(plain.map_err(|_| REJECTED)?))
}

fn iv(args: &Args<'_>) -> Result<Vec<u8>, TransformError> {
    let iv = args.hex("iv")?;
    if iv.len() == 16 {
        Ok(iv)
    } else {
        Err(TransformError::parameter("iv", IV_LENGTH))
    }
}

/// Runs `$run` with the cipher type that fits the length of the key.
macro_rules! by_key_length {
    ($key:expr, $cipher:ident => $run:expr) => {
        match $key.len() {
            16 => {
                type $cipher = Aes128;
                $run
            }
            24 => {
                type $cipher = Aes192;
                $run
            }
            32 => {
                type $cipher = Aes256;
                $run
            }
            _ => Err(key_length()),
        }
    };
}

fn cbc_encrypt(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let (key, iv) = (key::read(args)?, iv(args)?);
    by_key_length!(key, Cipher => {
        let mode = cbc::Encryptor::<Cipher>::new_from_slices(&key, &iv).map_err(|_| key_length())?;
        encrypt_blocks(mode, args, input, output)
    })
}

fn cbc_decrypt(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let (key, iv) = (key::read(args)?, iv(args)?);
    by_key_length!(key, Cipher => {
        let mode = cbc::Decryptor::<Cipher>::new_from_slices(&key, &iv).map_err(|_| key_length())?;
        decrypt_blocks(mode, args, input, output)
    })
}

fn ecb_encrypt(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let key = key::read(args)?;
    by_key_length!(key, Cipher => {
        let mode = ecb::Encryptor::<Cipher>::new_from_slice(&key).map_err(|_| key_length())?;
        encrypt_blocks(mode, args, input, output)
    })
}

fn ecb_decrypt(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let key = key::read(args)?;
    by_key_length!(key, Cipher => {
        let mode = ecb::Decryptor::<Cipher>::new_from_slice(&key).map_err(|_| key_length())?;
        decrypt_blocks(mode, args, input, output)
    })
}

fn apply_stream(mut cipher: impl StreamCipher, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut data = Zeroizing::new(input.to_vec());
    cipher
        .try_apply_keystream(&mut data)
        .map_err(|_| TransformError::input("the input is too long for one nonce"))?;
    output.put(&data)
}

fn aes_ctr(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let (key, iv) = (key::read(args)?, iv(args)?);
    by_key_length!(key, Cipher => {
        let cipher = Ctr128BE::<Cipher>::new_from_slices(&key, &iv).map_err(|_| key_length())?;
        apply_stream(cipher, input, output)
    })
}

fn chacha20(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let (key, nonce) = (key::read(args)?, args.hex("nonce")?);
    if key.len() != 32 {
        return Err(key_length());
    }
    let cipher = ChaCha20::new_from_slices(&key, &nonce)
        .map_err(|_| TransformError::parameter("nonce", "must be 12 bytes"))?;
    apply_stream(cipher, input, output)
}

fn authenticated<C: Aead + KeyInit>(
    args: &Args<'_>,
    input: &[u8],
    output: &mut Sink<'_>,
    encrypt: bool,
) -> Outcome {
    let cipher = C::new_from_slice(&key::read(args)?).map_err(|_| key_length())?;
    let nonce = args.hex("nonce")?;
    let nonce = <&Nonce<C>>::try_from(nonce.as_slice())
        .map_err(|_| TransformError::parameter("nonce", "has the wrong length for this cipher"))?;
    let payload = Payload {
        msg: input,
        aad: args.bytes("associated")?,
    };
    let result = if encrypt {
        cipher
            .encrypt(nonce, payload)
            .map_err(|_| TransformError::input("the input is too long for one nonce"))
    } else {
        cipher.decrypt(nonce, payload).map_err(|_| REJECTED)
    };
    output.put(&Zeroizing::new(result?))
}

fn gcm(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>, encrypt: bool) -> Outcome {
    by_key_length!(key::read(args)?, Cipher => {
        authenticated::<AesGcm<Cipher, U12>>(args, input, output, encrypt)
    })
}

/// A nonce of 24 bytes selects the extended variant, `XChaCha20`.
fn chacha20_poly1305(
    args: &Args<'_>,
    input: &[u8],
    output: &mut Sink<'_>,
    encrypt: bool,
) -> Outcome {
    if args.hex("nonce")?.len() == 24 {
        authenticated::<XChaCha20Poly1305>(args, input, output, encrypt)
    } else {
        authenticated::<ChaCha20Poly1305>(args, input, output, encrypt)
    }
}
