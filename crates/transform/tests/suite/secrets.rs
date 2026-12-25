//! Secrets must never reach anything that can be shown.

use proptest::prelude::*;
use rawbyte_core::Actor;
use rawbyte_secrets::{AccessReason, Redactor};
use rawbyte_transform::{
    Access, Authored, Budget, Chain, Limits, Registry, Resolved, StepSpec, Template, Value,
    Variables,
};

use crate::{Log, secret, variable};

const TOKEN: &[u8] = b"hunter2-s3cr3t!";

fn source(token: &[u8]) -> Variables {
    let mut variables = Variables::new();
    variables.set_secret("admin.token".parse().unwrap(), secret("token", token));
    variables.set_secret(
        "api.key".parse().unwrap(),
        secret("key", "0123456789abcdef"),
    );
    variables.set_text("user".parse().unwrap(), "joe");
    variables
}

fn with_resolved(text: &str, token: &[u8], check: impl FnOnce(&Resolved<'_>)) {
    let limits = Limits::default();
    let text = Authored::by(Actor::User, text.into());
    let template = Template::parse(text, &Registry::standard(), &limits).unwrap();
    let source = source(token);
    check(&template.resolve(&source, Budget::new(limits)).unwrap());
}

#[test]
fn a_label_is_shown_and_the_value_is_sent() {
    with_resolved("Bearer {{admin.token}} {{user}}", TOKEN, |resolved| {
        let log = Log::default();
        assert_eq!(resolved.shown().to_bytes(), b"Bearer {{test.token}} joe");
        assert!(resolved.has_secrets());
        assert!(log.0.borrow().is_empty());
        let outgoing = resolved
            .assemble(&log, Budget::new(Limits::default()))
            .unwrap();
        assert_eq!(outgoing.wire_bytes(), b"Bearer hunter2-s3cr3t! joe");
        assert_eq!(
            log.0.into_inner(),
            [("{{test.token}}".to_owned(), AccessReason::Send)]
        );
        assert_eq!(format!("{outgoing:?}"), "Outgoing(..)");
    });
}

#[test]
fn a_transformed_secret_is_shown_as_its_label() {
    for (text, sent) in [
        ("{{admin.token | base64}}", "aHVudGVyMi1zM2NyM3Qh"),
        ("{{admin.token | slice(0, 3)}}", "hun"),
        ("{{admin.token | reverse | hex | upper}}", "21743372633373"),
    ] {
        with_resolved(text, TOKEN, |resolved| {
            assert_eq!(resolved.shown().to_bytes(), b"{{test.token}}");
            let log = Log::default();
            let outgoing = resolved
                .assemble(&log, Budget::new(Limits::default()))
                .unwrap();
            assert!(outgoing.wire_bytes().starts_with(sent.as_bytes()));
        });
    }
}

#[test]
fn a_secret_parameter_hides_the_result() {
    with_resolved("{{user | hmac_sha256(api.key)}}", TOKEN, |resolved| {
        assert_eq!(resolved.shown().to_bytes(), b"{{test.key}}");
    });
    with_resolved("{{user | suffix(admin.token)}}", TOKEN, |resolved| {
        assert_eq!(resolved.shown().to_bytes(), b"{{test.token}}");
    });
    with_resolved(
        "{{admin.token | hmac_sha256(api.key)}}",
        TOKEN,
        |resolved| {
            assert_eq!(resolved.shown().to_bytes(), b"{{test.token}}{{test.key}}");
        },
    );
}

#[test]
fn an_error_says_nothing_about_a_secret() {
    with_resolved(
        "{{admin.token | url_decode}}",
        b"abc%zz-secret",
        |resolved| {
            let log = Log::default();
            let error = resolved
                .assemble(&log, Budget::new(Limits::default()))
                .unwrap_err();
            let shown = format!("{error} {error:?}");
            assert!(
                !shown.contains("zz") && !shown.contains("offset: Some"),
                "{shown}"
            );
        },
    );
}

#[test]
fn a_secret_typed_into_the_text_can_be_redacted() {
    with_resolved("{{user}} hunter2-s3cr3t!", TOKEN, |resolved| {
        let secret = secret("token", TOKEN);
        let redactor = Redactor::new([&secret], &Log::default()).unwrap();
        assert_eq!(
            resolved.shown().to_redacted_bytes(&redactor),
            b"joe {{test.token}}"
        );
    });
}

#[test]
fn decoder_steps_hide_what_a_secret_flowed_into() {
    let limits = Limits::default();
    let steps = [
        StepSpec::new("upper"),
        StepSpec::new("suffix").with("text", variable("admin.token")),
        StepSpec::new("hex"),
    ];
    let chain = Chain::new(steps, &Registry::standard(), &limits).unwrap();
    let log = Log::default();
    let access = Access {
        reason: AccessReason::RevealToPerson,
        log: &log,
    };
    let source = source(TOKEN);
    let run = chain
        .run(
            &Value::text(b"a".as_slice()),
            &source,
            Budget::new(limits),
            access,
        )
        .unwrap();
    assert_eq!(run.outputs[0].visible(), Some(b"A".as_slice()));
    assert_eq!(run.outputs[1].visible(), None);
    assert_eq!(run.outputs[2].visible(), None);
    assert_eq!(run.outputs[2].shown().to_bytes(), b"{{test.token}}");
    assert!(!format!("{run:?}").contains("hunter2"));
    assert_eq!(log.0.borrow().len(), 1);
    assert_eq!(
        run.outputs[1].reveal(access, <[u8]>::to_vec),
        b"Ahunter2-s3cr3t!"
    );
    assert_eq!(log.0.borrow().len(), 2);
}

#[test]
fn a_decoder_failure_says_nothing_about_a_secret() {
    let limits = Limits::default();
    let chain = Chain::new(
        [StepSpec::new("url_decode")],
        &Registry::standard(),
        &limits,
    )
    .unwrap();
    let secret = secret("token", "abc%zz");
    let access = Access {
        reason: AccessReason::RevealToPerson,
        log: &Log::default(),
    };
    let run = |input: Value<'_>| {
        let run = chain.run(&input, &Variables::new(), Budget::new(limits), access);
        format!("{:?}", run.unwrap().failure.unwrap())
    };
    assert!(run(Value::text(b"abc%zz".as_slice())).contains("Some(3)"));
    assert!(run(Value::secret(&secret)).contains("offset: None"));
}

/// Every transform that works without parameters.
fn simple_transforms() -> Vec<String> {
    Registry::standard()
        .definitions()
        .filter(|definition| {
            definition
                .params
                .iter()
                .all(|param| param.default.is_some())
        })
        .map(|definition| definition.name.to_string())
        .collect()
}

proptest! {
    #[test]
    fn no_form_of_a_secret_is_ever_shown(
        token in prop::collection::vec(any::<u8>(), 8..40),
        names in prop::collection::vec(prop::sample::select(simple_transforms()), 0..4),
    ) {
        let pipes: Vec<_> = names.iter().map(|name| format!(" | {name}")).collect();
        let pipes = pipes.concat();
        let text = format!("a {{{{admin.token{pipes}}}}} b {{{{user | suffix(admin.token){pipes}}}}}");
        with_resolved(&text, &token, |resolved| {
            let secret = secret("token", token.clone());
            let redactor = Redactor::new([&secret], &Log::default()).unwrap();
            let shown = resolved.shown();
            assert_eq!(shown.to_bytes(), b"a {{test.token}} b {{test.token}}");
            assert!(!redactor.finds(&shown.to_bytes()));
            assert!(!redactor.finds(format!("{shown:?}").as_bytes()));
            match resolved.assemble(&Log::default(), Budget::new(Limits::default())) {
                Ok(outgoing) => {
                    // The oracle works: without transforms it does find the value for sending.
                    assert!(!names.is_empty() || redactor.finds(outgoing.wire_bytes()));
                    assert!(!redactor.finds(format!("{outgoing:?}").as_bytes()));
                }
                Err(error) => assert!(!redactor.finds(format!("{error} {error:?}").as_bytes())),
            }
        });
    }
}
