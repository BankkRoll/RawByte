//! JSON Web Tokens (RFC 7519) in their compact form.

use data_encoding::BASE64URL_NOPAD;
use sha2::{Sha256, Sha384, Sha512};
use zeroize::Zeroizing;

use super::{
    Builtin, Outcome, builtin, encoding, hash,
    node::{check_json, put_json_text},
    signature::{self, Algorithm},
    utf8,
};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

const ALGORITHMS: &[&str] = &[
    "HS256", "HS384", "HS512", "RS256", "RS384", "RS512", "PS256", "PS384", "PS512", "ES256",
    "ES384", "EdDSA",
];
const NOT_A_TOKEN: TransformError =
    TransformError::input("a token has three Base64URL parts joined by dots");

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::StructuredData, summary)
    };
    let algorithm = |definition: Definition| {
        definition.optional(
            "algorithm",
            ParamKind::choice(ALGORITHMS),
            "HS256",
            "Signature algorithm",
        )
    };
    vec![
        builtin(
            define(
                "jwt_decode",
                "Show the header and payload of a token without checking its signature",
            )
            .alias("jwt")
            .accepts(Accepts::Format),
            decode,
        ),
        builtin(
            algorithm(
                define("jwt_sign", "Make a signed token from a payload").required(
                    "key",
                    ParamKind::Key,
                    "Name of the secret that holds the HMAC key or the private key in PEM form",
                ),
            )
            .optional(
                "header",
                ParamKind::Text,
                "",
                "Exact header. Empty means the algorithm and type only",
            ),
            sign,
        ),
        builtin(
            algorithm(
                define(
                    "jwt_verify",
                    "Answers `valid` or `invalid` for the signature. Dates are not checked",
                )
                .accepts(Accepts::Format)
                .required(
                    "key",
                    ParamKind::Key,
                    "Name of the secret that holds the HMAC key or the public key in PEM form",
                ),
            ),
            verify,
        ),
    ]
}

struct Token<'t> {
    /// Header and payload with the dot between them, as they were signed.
    signed: &'t [u8],
    header: Zeroizing<Vec<u8>>,
    payload: Zeroizing<Vec<u8>>,
    signature: &'t [u8],
}

fn split(input: &[u8]) -> Result<Token<'_>, TransformError> {
    let input = input.trim_ascii();
    let dots: Vec<usize> = input
        .iter()
        .enumerate()
        .filter_map(|(at, &byte)| (byte == b'.').then_some(at))
        .take(3)
        .collect();
    let &[first, second] = dots.as_slice() else {
        return Err(NOT_A_TOKEN);
    };
    let part = |start: usize, end: usize| input.get(start..end).unwrap_or_default();
    let decoded = |start: usize, end: usize| {
        BASE64URL_NOPAD
            .decode(part(start, end))
            .map(Zeroizing::new)
            .map_err(|error| {
                TransformError::input_at(
                    "a part of the token is not valid Base64URL",
                    start.saturating_add(error.position),
                )
            })
    };
    Ok(Token {
        signed: part(0, second),
        header: decoded(0, first)?,
        payload: decoded(first.saturating_add(1), second)?,
        signature: part(second.saturating_add(1), input.len()),
    })
}

fn decode(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let token = split(input)?;
    check_json(&token.header)
        .and_then(|()| utf8(&token.header).map(drop))
        .map_err(|_| TransformError::input("the header of the token is not JSON"))?;
    output.put(b"{\"header\":")?;
    output.put(&token.header)?;
    output.put(b",\"payload\":")?;
    match utf8(&token.payload) {
        Ok(_) if check_json(&token.payload).is_ok() => output.put(&token.payload)?,
        Ok(text) => put_json_text(text, output)?,
        Err(_) => {
            output.put(b"{\"$bytes\":\"")?;
            encoding::encode(&data_encoding::HEXLOWER, &token.payload, output)?;
            output.put(b"\"}")?;
        }
    }
    output.put(b",\"signature\":")?;
    let signature = utf8(token.signature)
        .map_err(|_| TransformError::input("the signature of the token is not Base64URL"))?;
    put_json_text(signature, output)?;
    output.put(b"}")
}

fn asymmetric(name: &str) -> Option<Algorithm> {
    Some(match name {
        "RS256" => Algorithm::Pkcs1Sha256,
        "RS384" => Algorithm::Pkcs1Sha384,
        "RS512" => Algorithm::Pkcs1Sha512,
        "PS256" => Algorithm::PssSha256,
        "PS384" => Algorithm::PssSha384,
        "PS512" => Algorithm::PssSha512,
        "ES256" => Algorithm::P256,
        "ES384" => Algorithm::P384,
        "EdDSA" => Algorithm::Ed25519,
        _ => return None,
    })
}

fn authenticate(name: &str, key: &[u8], message: &[u8]) -> Result<Vec<u8>, TransformError> {
    match name {
        "HS384" => hash::hmac::<Sha384>(key, message),
        "HS512" => hash::hmac::<Sha512>(key, message),
        _ => hash::hmac::<Sha256>(key, message),
    }
}

fn sign(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let algorithm = args.text("algorithm")?;
    let key = args.bytes("key")?;
    let mut message = Sink::new(*output.budget());
    match args.bytes("header")? {
        b"" => {
            let header = format!("{{\"alg\":\"{algorithm}\",\"typ\":\"JWT\"}}");
            encoding::encode(&BASE64URL_NOPAD, header.as_bytes(), &mut message)?;
        }
        header => encoding::encode(&BASE64URL_NOPAD, header, &mut message)?,
    }
    message.put(b".")?;
    encoding::encode(&BASE64URL_NOPAD, input, &mut message)?;
    let message = message.into_bytes();
    let signature = match asymmetric(algorithm) {
        Some(algorithm) => signature::sign(algorithm, key, &message)?,
        None => authenticate(algorithm, key, &message)?,
    };
    output.put(&message)?;
    output.put(b".")?;
    encoding::encode(&BASE64URL_NOPAD, &signature, output)
}

// SECURITY: the algorithm comes from the caller and never from the token. A token that picks its
// own algorithm could turn a public key into an HMAC key.
fn verify(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let algorithm = args.text("algorithm")?;
    let key = args.bytes("key")?;
    let token = split(input)?;
    // A signature that cannot be decoded is empty here, and an empty one is never valid.
    let signature = BASE64URL_NOPAD.decode(token.signature).unwrap_or_default();
    let valid = if let Some(algorithm) = asymmetric(algorithm) {
        signature::verify(algorithm, key, token.signed, &signature).map_err(|_| {
            TransformError::parameter("key", "is not a public key for this algorithm")
        })?
    } else {
        match algorithm {
            "HS384" => hash::check_hmac::<Sha384>(key, token.signed, &signature)?,
            "HS512" => hash::check_hmac::<Sha512>(key, token.signed, &signature)?,
            _ => hash::check_hmac::<Sha256>(key, token.signed, &signature)?,
        }
    };
    output.put(if valid { b"valid" } else { b"invalid" })
}
