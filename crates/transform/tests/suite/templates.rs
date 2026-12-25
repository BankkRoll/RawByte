//! Template syntax and lookup.

use proptest::prelude::*;
use rawbyte_core::{Actor, Timestamp, Untrusted};
use rawbyte_transform::{
    Authored, Budget, Generated, Limits, LookupError, Origin, Path, Registry, ResolveCause,
    ResolveError, Scopes, Source, Template, TemplateError, TemplateProblem, Value, Variables,
};

use crate::Log;

fn parse(text: impl AsRef<[u8]>) -> Result<Template, TemplateError> {
    let text = Authored::by(Actor::User, text.as_ref().to_vec());
    Template::parse(text, &Registry::standard(), &Limits::default())
}

fn variables(values: &[(&str, &[u8])]) -> Variables {
    let mut variables = Variables::new();
    for (path, value) in values {
        variables.set_text(path.parse().unwrap(), *value);
    }
    variables
}

/// Resolves and returns the bytes for sending, which must equal the shown ones without secrets.
fn fill(text: impl AsRef<[u8]>, source: &dyn Source) -> Result<Vec<u8>, ResolveError> {
    let budget = Budget::new(Limits::default());
    let template = parse(text).unwrap();
    let resolved = template.resolve(source, budget)?;
    let outgoing = resolved.assemble(&Log::default(), budget)?;
    assert_eq!(resolved.shown().to_bytes(), outgoing.wire_bytes());
    Ok(outgoing.wire_bytes().to_vec())
}

#[test]
fn fills_in_every_form() {
    let source = variables(&[
        ("base_url", b"https://a.test"),
        ("login.response.json.id", b"7"),
        ("value", b"a b"),
        ("sep", b" "),
    ]);
    for (text, expected) in [
        ("{{base_url}}/x", "https://a.test/x"),
        ("{{ login.response.json.id }}", "7"),
        ("{{value | url | base64}}", "YSUyMGI="),
        ("{{value|url|base64}}", "YSUyMGI="),
        ("{{name ?? \"guest\"}}", "guest"),
        ("{{value ?? \"guest\"}}", "a b"),
        ("{{name ?? \"a b\" | url}}", "a%20b"),
        ("{{name ?? \"\\\"\\\\\\n\\x41}}\"}}", "\"\\\nA}}"),
        ("{{value | replace(\"a\", \"c\") | upper}}", "C B"),
        ("{{value | replace(with = \"c\", find = \"a\")}}", "c b"),
        ("{{value | replace(sep, \"_\")}}", "a_b"),
        ("{{value | slice(-1)}}", "b"),
        ("{{value | hex(uppercase = true)}}", "612062"),
        ("{{value | hex()}}", "612062"),
        ("\\{{text}}", "{{text}}"),
        ("\\\\{{value}}", "\\a b"),
        ("\\\\\\{{value}}", "\\{{value}}"),
        (
            "a\\b\\\\c { } }} {\"a\":{\"b\":{{value}}}}",
            "a\\b\\\\c { } }} {\"a\":{\"b\":a b}}",
        ),
        ("", ""),
    ] {
        let output = fill(text, &source).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), expected, "{text}");
    }
    assert_eq!(
        fill(b"\xff\x00{{value}}\xfe\r\n", &source).unwrap(),
        b"\xff\x00a b\xfe\r\n"
    );
}

#[test]
fn errors_point_to_the_problem() {
    use TemplateProblem as P;
    for (text, problem, span) in [
        ("ab{{", P::Unclosed, 2..4),
        ("ab{{x", P::Unclosed, 2..5),
        ("{{x | ", P::Unclosed, 0..6),
        ("{{}}", P::Name, 2..3),
        ("{{a..b}}", P::Name, 2..6),
        ("{{{a}}}", P::Name, 2..3),
        ("{{a b}}", P::Unexpected, 4..5),
        ("{{a ?? b}}", P::Default, 7..8),
        ("{{a ?? \"b}}", P::UnclosedText, 7..11),
        ("{{a ?? \"b\n\"}}", P::UnclosedText, 7..9),
        ("{{a ?? \"\\q\"}}", P::Escape, 8..10),
        ("{{a ?? \"\\x4\"}}", P::Escape, 8..10),
        ("{{a | | url}}", P::TransformName, 6..7),
        ("{{a | hex(,)}}", P::Param, 10..11),
        ("{{a | upper(1)}}", P::TooManyParams, 12..13),
        (
            "{{a | replace(find=\"a\", \"b\")}}",
            P::PositionalAfterNamed,
            24..25,
        ),
        (
            "{{a | replace(\"a\", find=\"b\")}}",
            P::RepeatedParam("find".into()),
            19..27,
        ),
    ] {
        assert_eq!(
            parse(text).unwrap_err(),
            TemplateError { problem, span },
            "{text}"
        );
    }
    let error = parse("x{{a | url | nope}}").unwrap_err();
    assert_eq!(error.span, 13..17);
    assert_eq!(
        error.to_string(),
        "step 2: no transform is named `nope` (at byte 13)"
    );
}

#[test]
fn a_missing_variable_is_named() {
    let error = fill("a={{user.id | url}}", &Variables::new()).unwrap_err();
    assert_eq!(error.to_string(), "variable `user.id` at byte 2 is missing");
    let source = variables(&[("a", b"x")]);
    let error = fill("{{a | replace(\"x\", other.name)}}", &source).unwrap_err();
    assert_eq!(
        error.to_string(),
        "variable `other.name` at byte 0 is missing"
    );
}

#[test]
fn a_failed_transform_is_named() {
    let error = fill("{{a | hex | base64_decode}}", &variables(&[("a", b"xy1")])).unwrap_err();
    assert!(matches!(
        &error,
        ResolveError::Variable { cause: ResolveCause::Step(failure), .. } if failure.step == 1
    ));
}

#[test]
fn nearer_scopes_win() {
    let sets: Vec<Variables> = [b"step", b"flow", b"iden", b"envi", b"proj"]
        .map(|value| variables(&[("x", value)]))
        .into();
    let mut scopes = Scopes {
        step: Some(&sets[0]),
        flow: Some(&sets[1]),
        identity: Some(&sets[2]),
        environment: Some(&sets[3]),
        project: Some(&sets[4]),
        generated: None,
    };
    let remove: [fn(&mut Scopes<'_>); 5] = [
        |scopes| scopes.step = None,
        |scopes| scopes.flow = None,
        |scopes| scopes.identity = None,
        |scopes| scopes.environment = None,
        |scopes| scopes.project = None,
    ];
    for (expected, remove) in ["step", "flow", "iden", "envi", "proj"]
        .into_iter()
        .zip(remove)
    {
        assert_eq!(fill("{{x}}", &scopes).unwrap(), expected.as_bytes());
        remove(&mut scopes);
    }
    assert!(fill("{{x}}", &scopes).is_err());
}

struct Expired;

impl Source for Expired {
    fn find(&self, _: &Path) -> Result<Option<Value<'_>>, LookupError> {
        Err(LookupError("the session has expired"))
    }
}

#[test]
fn a_refused_variable_does_not_fall_through() {
    let project = variables(&[("token", b"old")]);
    let scopes = Scopes {
        identity: Some(&Expired),
        project: Some(&project),
        ..Scopes::default()
    };
    let error = fill("{{token ?? \"none\"}}", &scopes).unwrap_err();
    assert_eq!(
        error.to_string(),
        "variable `token` at byte 0 cannot be used: the session has expired"
    );
}

#[test]
fn generated_values() {
    let generated = Generated::at(Timestamp::from_millis(1_000_000_000_500));
    let scopes = Scopes {
        generated: Some(&generated),
        ..Scopes::default()
    };
    let output = fill("{{time.unix}} {{time.unix_ms}} {{time.iso}}", &scopes).unwrap();
    assert_eq!(output, b"1000000000 1000000000500 2001-09-09T01:46:40.5Z");
    let ids = fill("{{random.uuid}}{{random.uuid}}", &scopes).unwrap();
    assert_eq!(ids.len(), 72);
    assert_ne!(ids[..36], ids[36..]);
}

#[test]
fn a_value_is_never_read_as_a_template() {
    let mut source = variables(&[("admin", b"root")]);
    let hostile = Untrusted::new(b"{{admin}} {{admin | hex}} \\{{".to_vec());
    source.set_from_target("reply".parse().unwrap(), hostile.clone());
    assert_eq!(
        fill("{{reply}}", &source).unwrap(),
        hostile.untrusted_content
    );

    let template = parse("{{reply | trim}}{{admin}}").unwrap();
    let resolved = template
        .resolve(&source, Budget::new(Limits::default()))
        .unwrap();
    let origins: Vec<_> = resolved
        .shown()
        .parts()
        .iter()
        .map(|part| part.origin)
        .collect();
    assert_eq!(origins, [Origin::Target, Origin::Variable]);
}

#[test]
fn text_and_variables_are_limited() {
    let limits = Limits {
        max_input: 40,
        max_output: 40,
        max_variables: 2,
        ..Limits::default()
    };
    let parse = |text: &str| {
        let text = Authored::by(Actor::User, text.into());
        Template::parse(text, &Registry::standard(), &limits)
    };
    assert!(matches!(
        parse(&"x".repeat(41)).unwrap_err().problem,
        TemplateProblem::TooLarge { limit: 40 }
    ));
    assert!(matches!(
        parse("{{a}}{{a}}{{a}}").unwrap_err().problem,
        TemplateProblem::TooManyVariables { limit: 2 }
    ));
    let source = variables(&[("a", &[b'x'; 30])]);
    let budget = Budget::new(limits);
    assert!(parse("{{a}}").unwrap().resolve(&source, budget).is_ok());
    assert!(
        parse("{{a}}{{a}}")
            .unwrap()
            .resolve(&source, budget)
            .is_err()
    );
}

fn syntax() -> impl Strategy<Value = Vec<u8>> {
    let piece = prop_oneof![
        prop::sample::select(vec![
            "{{", "}}", "{", "}", "\\", "\"", "|", "??", "(", ")", ",", "=", ".", " ", "a", "url",
            "hex", "replace", "\\x41", "-1", "true", "\n",
        ])
        .prop_map(|text| text.as_bytes().to_vec()),
        prop::collection::vec(any::<u8>(), 0..4),
    ];
    prop::collection::vec(piece, 0..30).prop_map(|pieces| pieces.concat())
}

proptest! {
    #[test]
    fn parsing_never_panics_and_spans_are_inside(text in syntax()) {
        match parse(&text) {
            Ok(template) => {
                for (_, span) in template.variables() {
                    prop_assert!(text[span].starts_with(b"{{"));
                }
            }
            Err(error) => prop_assert!(error.span.start <= error.span.end && error.span.end <= text.len()),
        }
    }

    #[test]
    fn quoted_data_resolves_to_itself(data in syntax()) {
        let quoted = Authored::quoting(Actor::User, &Untrusted::new(data.clone()));
        prop_assert_eq!(fill(quoted.text(), &Variables::new()).unwrap(), data);
    }

    #[test]
    fn other_bytes_are_kept(before in any::<Vec<u8>>(), after in any::<Vec<u8>>(), value in any::<Vec<u8>>()) {
        let clean = |bytes: &[u8]| !bytes.windows(2).any(|pair| pair == b"{{")
            && !matches!(bytes.last(), Some(b'\\' | b'{'));
        prop_assume!(clean(&before) && clean(&after));
        let text = [before.as_slice(), b"{{v}}", &after].concat();
        let expected = [before.as_slice(), &value, &after].concat();
        prop_assert_eq!(fill(text, &variables(&[("v", &value)])).unwrap(), expected);
    }
}
