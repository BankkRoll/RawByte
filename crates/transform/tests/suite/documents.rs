//! Structured data.

use data_encoding::{HEXLOWER, HEXLOWER_PERMISSIVE};
use rawbyte_transform::{
    Budget, Chain, Limits, Registry, StepSpec, TransformError, Value, Variables,
};

use crate::{Log, apply, text};

fn from_hex(name: &str, input: &str) -> Result<String, TransformError> {
    let input = HEXLOWER_PERMISSIVE.decode(input.as_bytes()).unwrap();
    apply(StepSpec::new(name), &input).map(|output| String::from_utf8(output).unwrap())
}

#[test]
fn json_layout_keeps_every_token() {
    let input =
        r#" {"a":1.0e+2,"a":12345678901234567890123,"b":[ ],"c":["x\"y ",{}],"d":"\u00e4"} "#;
    let compact =
        r#"{"a":1.0e+2,"a":12345678901234567890123,"b":[],"c":["x\"y ",{}],"d":"\u00e4"}"#;
    assert_eq!(text("json_minify", input), compact);
    let formatted = text("json_format", input);
    assert_eq!(
        formatted,
        "{\n  \"a\": 1.0e+2,\n  \"a\": 12345678901234567890123,\n  \"b\": [],\n  \"c\": [\n    \"x\\\"y \",\n    {}\n  ],\n  \"d\": \"\\u00e4\"\n}"
    );
    assert_eq!(text("json_minify", formatted), compact);
    assert_eq!(
        apply(StepSpec::new("json_format"), b"{\"a\": x}"),
        Err(TransformError::input_at("the input is not valid JSON", 6))
    );
}

#[test]
fn cbor_examples() {
    // RFC 8949, appendix A.
    for (input, expected) in [
        ("00", "0"),
        ("1818", "24"),
        ("1bffffffffffffffff", "18446744073709551615"),
        ("3bffffffffffffffff", "-18446744073709551616"),
        ("3903e7", "-1000"),
        ("f90000", "0.0"),
        ("f98000", "-0.0"),
        ("f93c00", "1.0"),
        ("fb3ff199999999999a", "1.1"),
        ("f97bff", "65504.0"),
        ("fa47c35000", "100000.0"),
        ("f90001", "5.960464477539063e-8"),
        ("f9c400", "-4.0"),
        ("f97c00", "{\"$float\":\"inf\"}"),
        ("f97e00", "{\"$float\":\"NaN\"}"),
        ("f4", "false"),
        ("f5", "true"),
        ("f6", "null"),
        ("f7", "{\"$simple\":23}"),
        ("f0", "{\"$simple\":16}"),
        ("f8ff", "{\"$simple\":255}"),
        ("c11a514b67b0", "{\"$tag\":1,\"$value\":1363896240}"),
        ("4401020304", "{\"$bytes\":\"01020304\"}"),
        ("62c3bc", "\"\u{fc}\""),
        ("83010203", "[1,2,3]"),
        ("a201020304", "{\"$map\":[[1,2],[3,4]]}"),
        ("a26161016162820203", "{\"a\":1,\"b\":[2,3]}"),
        ("5f42010243030405ff", "{\"$bytes\":\"0102030405\"}"),
        ("7f657374726561646d696e67ff", "\"streaming\""),
        ("9f018202039f0405ffff", "[1,[2,3],[4,5]]"),
        ("bf61610161629f0203ffff", "{\"a\":1,\"b\":[2,3]}"),
    ] {
        assert_eq!(
            from_hex("cbor_decode", input).as_deref(),
            Ok(expected),
            "{input}"
        );
    }
    for invalid in [
        "",
        "18",
        "1c",
        "ff",
        "5f00ff",
        "5f4100",
        "9f01",
        "f818",
        "0000",
        "61",
        "1f",
        "a101",
        "5b7fffffffffffffff00",
    ] {
        assert!(from_hex("cbor_decode", invalid).is_err(), "{invalid}");
    }
}

#[test]
fn message_pack_examples() {
    // Examples and markers from the MessagePack specification.
    for (input, expected) in [
        (
            "82a7636f6d70616374c3a6736368656d6100",
            "{\"compact\":true,\"schema\":0}",
        ),
        ("c0", "null"),
        ("7f", "127"),
        ("e0", "-32"),
        ("ccff", "255"),
        ("cf ffffffffffffffff", "18446744073709551615"),
        ("d080", "-128"),
        ("d18000", "-32768"),
        ("d3 8000000000000000", "-9223372036854775808"),
        ("ca3fc00000", "1.5"),
        ("cb3ff199999999999a", "1.1"),
        ("c403010203", "{\"$bytes\":\"010203\"}"),
        (
            "d6ff00000000",
            "{\"$extension\":-1,\"$bytes\":\"00000000\"}",
        ),
        ("d9026162", "\"ab\""),
        ("dc00020102", "[1,2]"),
        ("de0001a16102", "{\"a\":2}"),
        ("81a42461626301", "{\"$map\":[[\"$abc\",1]]}"),
    ] {
        let input = input.replace(' ', "");
        assert_eq!(
            from_hex("msgpack_decode", &input).as_deref(),
            Ok(expected),
            "{input}"
        );
    }
    for invalid in ["", "c1", "dc0002", "ddffffffff", "c6ffffffff00", "0000"] {
        assert!(from_hex("msgpack_decode", invalid).is_err(), "{invalid}");
    }
}

#[test]
fn binary_documents_survive_a_round_trip_through_json() {
    let json = concat!(
        r#"{"a":[1,-1,255,-129,65536,-70000,4294967296,18446744073709551615,-9223372036854775808],"#,
        r#""b":{"$bytes":"00ff"},"c":1.5,"d":{"$float":"-inf"},"e":{"$map":[[1,"x"],[null,[]]]},"f":{"$map":[["$bytes",0]]}}"#
    );
    for format in ["cbor", "msgpack"] {
        let encoded = apply(StepSpec::new(format!("{format}_encode")), json.as_bytes()).unwrap();
        assert_eq!(text(&format!("{format}_decode"), encoded), json, "{format}");
    }
}

#[test]
fn protobuf_examples() {
    // From the protobuf encoding guide.
    assert_eq!(
        from_hex("protobuf_decode", "089601").unwrap(),
        r#"[{"field":1,"type":"varint","value":150}]"#
    );
    assert_eq!(
        from_hex("protobuf_decode", "120774657374696e67").unwrap(),
        r#"[{"field":2,"type":"text","value":"testing","guessed":true}]"#
    );
    let nested = "1a03089601";
    let json = from_hex("protobuf_decode", nested).unwrap();
    assert_eq!(
        json,
        r#"[{"field":3,"type":"message","value":[{"field":1,"type":"varint","value":150}],"guessed":true}]"#
    );
    let encoded = apply(StepSpec::new("protobuf_encode"), json.as_bytes()).unwrap();
    assert_eq!(HEXLOWER.encode(&encoded), nested);
    for invalid in ["08", "0a05", "00", "0b", "08ffffffffffffffffff02"] {
        assert!(from_hex("protobuf_decode", invalid).is_err(), "{invalid}");
    }
}

#[test]
fn yaml_and_json() {
    let yaml = "a: 1\nb: [yes, true, 0x1F, 0o17, 1e3, .inf, ~, '1', \"x\\ty\"]\nc: &x\n  - !!str 5\n  - -7\nd: *x\ne: |\n  line\n1: one\n";
    assert_eq!(
        text("yaml_to_json", yaml),
        r#"{"a":1,"b":["yes",true,31,15,1000.0,{"$float":"inf"},null,"1","x\ty"],"c":["5",-7],"d":["5",-7],"e":"line\n","1":"one"}"#
    );
    let json =
        r#"{"no":["no",[],{},[1,[2]],{"a":{"b":null}}],"$ref":"x: y","n":12345678901234567890.5}"#;
    let yaml = text("json_to_yaml", json);
    assert_eq!(
        yaml,
        "\"no\":\n  - \"no\"\n  - []\n  - {}\n  - - 1\n    - - 2\n  - \"a\":\n      \"b\": null\n\"$ref\": \"x: y\"\n\"n\": 12345678901234567890.5\n"
    );
    for invalid in ["a: [", "a: 1\n---\nb: 2", "&a [*a]", "? [a]\n: 1"] {
        assert!(
            apply(StepSpec::new("yaml_to_json"), invalid.as_bytes()).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn xml_layout() {
    let input = "<?xml version=\"1.0\"?><!DOCTYPE a [<!ENTITY e \"boom\">]><a x='1'> <b>t &amp; &e; u</b><c/> </a>";
    let formatted = text("xml_format", input);
    assert!(
        formatted.contains("\n  <b>t &amp; &e; u</b>\n  <c/>\n</a>"),
        "{formatted}"
    );
    assert!(formatted.contains("<!ENTITY e \"boom\">"));
    assert!(text("xml_minify", formatted).ends_with("<a x='1'><b>t &amp; &e; u</b><c/></a>"));
    for invalid in ["", "text", "<a>", "<a></b>", "<a"] {
        assert!(
            apply(StepSpec::new("xml_format"), invalid.as_bytes()).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn csv_and_json() {
    let csv = "a,b\r\n\"x,\"\"y\"\"\",2\r\n";
    assert_eq!(text("csv_to_json", csv), r#"[["a","b"],["x,\"y\"","2"]]"#);
    let with_header = apply(
        StepSpec::new("csv_to_json").with("header", true),
        csv.as_bytes(),
    )
    .unwrap();
    assert_eq!(with_header, br#"[{"a":"x,\"y\"","b":"2"}]"#);
    let back = apply(StepSpec::new("json_to_csv"), &with_header).unwrap();
    assert_eq!(back, b"a,b\n\"x,\"\"y\"\"\",2\n");
    for invalid in [
        "{}",
        "[1]",
        "[[[]]]",
        r#"[{"a":1},{"b":1}]"#,
        r#"[{"a":1},[1]]"#,
    ] {
        assert!(
            apply(StepSpec::new("json_to_csv"), invalid.as_bytes()).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn saml_messages() {
    let message = "<samlp:AuthnRequest ID=\"_1\"/>";
    assert_eq!(
        text(
            "saml_redirect_decode",
            text("saml_redirect_encode", message)
        ),
        message
    );
}

/// Runs `name` with small limits.
fn limited(name: &str, input: &[u8]) -> TransformError {
    let limits = Limits {
        max_items: 1000,
        max_depth: 20,
        max_output: 100_000,
        ..Limits::default()
    };
    let chain = Chain::new([StepSpec::new(name)], &Registry::standard(), &limits).unwrap();
    let access = rawbyte_transform::Access {
        reason: rawbyte_secrets::AccessReason::RevealToPerson,
        log: &Log::default(),
    };
    let run = chain.run(
        &Value::text(input),
        &Variables::new(),
        Budget::new(limits),
        access,
    );
    run.unwrap()
        .failure
        .expect("a limit should stop this")
        .error
}

#[test]
fn deep_nesting_is_refused() {
    let deep = 200_000;
    let json = ["[".repeat(deep), "]".repeat(deep)].concat();
    let xml = ["<a>".repeat(deep), "</a>".repeat(deep)].concat();
    let too_deep = TransformError::TooDeep { limit: 20 };
    for name in [
        "json_format",
        "json_minify",
        "json_to_yaml",
        "cbor_encode",
        "msgpack_encode",
    ] {
        assert_eq!(limited(name, json.as_bytes()), too_deep, "{name}");
    }
    assert_eq!(limited("cbor_decode", &vec![0x81; deep]), too_deep);
    assert_eq!(limited("cbor_decode", &vec![0xc1; deep]), too_deep);
    assert_eq!(limited("msgpack_decode", &vec![0x91; deep]), too_deep);
    assert_eq!(limited("xml_format", xml.as_bytes()), too_deep);
    assert_eq!(
        limited("yaml_to_json", "- ".repeat(1000).as_bytes()),
        too_deep
    );
}

#[test]
fn too_many_values_are_refused() {
    let too_many = TransformError::TooManyItems { limit: 1000 };
    let json = format!("[{}0]", "0,".repeat(2000));
    assert_eq!(limited("cbor_encode", json.as_bytes()), too_many);
    assert_eq!(limited("json_format", json.as_bytes()), too_many);
    // A length that promises four billion values without holding them.
    let mut list = vec![0xdd, 0xff, 0xff, 0xff, 0xff];
    list.resize(5000, 0);
    assert_eq!(limited("msgpack_decode", &list), too_many);
    assert_eq!(
        limited("protobuf_decode", &[0x08, 0x01].repeat(2000)),
        too_many
    );
}

#[test]
fn yaml_aliases_cannot_multiply() {
    use std::fmt::Write as _;

    let mut laughs = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
    for level in 1..10 {
        let alias = format!("*a{}", level - 1);
        writeln!(
            laughs,
            "a{level}: &a{level} [{}]",
            [alias.as_str(); 10].join(", ")
        )
        .unwrap();
    }
    assert_eq!(
        limited("yaml_to_json", laughs.as_bytes()),
        TransformError::TooManyItems { limit: 1000 }
    );

    let list = format!("a: &a [{}]\nb: [*a, *a]", ["x"; 300].join(", "));
    assert_eq!(
        limited("yaml_to_json", list.as_bytes()),
        TransformError::TooManyItems { limit: 1000 }
    );

    let mut long = format!("a: &a {}\n", "x".repeat(10_000));
    for index in 0..20 {
        writeln!(long, "b{index}: *a").unwrap();
    }
    assert_eq!(
        limited("yaml_to_json", long.as_bytes()),
        TransformError::OutputTooLarge { limit: 100_000 }
    );
}
