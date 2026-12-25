//! Properties that hold for every transform in the registry.

use std::collections::BTreeSet;

use proptest::prelude::*;
use rawbyte_transform::{Accepts, ArgValue, Definition, Group, ParamKind, Registry, StepSpec};

use crate::{apply, apply_with_key, variable};

/// A step with a usable value for every required parameter.
fn step(definition: &Definition) -> StepSpec {
    let mut step = StepSpec::new(definition.name.as_ref());
    for param in definition
        .params
        .iter()
        .filter(|param| param.default.is_none())
    {
        let value: ArgValue = match (&param.kind, param.name.as_ref()) {
            (ParamKind::Key, _) => variable("test.key"),
            (ParamKind::Text, "iv") => "000102030405060708090a0b0c0d0e0f".into(),
            (ParamKind::Text, "nonce") => "000102030405060708090a0b".into(),
            (ParamKind::Text, _) => "{input}".into(),
            (ParamKind::Integer { .. }, _) => 3.into(),
            _ => panic!("add a value for {}.{}", definition.name, param.name),
        };
        step = step.with(param.name.as_ref(), value);
    }
    step
}

const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

fn exact() -> Vec<Definition> {
    Registry::standard()
        .definitions()
        .filter(|definition| definition.is_reversible() && !definition.lossy)
        .cloned()
        .collect()
}

#[test]
fn definitions_are_consistent() {
    let registry = Registry::standard();
    let mut names = BTreeSet::new();
    let mut groups = BTreeSet::new();
    for definition in registry.definitions() {
        groups.insert(definition.group);
        assert!(!definition.summary.is_empty());
        assert!(
            names.insert(definition.name.to_string()),
            "{}",
            definition.name
        );
        for alias in &definition.aliases {
            assert!(names.insert(alias.to_string()), "{alias}");
            assert_eq!(
                registry.get(alias).unwrap().definition().name,
                definition.name
            );
        }
        if let Some(inverse) = &definition.inverse {
            let back = registry
                .get(inverse)
                .expect("the inverse exists")
                .definition();
            assert_eq!(back.inverse.as_deref(), Some(definition.name.as_ref()));
        }
        // Building the step checks every default value.
        let limits = rawbyte_transform::Limits::default();
        rawbyte_transform::Chain::new([step(definition)], &registry, &limits).unwrap();
        serde_json::to_string(definition).unwrap();
    }
    assert_eq!(groups.len(), 7, "every group except custom has transforms");
    assert!(!groups.contains(&Group::Custom));
}

#[test]
fn outdated_algorithms_are_marked() {
    let registry = Registry::standard();
    let legacy: Vec<_> = registry
        .definitions()
        .filter(|definition| definition.legacy.is_some())
        .map(|definition| definition.name.as_ref())
        .collect();
    assert_eq!(
        legacy,
        [
            "aes_ecb_decrypt",
            "aes_ecb_encrypt",
            "hmac_md5",
            "hmac_sha1",
            "md5",
            "sha1"
        ]
    );
}

fn bytes() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..300),
        any::<String>().prop_map(String::into_bytes),
        // Long enough to cross every internal chunk.
        (any::<u8>(), 0..70_000_usize).prop_map(|(byte, length)| vec![byte; length]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reversible_transforms_restore_the_exact_input(input in bytes()) {
        let registry = Registry::standard();
        for definition in exact() {
            let output = match apply_with_key(step(&definition), KEY, &input) {
                Ok(output) => output,
                Err(error) => {
                    prop_assert!(definition.accepts != Accepts::AnyBytes, "{}: {error}", definition.name);
                    continue;
                }
            };
            let inverse = registry.get(definition.inverse.as_deref().unwrap()).unwrap();
            let back = apply_with_key(step(inverse.definition()), KEY, &output);
            prop_assert_eq!(back.as_ref(), Ok(&input), "{}", definition.name);
        }
    }

    #[test]
    fn text_transforms_restore_the_exact_text(input in any::<String>()) {
        let registry = Registry::standard();
        for definition in exact().iter().filter(|definition| definition.accepts == Accepts::Text) {
            // A host name label that already has the prefix is refused.
            let Ok(output) = apply(step(definition), input.as_bytes()) else {
                prop_assert_eq!(definition.name.as_ref(), "punycode_encode");
                continue;
            };
            let inverse = registry.get(definition.inverse.as_deref().unwrap()).unwrap();
            let back = apply(step(inverse.definition()), &output).unwrap();
            prop_assert_eq!(back, input.as_bytes(), "{}", definition.name);
        }
    }

    #[test]
    fn every_parameter_style_round_trips(input in any::<String>()) {
        for (there, back) in [
            (StepSpec::new("url").with("characters", "all"), StepSpec::new("url_decode")),
            (StepSpec::new("url").with("plus", true), StepSpec::new("url_decode").with("plus", true)),
            (StepSpec::new("base64").with("padding", false), StepSpec::new("base64_decode")),
            (StepSpec::new("hex").with("separator", ":").with("uppercase", true), StepSpec::new("hex_decode")),
            (StepSpec::new("hex").with("separator", "\\x"), StepSpec::new("hex_decode")),
            (StepSpec::new("binary").with("separator", ""), StepSpec::new("binary_decode")),
            (StepSpec::new("octal").with("separator", ""), StepSpec::new("octal_decode")),
            (StepSpec::new("html").with("style", "hex"), StepSpec::new("html_decode")),
            (StepSpec::new("html").with("style", "decimal"), StepSpec::new("html_decode")),
            (StepSpec::new("unicode").with("style", "braces").with("all", true), StepSpec::new("unicode_unescape")),
            (StepSpec::new("unicode").with("style", "percent"), StepSpec::new("unicode_unescape").with("style", "percent")),
        ] {
            let output = apply(there.clone(), input.as_bytes()).unwrap();
            let restored = apply(back, &output).unwrap();
            prop_assert_eq!(restored, input.as_bytes(), "{:?}", there);
        }
    }

    #[test]
    fn no_transform_panics_on_hostile_input(input in bytes()) {
        for definition in Registry::standard().definitions() {
            let _ = apply_with_key(step(definition), KEY, &input);
        }
    }

    #[test]
    fn document_readers_do_not_panic(
        pieces in prop::collection::vec(
            prop::sample::select(vec![
                "{", "}", "[", "]", ":", ",", "\"", "- ", "&a ", "*a", "<a>", "</a>", "<!--", "&amp;",
                "\n", " ", "1", "-", "null", "\\", "|", "? ", "!!str ", "---", "%", "\u{e4}", "#",
            ]),
            0..40,
        ),
    ) {
        let input = pieces.concat();
        for name in ["yaml_to_json", "xml_format", "xml_minify", "json_format", "csv_to_json", "html_decode", "unicode_unescape"] {
            let _ = apply(StepSpec::new(name), input.as_bytes());
        }
    }

    #[test]
    fn protobuf_messages_survive_a_round_trip(input in prop::collection::vec(any::<u8>(), 0..40)) {
        // Any bytes inside a field are kept, whatever their type is guessed to be.
        let mut message = vec![0x0a, u8::try_from(input.len()).unwrap()];
        message.extend(&input);
        let json = apply(StepSpec::new("protobuf_decode"), &message).unwrap();
        prop_assert_eq!(apply(StepSpec::new("protobuf_encode"), &json).unwrap(), message);
    }
}
