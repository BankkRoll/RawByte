//! RSA, ECDSA and Ed25519 signatures.

use data_encoding::{BASE64, HEXLOWER_PERMISSIVE};
use ed25519_dalek::pkcs8::{DecodePrivateKey, DecodePublicKey};
use p256::ecdsa::signature::{SignatureEncoding, Signer, Verifier};
use rsa::{
    PrivateKey, PublicKey,
    pkcs1::{DecodeRsaPrivateKey, DecodeRsaPublicKey},
    pkcs1v15, pss,
    sha2::{Sha256, Sha384, Sha512},
};

use super::{Builtin, Outcome, builtin, hash};
use crate::{Args, Definition, Group, ParamKind, Sink, TransformError};

/// Signature algorithms, shared with JSON Web Tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Algorithm {
    Pkcs1Sha256,
    Pkcs1Sha384,
    Pkcs1Sha512,
    PssSha256,
    PssSha384,
    PssSha512,
    P256,
    P384,
    Ed25519,
}

const RSA: &[&str] = &[
    "pkcs1_sha256",
    "pkcs1_sha384",
    "pkcs1_sha512",
    "pss_sha256",
    "pss_sha384",
    "pss_sha512",
];
const CURVES: &[&str] = &["p256", "p384"];

const PRIVATE_KEY: &str = "is not a private key for this algorithm (PEM is expected)";
const PUBLIC_KEY: &str = "is not a public key for this algorithm (PEM is expected)";

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::HashAndSignature, summary)
    };
    let private = |definition: Definition| {
        definition.required(
            "key",
            ParamKind::Key,
            "Name of the secret that holds the private key",
        )
    };
    let public = |definition: Definition| {
        definition
            .required("public_key", ParamKind::Text, "Public key in PEM form")
            .required("signature", ParamKind::Text, "Signature in hex or Base64")
    };
    let rsa = |definition: Definition| {
        definition.optional(
            "algorithm",
            ParamKind::choice(RSA),
            "pkcs1_sha256",
            "Padding and hash",
        )
    };
    let curve = |definition: Definition| {
        definition
            .optional(
                "curve",
                ParamKind::choice(CURVES),
                "p256",
                "P-256 uses SHA-256, P-384 uses SHA-384",
            )
            .optional(
                "encoding",
                ParamKind::choice(&["der", "fixed"]),
                "der",
                "ASN.1 DER, or both numbers in a row as in JSON Web Tokens",
            )
    };
    let verdict = "Answers `valid` or `invalid`";
    vec![
        builtin(
            hash::with_format(rsa(private(define("rsa_sign", "Sign with RSA")))),
            |args, input, output| {
                let signature = sign(rsa_algorithm(args)?, args.bytes("key")?, input)?;
                hash::put_formatted(args, &signature, output)
            },
        ),
        builtin(
            rsa(public(define("rsa_verify", verdict))),
            |args, input, output| {
                put_verdict(
                    rsa_algorithm(args)?,
                    args,
                    &read_signature(args)?,
                    input,
                    output,
                )
            },
        ),
        builtin(
            hash::with_format(curve(private(define("ecdsa_sign", "Sign with ECDSA")))),
            ecdsa_sign,
        ),
        builtin(curve(public(define("ecdsa_verify", verdict))), ecdsa_verify),
        builtin(
            hash::with_format(private(define("ed25519_sign", "Sign with Ed25519"))),
            |args, input, output| {
                let signature = sign(Algorithm::Ed25519, args.bytes("key")?, input)?;
                hash::put_formatted(args, &signature, output)
            },
        ),
        builtin(
            public(define("ed25519_verify", verdict)),
            |args, input, output| {
                put_verdict(
                    Algorithm::Ed25519,
                    args,
                    &read_signature(args)?,
                    input,
                    output,
                )
            },
        ),
    ]
}

fn rsa_algorithm(args: &Args<'_>) -> Result<Algorithm, TransformError> {
    Ok(match args.text("algorithm")? {
        "pkcs1_sha384" => Algorithm::Pkcs1Sha384,
        "pkcs1_sha512" => Algorithm::Pkcs1Sha512,
        "pss_sha256" => Algorithm::PssSha256,
        "pss_sha384" => Algorithm::PssSha384,
        "pss_sha512" => Algorithm::PssSha512,
        _ => Algorithm::Pkcs1Sha256,
    })
}

fn curve(args: &Args<'_>) -> Result<Algorithm, TransformError> {
    Ok(if args.text("curve")? == "p384" {
        Algorithm::P384
    } else {
        Algorithm::P256
    })
}

fn private_key() -> TransformError {
    TransformError::parameter("key", PRIVATE_KEY)
}

fn public_key() -> TransformError {
    TransformError::parameter("public_key", PUBLIC_KEY)
}

fn signature_format() -> TransformError {
    TransformError::parameter("signature", "is not hex or Base64")
}

fn pem(bytes: &[u8], error: fn() -> TransformError) -> Result<&str, TransformError> {
    std::str::from_utf8(bytes)
        .map(str::trim)
        .map_err(|_| error())
}

fn rsa_private(key: &[u8]) -> Result<PrivateKey, TransformError> {
    let text = pem(key, private_key)?;
    PrivateKey::from_pkcs8_pem(text)
        .or_else(|_| PrivateKey::from_pkcs1_pem(text))
        .map_err(|_| private_key())
}

fn rsa_public(key: &[u8]) -> Result<PublicKey, TransformError> {
    let text = pem(key, public_key)?;
    PublicKey::from_public_key_pem(text)
        .or_else(|_| PublicKey::from_pkcs1_pem(text))
        .map_err(|_| public_key())
}

/// Signs `message`. ECDSA signatures have the fixed-length form.
pub(super) fn sign(
    algorithm: Algorithm,
    key: &[u8],
    message: &[u8],
) -> Result<Vec<u8>, TransformError> {
    fn finish<S: SignatureEncoding>(
        signer: &impl Signer<S>,
        message: &[u8],
    ) -> Result<Vec<u8>, TransformError> {
        signer
            .try_sign(message)
            .map(|signature| signature.to_vec())
            .map_err(|_| TransformError::parameter("key", "is too short for this algorithm"))
    }
    match algorithm {
        Algorithm::Pkcs1Sha256 => finish(
            &pkcs1v15::SigningKey::<Sha256>::new(rsa_private(key)?),
            message,
        ),
        Algorithm::Pkcs1Sha384 => finish(
            &pkcs1v15::SigningKey::<Sha384>::new(rsa_private(key)?),
            message,
        ),
        Algorithm::Pkcs1Sha512 => finish(
            &pkcs1v15::SigningKey::<Sha512>::new(rsa_private(key)?),
            message,
        ),
        Algorithm::PssSha256 => finish(&pss::SigningKey::<Sha256>::new(rsa_private(key)?), message),
        Algorithm::PssSha384 => finish(&pss::SigningKey::<Sha384>::new(rsa_private(key)?), message),
        Algorithm::PssSha512 => finish(&pss::SigningKey::<Sha512>::new(rsa_private(key)?), message),
        Algorithm::P256 => {
            let key = p256::ecdsa::SigningKey::from_pkcs8_pem(pem(key, private_key)?)
                .map_err(|_| private_key())?;
            finish::<p256::ecdsa::Signature>(&key, message)
        }
        Algorithm::P384 => {
            let key = p384::ecdsa::SigningKey::from_pkcs8_pem(pem(key, private_key)?)
                .map_err(|_| private_key())?;
            finish::<p384::ecdsa::Signature>(&key, message)
        }
        Algorithm::Ed25519 => {
            let key = ed25519_dalek::SigningKey::from_pkcs8_pem(pem(key, private_key)?)
                .map_err(|_| private_key())?;
            finish::<ed25519_dalek::Signature>(&key, message)
        }
    }
}

/// Checks a signature. ECDSA signatures have the fixed-length form.
pub(super) fn verify(
    algorithm: Algorithm,
    key: &[u8],
    message: &[u8],
    signature: &[u8],
) -> Result<bool, TransformError> {
    /// A signature of the wrong shape is invalid, not an error.
    fn finish<S: SignatureEncoding>(
        verifier: &impl Verifier<S>,
        message: &[u8],
        signature: &[u8],
    ) -> bool {
        S::try_from(signature).is_ok_and(|signature| verifier.verify(message, &signature).is_ok())
    }
    Ok(match algorithm {
        Algorithm::Pkcs1Sha256 => {
            let key = pkcs1v15::VerifyingKey::<Sha256>::new(rsa_public(key)?);
            finish(&key, message, signature)
        }
        Algorithm::Pkcs1Sha384 => {
            let key = pkcs1v15::VerifyingKey::<Sha384>::new(rsa_public(key)?);
            finish(&key, message, signature)
        }
        Algorithm::Pkcs1Sha512 => {
            let key = pkcs1v15::VerifyingKey::<Sha512>::new(rsa_public(key)?);
            finish(&key, message, signature)
        }
        // Signers choose different salt lengths, so the length is read from the signature.
        Algorithm::PssSha256 => {
            let key = pss::VerifyingKey::<Sha256>::new_with_auto_salt_len(rsa_public(key)?);
            finish(&key, message, signature)
        }
        Algorithm::PssSha384 => {
            let key = pss::VerifyingKey::<Sha384>::new_with_auto_salt_len(rsa_public(key)?);
            finish(&key, message, signature)
        }
        Algorithm::PssSha512 => {
            let key = pss::VerifyingKey::<Sha512>::new_with_auto_salt_len(rsa_public(key)?);
            finish(&key, message, signature)
        }
        Algorithm::P256 => {
            let key = p256::ecdsa::VerifyingKey::from_public_key_pem(pem(key, public_key)?)
                .map_err(|_| public_key())?;
            finish::<p256::ecdsa::Signature>(&key, message, signature)
        }
        Algorithm::P384 => {
            let key = p384::ecdsa::VerifyingKey::from_public_key_pem(pem(key, public_key)?)
                .map_err(|_| public_key())?;
            finish::<p384::ecdsa::Signature>(&key, message, signature)
        }
        Algorithm::Ed25519 => {
            let key = ed25519_dalek::VerifyingKey::from_public_key_pem(pem(key, public_key)?)
                .map_err(|_| public_key())?;
            finish::<ed25519_dalek::Signature>(&key, message, signature)
        }
    })
}

fn read_signature(args: &Args<'_>) -> Result<Vec<u8>, TransformError> {
    let text = args.bytes("signature")?.trim_ascii();
    HEXLOWER_PERMISSIVE
        .decode(text)
        .or_else(|_| BASE64.decode(text))
        .map_err(|_| signature_format())
}

fn put_verdict(
    algorithm: Algorithm,
    args: &Args<'_>,
    signature: &[u8],
    input: &[u8],
    output: &mut Sink<'_>,
) -> Outcome {
    let valid = verify(algorithm, args.bytes("public_key")?, input, signature)?;
    output.put(if valid { b"valid" } else { b"invalid" })
}

fn ecdsa_sign(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let algorithm = curve(args)?;
    let mut signature = sign(algorithm, args.bytes("key")?, input)?;
    if args.text("encoding")? == "der" {
        let der = match algorithm {
            Algorithm::P384 => p384::ecdsa::Signature::from_slice(&signature)
                .map(|signature| signature.to_der().as_bytes().to_vec()),
            _ => p256::ecdsa::Signature::from_slice(&signature)
                .map(|signature| signature.to_der().as_bytes().to_vec()),
        };
        signature = der.map_err(|_| private_key())?;
    }
    hash::put_formatted(args, &signature, output)
}

fn ecdsa_verify(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let algorithm = curve(args)?;
    let mut signature = read_signature(args)?;
    if args.text("encoding")? == "der" {
        let fixed = match algorithm {
            Algorithm::P384 => p384::ecdsa::Signature::from_der(&signature)
                .map(|signature| signature.to_bytes().to_vec()),
            _ => p256::ecdsa::Signature::from_der(&signature)
                .map(|signature| signature.to_bytes().to_vec()),
        };
        // An empty signature is never valid, so a damaged one is reported as invalid.
        signature = fixed.unwrap_or_default();
    }
    put_verdict(algorithm, args, &signature, input, output)
}
