//! Format suggestions.

use proptest::prelude::*;
use rawbyte_transform::{Confidence, Registry, StepSpec, suggest};

use crate::{apply, text};

#[test]
fn the_most_likely_format_comes_first() {
    let compressed = |name: &str| apply(StepSpec::new(name), b"some text").unwrap();
    for (input, expected) in [
        (compressed("gzip"), "gzip_decompress"),
        (compressed("zstd"), "zstd_decompress"),
        (compressed("zlib"), "zlib_decompress"),
        (text("base64", "some text!").into(), "base64_decode"),
        (text("binary", "ab").into(), "binary_decode"),
        (b"eyJhbGciOiJub25lIn0.eyJhIjoxfQ.".to_vec(), "jwt_decode"),
        (b"{\"a\": [1]}".to_vec(), "json_format"),
        (b"<?xml version=\"1.0\"?><a/>".to_vec(), "xml_format"),
        (b"a%20b%2f".to_vec(), "url_decode"),
        (b"a &lt; b".to_vec(), "html_decode"),
        (b"a\\u00e4".to_vec(), "unicode_unescape"),
        (b"xn--bcher-kva.example".to_vec(), "punycode_decode"),
        (
            b"017f22e2-79b0-7cc3-98c4-dc0c0c07398f".to_vec(),
            "uuid_inspect",
        ),
        (b"2026-12-25T12:00:00Z".to_vec(), "iso_to_unix"),
        (b"1766664000".to_vec(), "unix_to_iso"),
        (b"68656c6c6f20".to_vec(), "hex_decode"),
    ] {
        let found = suggest(&input);
        assert_eq!(
            found.first().map(|suggestion| suggestion.transform),
            Some(expected),
            "{found:?}"
        );
    }
}

#[test]
fn uncertain_guesses_say_so() {
    let word = suggest(b"password");
    assert!(
        word.iter()
            .all(|suggestion| suggestion.confidence == Confidence::Low),
        "{word:?}"
    );
    assert!(suggest(b"hello, world").is_empty());
    assert!(suggest(b"").is_empty());
}

proptest! {
    #[test]
    fn suggestions_name_existing_transforms(input in any::<Vec<u8>>()) {
        let registry = Registry::standard();
        for suggestion in suggest(&input) {
            prop_assert!(registry.get(suggestion.transform).is_some());
        }
    }
}
