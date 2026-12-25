//! Chains: order, failures, limits and the saved form.

use std::{cell::Cell, sync::Arc};

use rawbyte_secrets::AccessReason;
use rawbyte_transform::{
    Access, Args, BindCause, Budget, Chain, ChainError, ChainRun, Definition, Group, Limits,
    ParamKind, RegisterError, Registry, Sink, StepSpec, Transform, TransformError, Value,
    Variables,
};

use crate::{Log, secret, variable};

fn access(log: &Log) -> Access<'_> {
    Access {
        reason: AccessReason::RevealToPerson,
        log,
    }
}

fn run(steps: &[StepSpec], input: &[u8], budget: Budget<'_>) -> ChainRun {
    let chain = Chain::new(steps.to_vec(), &Registry::standard(), &Limits::default()).unwrap();
    chain
        .run(
            &Value::text(input),
            &Variables::new(),
            budget,
            access(&Log::default()),
        )
        .unwrap()
}

#[test]
fn every_step_has_an_output() {
    let steps = ["url", "base64", "hex"].map(StepSpec::new);
    let run = run(&steps, b"a b", Budget::new(Limits::default()));
    let outputs: Vec<_> = run
        .outputs
        .iter()
        .map(|output| output.visible().unwrap())
        .collect();
    assert_eq!(
        outputs,
        [
            b"a%20b".as_slice(),
            b"YSUyMGI=",
            b"59535579 4d47493d"
                .split(|b| *b == b' ')
                .collect::<Vec<_>>()
                .concat()
                .as_slice()
        ]
    );
    assert_eq!(run.outputs[0].transform(), "url_encode");
    assert!(run.failure.is_none());
}

#[test]
fn a_failure_names_the_step_and_keeps_earlier_outputs() {
    let steps = ["base64_decode", "gzip_decompress", "hex"].map(StepSpec::new);
    let run = run(
        &steps,
        b"aGVsbG8sIGhlbGxvIHdvcmxk",
        Budget::new(Limits::default()),
    );
    assert_eq!(run.outputs.len(), 1);
    assert_eq!(
        run.outputs[0].visible(),
        Some(b"hello, hello world".as_slice())
    );
    let failure = run.failure.unwrap();
    assert_eq!(
        (failure.step, failure.transform.as_str()),
        (1, "gzip_decompress")
    );
    assert_eq!(
        failure.to_string(),
        "step 2 (`gzip_decompress`): the input is not valid gzip"
    );
}

#[test]
fn the_saved_form_is_stable() {
    let registry = Registry::standard();
    let limits = Limits::default();
    let steps = [
        StepSpec::new("hmac_sha256").with("key", variable("api.key")),
        StepSpec::new("prefix").with("text", rawbyte_transform::ArgValue::Text(vec![0xff])),
        StepSpec::new("slice").with("end", 4),
    ];
    let chain = Chain::new(steps, &registry, &limits).unwrap();
    // Changing this text breaks chains that people have saved. Add a new version instead.
    let saved = concat!(
        r#"{"version":1,"steps":["#,
        r#"{"transform":"hmac_sha256","params":{"format":"hex","key":{"variable":"api.key"},"key_format":"raw"}},"#,
        r#"{"transform":"prefix","params":{"text":{"hex":"ff"}}},"#,
        r#"{"transform":"slice","params":{"end":4,"start":0}}]}"#
    );
    assert_eq!(chain.to_json(), saved);
    let loaded = Chain::from_json(saved.as_bytes(), &registry, &limits).unwrap();
    assert_eq!(loaded, chain);
}

#[test]
fn bad_saved_chains_are_refused() {
    let load =
        |json: &str| Chain::from_json(json.as_bytes(), &Registry::standard(), &Limits::default());
    assert_eq!(
        load(r#"{"version":2,"steps":[],"new":1}"#).unwrap_err(),
        ChainError::Version { found: 2 }
    );
    assert!(matches!(load("{"), Err(ChainError::Unreadable { .. })));
    assert!(matches!(
        load(r#"{"version":1,"steps":[],"x":1}"#),
        Err(ChainError::Unreadable { .. })
    ));
    assert!(matches!(
        load(r#"{"version":1,"steps":[{"transform":"nope"}]}"#),
        Err(ChainError::UnknownTransform { step: 0, .. })
    ));
}

#[test]
fn parameters_are_checked_before_running() {
    let build = |step: StepSpec| Chain::new([step], &Registry::standard(), &Limits::default());
    assert!(matches!(
        build(StepSpec::new("repeat")),
        Err(ChainError::MissingParam { .. })
    ));
    assert!(matches!(
        build(StepSpec::new("hex").with("size", 1)),
        Err(ChainError::UnknownParam { .. })
    ));
    for step in [
        StepSpec::new("repeat").with("count", -1),
        StepSpec::new("repeat").with("count", "3"),
        StepSpec::new("sha256").with("format", "octal"),
        StepSpec::new("hex").with("uppercase", 1),
        StepSpec::new("hmac_sha256").with("key", "typed-in-key"),
    ] {
        assert!(matches!(build(step), Err(ChainError::InvalidParam { .. })));
    }
}

#[test]
fn a_key_must_be_a_secret() {
    let step = StepSpec::new("hmac_sha256").with("key", variable("a.key"));
    let chain = Chain::new([step], &Registry::standard(), &Limits::default()).unwrap();
    let mut variables = Variables::new();
    assert_eq!(
        chain.bind(&variables).err().unwrap().cause,
        BindCause::Missing
    );
    variables.set_text("a.key".parse().unwrap(), "plain");
    assert_eq!(
        chain.bind(&variables).err().unwrap().cause,
        BindCause::NotSecret
    );
    variables.set_secret("a.key".parse().unwrap(), secret("key", "hidden"));
    assert!(chain.bind(&variables).is_ok());
}

#[test]
fn the_number_of_steps_is_limited() {
    let limits = Limits {
        max_steps: 3,
        ..Limits::default()
    };
    let steps = vec![StepSpec::new("hex"); 4];
    assert_eq!(
        Chain::new(steps, &Registry::standard(), &limits).unwrap_err(),
        ChainError::TooManySteps { limit: 3 }
    );
}

#[test]
fn sizes_are_limited() {
    let budget = |limits: Limits| Budget::new(limits);
    let failure = |steps: &[StepSpec], input: &[u8], limits: Limits| {
        run(steps, input, budget(limits)).failure.unwrap().error
    };
    let small = Limits {
        max_input: 100,
        max_output: 100,
        max_total: 150,
        ..Limits::default()
    };
    let repeat = StepSpec::new("repeat").with("count", i64::MAX);
    assert_eq!(
        failure(&[repeat], b"x", small),
        TransformError::OutputTooLarge { limit: 100 }
    );
    let pad = StepSpec::new("pad").with("length", i64::MAX);
    assert_eq!(
        failure(&[pad], b"x", small),
        TransformError::OutputTooLarge { limit: 100 }
    );
    assert_eq!(
        failure(&[StepSpec::new("hex")], &[0; 101], small),
        TransformError::InputTooLarge { limit: 100 }
    );
    // Two outputs of 80 bytes fit on their own but not together.
    let steps = [StepSpec::new("reverse"), StepSpec::new("reverse")];
    assert_eq!(
        failure(&steps, &[0; 80], small),
        TransformError::OutputTooLarge { limit: 70 }
    );
}

#[test]
fn a_chain_can_be_cancelled() {
    let calls = Cell::new(0);
    let cancelled = || {
        calls.set(calls.get() + 1);
        calls.get() > 3
    };
    let budget = Budget::new(Limits::default()).cancelled_by(&cancelled);
    let run = run(&vec![StepSpec::new("reverse"); 20], b"x", budget);
    assert_eq!(run.failure.unwrap().error, TransformError::Cancelled);
    assert!(run.outputs.len() < 5);
}

struct Custom(Definition);

impl Transform for Custom {
    fn definition(&self) -> &Definition {
        &self.0
    }

    fn apply(
        &self,
        _: &Args<'_>,
        input: &[u8],
        output: &mut Sink<'_>,
    ) -> Result<(), TransformError> {
        output.put(input)?;
        output.put(b"!")
    }
}

#[test]
fn custom_transforms_cannot_replace_built_in_ones() {
    let mut registry = Registry::standard();
    let mut add = |definition| registry.register(Arc::new(Custom(definition)));
    for name in ["url_encode", "url", "custom.", "custom.A", "custom.a.b"] {
        let definition = Definition::new(name, Group::Custom, "");
        assert_eq!(add(definition), Err(RegisterError::Name), "{name}");
    }
    let shout = || Definition::new("custom.shout", Group::Custom, "Add an exclamation mark");
    assert!(matches!(
        add(shout().alias("url")),
        Err(RegisterError::Definition(_))
    ));
    let twice = shout()
        .required("a", ParamKind::Text, "")
        .required("a", ParamKind::Text, "");
    assert!(matches!(add(twice), Err(RegisterError::Definition(_))));
    let wrong = shout().optional("a", ParamKind::Switch, 1, "");
    assert!(matches!(add(wrong), Err(RegisterError::Definition(_))));
    assert_eq!(add(shout()), Ok(()));
    assert_eq!(add(shout()), Err(RegisterError::Taken));

    let chain = Chain::new(
        [StepSpec::new("custom.shout")],
        &registry,
        &Limits::default(),
    )
    .unwrap();
    let run = chain
        .run(
            &Value::text(b"hey".as_slice()),
            &Variables::new(),
            Budget::new(Limits::default()),
            access(&Log::default()),
        )
        .unwrap();
    assert_eq!(run.outputs[0].visible(), Some(b"hey!".as_slice()));
}
