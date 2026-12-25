//! Hashes and message authentication codes.

use blake2::{Blake2b512, Blake2s256};
use data_encoding::{BASE64, HEXLOWER};
use hmac::{EagerHash, Hmac, KeyInit, Mac};
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512, Sha512_256};
use sha3::{Sha3_224, Sha3_256, Sha3_384, Sha3_512};

use super::{Builtin, Outcome, builtin, key};
use crate::{Args, Definition, Group, ParamKind, Sink, TransformError};

const BROKEN: &str = "Collisions are easy to make. Use it only to analyze systems that still do.";

pub(super) fn transforms() -> Vec<Builtin> {
    let hash = |name: &'static str, summary: &'static str| {
        with_format(Definition::new(name, Group::HashAndSignature, summary))
    };
    let code = |name: &'static str, summary: &'static str| {
        with_format(key::with_key(Definition::new(
            name,
            Group::HashAndSignature,
            summary,
        )))
    };
    vec![
        builtin(hash("md5", "MD5 hash").legacy(BROKEN), digest::<Md5>),
        builtin(hash("sha1", "SHA-1 hash").legacy(BROKEN), digest::<Sha1>),
        builtin(hash("sha224", "SHA-224 hash"), digest::<Sha224>),
        builtin(hash("sha256", "SHA-256 hash"), digest::<Sha256>),
        builtin(hash("sha384", "SHA-384 hash"), digest::<Sha384>),
        builtin(hash("sha512", "SHA-512 hash"), digest::<Sha512>),
        builtin(hash("sha512_256", "SHA-512/256 hash"), digest::<Sha512_256>),
        builtin(hash("sha3_224", "SHA3-224 hash"), digest::<Sha3_224>),
        builtin(hash("sha3_256", "SHA3-256 hash"), digest::<Sha3_256>),
        builtin(hash("sha3_384", "SHA3-384 hash"), digest::<Sha3_384>),
        builtin(hash("sha3_512", "SHA3-512 hash"), digest::<Sha3_512>),
        builtin(
            hash("blake2b", "BLAKE2b hash of 64 bytes"),
            digest::<Blake2b512>,
        ),
        builtin(
            hash("blake2s", "BLAKE2s hash of 32 bytes"),
            digest::<Blake2s256>,
        ),
        builtin(
            hash("blake3", "BLAKE3 hash of 32 bytes"),
            |args, input, output| put_formatted(args, blake3::hash(input).as_bytes(), output),
        ),
        builtin(
            code("hmac_md5", "HMAC with MD5").legacy("MD5 is broken. Use HMAC with SHA-256."),
            authenticate::<Md5>,
        ),
        builtin(
            code("hmac_sha1", "HMAC with SHA-1").legacy("SHA-1 is broken. Use HMAC with SHA-256."),
            authenticate::<Sha1>,
        ),
        builtin(
            code("hmac_sha256", "HMAC with SHA-256"),
            authenticate::<Sha256>,
        ),
        builtin(
            code("hmac_sha384", "HMAC with SHA-384"),
            authenticate::<Sha384>,
        ),
        builtin(
            code("hmac_sha512", "HMAC with SHA-512"),
            authenticate::<Sha512>,
        ),
    ]
}

/// Adds the parameter that [`put_formatted`] reads.
pub(super) fn with_format(definition: Definition) -> Definition {
    definition.optional(
        "format",
        ParamKind::choice(&["hex", "base64", "raw"]),
        "hex",
        "Form of the result",
    )
}

pub(super) fn put_formatted(args: &Args<'_>, bytes: &[u8], output: &mut Sink<'_>) -> Outcome {
    match args.text("format")? {
        "base64" => output.put(BASE64.encode(bytes).as_bytes()),
        "raw" => output.put(bytes),
        _ => output.put(HEXLOWER.encode(bytes).as_bytes()),
    }
}

fn digest<D: Digest>(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    put_formatted(args, &D::digest(input), output)
}

fn hmac_of<D: EagerHash>(key: &[u8], message: &[u8]) -> Result<Hmac<D>, TransformError> {
    let mut mac = Hmac::<D>::new_from_slice(key)
        .map_err(|_| TransformError::parameter("key", "has the wrong length"))?;
    mac.update(message);
    Ok(mac)
}

pub(super) fn hmac<D: EagerHash>(key: &[u8], message: &[u8]) -> Result<Vec<u8>, TransformError> {
    Ok(hmac_of::<D>(key, message)?.finalize().into_bytes().to_vec())
}

/// Checks a full-length code in constant time.
pub(super) fn check_hmac<D: EagerHash>(
    key: &[u8],
    message: &[u8],
    code: &[u8],
) -> Result<bool, TransformError> {
    Ok(hmac_of::<D>(key, message)?.verify_slice(code).is_ok())
}

fn authenticate<D: EagerHash>(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    put_formatted(args, &hmac::<D>(&key::read(args)?, input)?, output)
}
