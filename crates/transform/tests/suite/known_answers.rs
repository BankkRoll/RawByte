//! Vectors from the standards that define each algorithm.

use data_encoding::{BASE64URL_NOPAD, HEXLOWER, HEXLOWER_PERMISSIVE};
use ed25519_dalek::pkcs8::{EncodePrivateKey, EncodePublicKey, spki::der::pem::LineEnding};
use rawbyte_transform::{StepSpec, TransformError};
use rsa::BoxedUint;

use crate::{apply, apply_with_key, text, variable};

const HASHES_OF_ABC: &[(&str, &str)] = &[
    ("md5", "900150983cd24fb0d6963f7d28e17f72"),
    ("sha1", "a9993e364706816aba3e25717850c26c9cd0d89d"),
    (
        "sha224",
        "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7",
    ),
    (
        "sha256",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    ),
    (
        "sha384",
        "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
    ),
    (
        "sha512",
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
    ),
    (
        "sha512_256",
        "53048e2681941ef99b2e29b76b4c7dabe4c2d0c634fc6d46e0e2f13107e7af23",
    ),
    (
        "sha3_224",
        "e642824c3f8cf24ad09234ee7d3c766fc9a3a5168d0c94ad73b46fdf",
    ),
    (
        "sha3_256",
        "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532",
    ),
    (
        "sha3_384",
        "ec01498288516fc926459f58e2c6ad8df9b473cb0fc08c2596da7cf0e49be4b298d88cea927ac7f539f1edf228376d25",
    ),
    (
        "sha3_512",
        "b751850b1a57168a5693cd924b6b096e08f621827444f70d884f5d0240d2712e10e116e9192af3c91a7ec57647e3934057340b4cf408d5a56592f8274eec53f0",
    ),
    (
        "blake2b",
        "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923",
    ),
    (
        "blake2s",
        "508c5e8c327c14e2e1a72ba34eeb452f37458b209ed63a294d999b4c86675982",
    ),
    (
        "blake3",
        "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85",
    ),
];

/// Key `Jefe`, message `what do ya want for nothing?` (RFC 2202 and RFC 4231, test case 2).
const HMACS: &[(&str, &str)] = &[
    ("hmac_md5", "750c783e6ab0b503eaa86e310a5db738"),
    ("hmac_sha1", "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"),
    (
        "hmac_sha256",
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
    ),
    (
        "hmac_sha384",
        "af45d2e376484031617f78d2b58a6b1b9c7ef464f5a01b47e42ec3736322445e8e2240ca5e69e2c78b3239ecfab21649",
    ),
    (
        "hmac_sha512",
        "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737",
    ),
];

/// The key of RFC 7515, appendix A.2.
const RSA_N: &str = "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddxHmfHQp-Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yRT-SFd2lZS-pCgNMsD1W_YpRPEwOWvG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSHSXndS5z5rexMdbBYUsLA9e-KXBdQOS-UTo7WTBEMa2R2CapHg665xsmtdVMTBQY4uDZlxvb3qCo5ZwKh9kG4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8NAco9_h9iaGNj8q2ethFkMLs91kzk2PAcDTW9gb54h4FRWyuXpoQ";
const RSA_D: &str = "Eq5xpGnNCivDflJsRQBXHx1hdR1k6Ulwe2JZD50LpXyWPEAeP88vLNO97IjlA7_GQ5sLKMgvfTeXZx9SE-7YwVol2NXOoAJe46sui395IW_GO-pWJ1O0BkTGoVEn2bKVRUCgu-GjBVaYLU6f3l9kJfFNS3E0QbVdxzubSu3Mkqzjkn439X0M_V51gfpRLI9JYanrC4D4qAdGcopV_0ZHHzQlBjudU2QvXt4ehNYTCBr6XCLQUShb1juUO1ZdiYoFaFQT5Tw8bGUl_x_jTj3ccPDVZFD9pIuhLhBOneufuBiB4cS98l2SR_RQyGWSeWjnczT0QU91p1DhOVRuOopznQ";
const RSA_P: &str = "4BzEEOtIpmVdVEZNCqS7baC4crd0pqnRH_5IB3jw3bcxGn6QLvnEtfdUdiYrqBdss1l58BQ3KhooKeQTa9AB0Hw_Py5PJdTJNPY8cQn7ouZ2KKDcmnPGBY5t7yLc1QlQ5xHdwW1VhvKn-nXqhJTBgIPgtldC-KDV5z-y2XDwGUc";
const RSA_Q: &str = "uQPEfgmVtjL0Uyyx88GZFF1fOunH3-7cepKmtH4pxhtCoHqpWmT8YAmZxaewHgHAjLYsp1ZSe7zFYHj7C6ul7TjeLQeZD_YwD66t62wDmpe_HlB-TnBA-njbglfIsRLtXlnDzQkv5dTltRJ11BKBBypeeF6689rjcJIDEz9RWdc";
const RS256_SIGNATURE: &str = "cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqvhJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrBp0igcN_IoypGlUPQGe77Rw";

fn hex(text: &str) -> Vec<u8> {
    HEXLOWER_PERMISSIVE
        .decode(text.replace([' ', '\n'], "").as_bytes())
        .unwrap()
}

fn keyed(name: &str) -> StepSpec {
    StepSpec::new(name).with("key", variable("test.key"))
}

#[test]
fn encodings() {
    // RFC 4648, section 10.
    for (plain, base64, base32, base16) in [
        ("", "", "", ""),
        ("f", "Zg==", "MY======", "66"),
        ("fo", "Zm8=", "MZXQ====", "666f"),
        ("foo", "Zm9v", "MZXW6===", "666f6f"),
        ("foob", "Zm9vYg==", "MZXW6YQ=", "666f6f62"),
        ("fooba", "Zm9vYmE=", "MZXW6YTB", "666f6f6261"),
        ("foobar", "Zm9vYmFy", "MZXW6YTBOI======", "666f6f626172"),
    ] {
        assert_eq!(text("base64_encode", plain), base64);
        assert_eq!(text("base64_decode", base64), plain);
        assert_eq!(text("base32_encode", plain), base32);
        assert_eq!(text("base32_decode", base32), plain);
        assert_eq!(text("hex_encode", plain), base16);
        assert_eq!(text("hex_decode", base16), plain);
    }
    assert_eq!(text("base64url_encode", [0xfb, 0xff]), "-_8");
    // RFC 3986, section 2.
    assert_eq!(text("url_encode", "a b/\u{e4}~"), "a%20b%2F%C3%A4~");
    assert_eq!(text("double_url_encode", "/"), "%252F");
    assert_eq!(text("octal_encode", "A\u{0}"), "101 000");
    assert_eq!(text("binary_encode", "A"), "01000001");
    // RFC 2045, section 6.7.
    assert_eq!(text("quoted_printable_decode", "a=3Db=\r\nc"), "a=bc");
    // RFC 3492, section 7.1 (B) and (L).
    assert_eq!(
        text(
            "punycode_encode",
            "\u{4ed6}\u{4eec}\u{4e3a}\u{4ec0}\u{4e48}\u{4e0d}\u{8bf4}\u{4e2d}\u{6587}"
        ),
        "xn--ihqwcrb4cv8a8dqg056pqjye"
    );
    assert_eq!(
        text("punycode_decode", "www.xn--bcher-kva.example"),
        "www.b\u{fc}cher.example"
    );
}

#[test]
fn escapes() {
    assert_eq!(
        text("html_encode", "<a b='\"&'>"),
        "&lt;a b=&#39;&quot;&amp;&#39;&gt;"
    );
    assert_eq!(
        text("html_decode", "&lt;&#x41;&#66;&eacute;&notit;"),
        "<AB\u{e9}\u{ac}it;"
    );
    assert_eq!(
        text("unicode_escape", "a\u{e4}\u{1f600}\\"),
        "a\\u00e4\\ud83d\\ude00\\u005c"
    );
    assert_eq!(
        text("unicode_unescape", "\\ud83d\\ude00\\u{1F600}\\n"),
        "\u{1f600}\u{1f600}\\n"
    );
    let percent = StepSpec::new("unicode_unescape").with("style", "percent");
    assert_eq!(apply(percent, b"%u0041%41").unwrap(), b"A%41");
    assert_eq!(text("json_escape", "a\"\\\n\u{1}"), "a\\\"\\\\\\n\\u0001");
    assert_eq!(text("json_unescape", "\\ud83d\\ude00\\/"), "\u{1f600}/");
}

#[test]
fn hashes() {
    for (name, expected) in HASHES_OF_ABC {
        assert_eq!(text(name, "abc"), *expected, "{name}");
    }
    let raw = StepSpec::new("sha256").with("format", "raw");
    assert_eq!(
        HEXLOWER.encode(&apply(raw, b"abc").unwrap()),
        HASHES_OF_ABC[3].1
    );
}

#[test]
fn message_authentication_codes() {
    for (name, expected) in HMACS {
        let output = apply_with_key(keyed(name), b"Jefe", b"what do ya want for nothing?");
        assert_eq!(output.unwrap(), expected.as_bytes(), "{name}");
    }
}

/// Encrypts, compares with `expected`, decrypts and compares with `plain`.
fn check_cipher(
    name: &str,
    step: impl Fn(StepSpec) -> StepSpec,
    key: &str,
    plain: &str,
    expected: &str,
) {
    let (key, plain, expected) = (hex(key), hex(plain), hex(expected));
    let encrypted = apply_with_key(step(keyed(&format!("{name}_encrypt"))), &key, &plain);
    assert_eq!(encrypted.unwrap(), expected, "{name}");
    let decrypted = apply_with_key(step(keyed(&format!("{name}_decrypt"))), &key, &expected);
    assert_eq!(decrypted.unwrap(), plain, "{name}");
}

#[test]
fn aes() {
    // NIST SP 800-38A, appendix F, first block.
    let plain = "6bc1bee22e409f96e93d7e117393172a";
    let keys = [
        "2b7e151628aed2a6abf7158809cf4f3c",
        "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b",
        "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4",
    ];
    let expected = [
        (
            "3ad77bb40d7a3660a89ecaf32466ef97",
            "7649abac8119b246cee98e9b12e9197d",
            "874d6191b620e3261bef6864990db6ce",
        ),
        (
            "bd334f1d6e45f25ff712a214571fa5cc",
            "4f021db243bc633d7178183a9fa071e8",
            "1abc932417521ca24f2b0459fe7e6e0b",
        ),
        (
            "f3eed1bdb5d2a03c064b5a7e3db181f8",
            "f58c4c04d6e5f1ba779eabfb5f7bfbd6",
            "601ec313775789a5b7a7f504bbf3d228",
        ),
    ];
    for (key, (ecb, cbc, ctr)) in keys.into_iter().zip(expected) {
        check_cipher(
            "aes_ecb",
            |step| step.with("padding", "none"),
            key,
            plain,
            ecb,
        );
        let iv = "000102030405060708090a0b0c0d0e0f";
        check_cipher(
            "aes_cbc",
            |step| step.with("padding", "none").with("iv", iv),
            key,
            plain,
            cbc,
        );
        let counter = "f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff";
        check_cipher("aes_ctr", |step| step.with("iv", counter), key, plain, ctr);
    }
    // The GCM specification, test cases 2, 8 and 14.
    let zeros = "00000000000000000000000000000000";
    for (key_length, sealed) in [
        (
            16,
            "0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf",
        ),
        (
            24,
            "98e7247c07f0fe411c267e4384b0f6002ff58d80033927ab8ef4d4587514f0fb",
        ),
        (
            32,
            "cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919",
        ),
    ] {
        let nonce = "000000000000000000000000";
        check_cipher(
            "aes_gcm",
            |step| step.with("nonce", nonce),
            &"00".repeat(key_length),
            zeros,
            sealed,
        );
    }
}

#[test]
fn chacha() {
    // RFC 8439, appendix A.1, test vector 1.
    check_cipher(
        "chacha20",
        |step| step.with("nonce", "000000000000000000000000"),
        &"00".repeat(32),
        &"00".repeat(64),
        "76b8e0ada0f13d90405d6ae55386bd28bdd219b8a08ded1aa836efcc8b770dc7
         da41597c5157488d7724e03fb8d84a376a43b8f41518a11cc387b669b2ee6586",
    );
    // RFC 8439, section 2.8.2.
    let plain = "Ladies and Gentlemen of the class of '99: If I could offer you only one tip for \
                 the future, sunscreen would be it.";
    check_cipher(
        "chacha20_poly1305",
        |step| {
            let associated = rawbyte_transform::ArgValue::Text(hex("50515253c0c1c2c3c4c5c6c7"));
            step.with("nonce", "070000004041424344454647")
                .with("associated", associated)
        },
        "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
        &HEXLOWER.encode(plain.as_bytes()),
        "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d6
         3dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b36
         92ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc
         3ff4def08e4b7a9de576d26586cec64b61161ae10b594f09e26a7e902ecbd0600691",
    );
}

#[test]
fn changed_ciphertext_is_rejected() {
    let step = || keyed("aes_gcm_decrypt").with("nonce", "000000000000000000000000");
    let sealed = hex("0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf");
    for index in 0..sealed.len() {
        let mut changed = sealed.clone();
        changed[index] ^= 1;
        assert!(
            apply_with_key(step(), &[0; 16], &changed).is_err(),
            "byte {index}"
        );
    }
    assert!(apply_with_key(step(), &[1; 16], &sealed).is_err());
    assert!(apply_with_key(step(), &[0; 15], &sealed).is_err());
}

fn number(text: &str) -> BoxedUint {
    let bytes = BASE64URL_NOPAD.decode(text.as_bytes()).unwrap();
    let bits = u32::try_from(bytes.len() * 8).unwrap();
    BoxedUint::from_be_slice(&bytes, bits).unwrap()
}

/// Private and public PEM of the RSA key in RFC 7515, appendix A.2.
fn rsa_key() -> (String, String) {
    let primes = vec![number(RSA_P), number(RSA_Q)];
    let key = rsa::PrivateKey::from_components(
        number(RSA_N),
        BoxedUint::from(65537_u32),
        number(RSA_D),
        primes,
    )
    .unwrap();
    (
        key.to_pkcs8_pem(LineEnding::LF).unwrap().to_string(),
        key.to_public_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap(),
    )
}

const CLAIMS: &str =
    "{\"iss\":\"joe\",\r\n \"exp\":1300819380,\r\n \"http://example.com/is_root\":true}";

#[test]
fn json_web_tokens() {
    // RFC 7515, appendix A.1.
    let key =
        "AyM1SysPpbyDfgZld3umj1qzKObwVMkoqQ-EstJQLr_T-1qS0gZH75aKtMN3Yj0iPS4hcgUuTwjAzZr1Z9CAow";
    let key = BASE64URL_NOPAD.decode(key.as_bytes()).unwrap();
    let step = keyed("jwt_sign").with("header", "{\"typ\":\"JWT\",\r\n \"alg\":\"HS256\"}");
    let token = apply_with_key(step, &key, CLAIMS.as_bytes()).unwrap();
    assert_eq!(
        String::from_utf8(token.clone()).unwrap(),
        "eyJ0eXAiOiJKV1QiLA0KICJhbGciOiJIUzI1NiJ9.\
         eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ.\
         dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    );
    assert_eq!(
        apply_with_key(keyed("jwt_verify"), &key, &token).unwrap(),
        b"valid"
    );
    assert_eq!(
        apply_with_key(keyed("jwt_verify"), b"other", &token).unwrap(),
        b"invalid"
    );
    assert!(text("jwt_decode", &token).starts_with("{\"header\":{\"typ\":\"JWT\",\r\n"));

    // RFC 7515, appendix A.2.
    let (private, public) = rsa_key();
    let step = keyed("jwt_sign")
        .with("algorithm", "RS256")
        .with("header", "{\"alg\":\"RS256\"}");
    let token = apply_with_key(step, private.as_bytes(), CLAIMS.as_bytes()).unwrap();
    let token = String::from_utf8(token).unwrap();
    assert_eq!(token.rsplit('.').next(), Some(RS256_SIGNATURE));
    let verify = |algorithm: &str, token: &str| {
        let step = keyed("jwt_verify").with("algorithm", algorithm);
        apply_with_key(step, public.as_bytes(), token.as_bytes())
    };
    assert_eq!(verify("RS256", &token).unwrap(), b"valid");
    assert_eq!(verify("PS256", &token).unwrap(), b"invalid");
    let unsigned = format!("{}.", token.rsplit_once('.').unwrap().0);
    for algorithm in ["RS256", "HS256", "HS384"] {
        assert_eq!(verify(algorithm, &unsigned).unwrap(), b"invalid");
    }
}

#[test]
fn rsa_signatures() {
    let (private, public) = rsa_key();
    for algorithm in [
        "pkcs1_sha256",
        "pkcs1_sha384",
        "pkcs1_sha512",
        "pss_sha256",
        "pss_sha384",
        "pss_sha512",
    ] {
        let step = keyed("rsa_sign").with("algorithm", algorithm);
        let signature = apply_with_key(step, private.as_bytes(), b"message").unwrap();
        let verify = |input: &[u8]| {
            let step = StepSpec::new("rsa_verify")
                .with("algorithm", algorithm)
                .with("public_key", public.as_str())
                .with("signature", std::str::from_utf8(&signature).unwrap());
            apply(step, input).unwrap()
        };
        assert_eq!(verify(b"message"), b"valid", "{algorithm}");
        assert_eq!(verify(b"messagE"), b"invalid", "{algorithm}");
    }
}

fn check_signature(
    sign: &StepSpec,
    verify: &StepSpec,
    private: &str,
    public: &str,
    message: &[u8],
    expected: &str,
) {
    let output = apply_with_key(sign.clone(), private.as_bytes(), message).unwrap();
    assert_eq!(output, expected.to_ascii_lowercase().as_bytes());
    let verify = |signature: &str, message: &[u8]| {
        let step = verify
            .clone()
            .with("public_key", public)
            .with("signature", signature);
        apply(step, message).unwrap()
    };
    assert_eq!(verify(expected, message), b"valid");
    assert_eq!(verify(expected, b"other"), b"invalid");
    assert_eq!(verify("00", message), b"invalid");
}

#[test]
fn ecdsa_signatures() {
    // RFC 6979, appendix A.2.5.
    let key = hex("C9AFA9D845BA75166B5C215767B1D6934E50C3DB36E89B127B8A622B120F6721");
    let key = p256::ecdsa::SigningKey::from_slice(&key).unwrap();
    let (private, public) = (
        key.to_pkcs8_pem(LineEnding::LF).unwrap(),
        key.verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap(),
    );
    let fixed = |name: &str, curve: &str| {
        let step = if name == "ecdsa_sign" {
            keyed(name)
        } else {
            StepSpec::new(name)
        };
        step.with("curve", curve).with("encoding", "fixed")
    };
    check_signature(
        &fixed("ecdsa_sign", "p256"),
        &fixed("ecdsa_verify", "p256"),
        &private,
        &public,
        b"sample",
        "EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716\
         F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8",
    );
    let der = apply_with_key(keyed("ecdsa_sign"), private.as_bytes(), b"sample").unwrap();
    let step = StepSpec::new("ecdsa_verify")
        .with("public_key", public.as_str())
        .with("signature", std::str::from_utf8(&der).unwrap());
    assert_eq!(apply(step, b"sample").unwrap(), b"valid");

    // RFC 6979, appendix A.2.6.
    let key = hex(
        "6B9D3DAD2E1B8C1C05B19875B6659F4DE23C3B667BF297BA9AA47740787137D8
         96D5724E4C70A825F872C9EA60D2EDF5",
    );
    let key = p384::ecdsa::SigningKey::from_slice(&key).unwrap();
    check_signature(
        &fixed("ecdsa_sign", "p384"),
        &fixed("ecdsa_verify", "p384"),
        &key.to_pkcs8_pem(LineEnding::LF).unwrap(),
        &key.verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap(),
        b"sample",
        "94EDBB92A5ECB8AAD4736E56C691916B3F88140666CE9FA73D64C4EA95AD133C\
         81A648152E44ACF96E36DD1E80FABE46\
         99EF4AEB15F178CEA1FE40DB2603138F130E740A19624526203B6351D0A3A94F\
         A329C145786E679E7B82C71A38628AC8",
    );
}

#[test]
fn ed25519_signatures() {
    // RFC 8032, section 7.1, test 2.
    let seed = hex("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb");
    let key = ed25519_dalek::SigningKey::from_bytes(&seed.try_into().unwrap());
    check_signature(
        &keyed("ed25519_sign"),
        &StepSpec::new("ed25519_verify"),
        &key.to_pkcs8_pem(LineEnding::LF).unwrap(),
        &key.verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap(),
        b"\x72",
        "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
         085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
    );
}

#[test]
fn compressed_data_from_other_tools() {
    // Written by zlib, brotli and libzstd.
    let gzip = hex("1f8b080000000000020acb48cdc9c9070086a6103605000000");
    assert_eq!(text("gzip_decompress", gzip), "hello");
    assert_eq!(
        text("zlib_decompress", hex("789ccb48cdc9c90700062c0215")),
        "hello"
    );
    assert_eq!(text("deflate_decompress", hex("cb48cdc9c90700")), "hello");
    assert_eq!(
        text("brotli_decompress", hex("0b028068656c6c6f03")),
        "hello"
    );
    let zstd = hex("28b52ffd240529000068656c6c6fa36d9f88");
    assert_eq!(text("zstd_decompress", &zstd), "hello");
    // The last four bytes are a checksum.
    let mut changed = zstd;
    changed[17] ^= 1;
    assert_eq!(
        apply(StepSpec::new("zstd_decompress"), &changed),
        Err(TransformError::input(
            "the Zstandard checksum does not match"
        ))
    );
}

#[test]
fn damaged_compressed_data_is_refused() {
    for name in ["gzip", "zlib", "deflate", "brotli", "zstd"] {
        let compress = StepSpec::new(format!("{name}_compress"));
        let data = apply(
            compress,
            &b"some text, some text, some more text".repeat(20),
        )
        .unwrap();
        let decompress = |input: &[u8]| apply(StepSpec::new(format!("{name}_decompress")), input);
        assert!(decompress(&data).is_ok());
        for length in 0..data.len() {
            assert!(
                decompress(&data[..length]).is_err(),
                "{name} cut to {length} bytes"
            );
        }
        let longer = [data.as_slice(), b"\x01"].concat();
        assert!(decompress(&longer).is_err(), "{name} with a byte added");
    }
}

#[test]
fn times_and_identifiers() {
    assert_eq!(text("unix_to_iso", "0"), "1970-01-01T00:00:00Z");
    assert_eq!(text("unix_to_iso", "1000000000"), "2001-09-09T01:46:40Z");
    assert_eq!(
        text("iso_to_unix", "2001-09-09T03:46:40+02:00"),
        "1000000000"
    );
    assert_eq!(text("iso_to_unix", "1969-12-31T23:59:59.5Z"), "-1");
    // RFC 9562, appendix A.
    assert_eq!(
        text("uuid_inspect", "017F22E2-79B0-7CC3-98C4-DC0C0C07398F"),
        "{\"uuid\":\"017f22e2-79b0-7cc3-98c4-dc0c0c07398f\",\"version\":7,\"variant\":\"rfc9562\",\
         \"time\":\"2022-02-22T19:22:22Z\"}"
    );
    assert!(
        text("uuid_inspect", "C232AB00-9414-11EC-B3C8-9F6BDECED846")
            .contains("\"2022-02-22T19:22:22Z\"")
    );
    assert!(
        text("ulid_inspect", "01ARZ3NDEKTSV4RRFFQ69G5FAV").contains("2016-07-30T23:54:10.259Z")
    );
    assert!(text("objectid_inspect", "507f1f77bcf86cd799439011").contains("2012-10-17T21:13:27Z"));
    let discord = StepSpec::new("snowflake_inspect").with("epoch", 1_420_070_400_000);
    let output = String::from_utf8(apply(discord, b"175928847299117063").unwrap()).unwrap();
    assert_eq!(
        output,
        "{\"time\":\"2016-04-30T11:18:25.796Z\",\"worker\":32,\"sequence\":7}"
    );
}
