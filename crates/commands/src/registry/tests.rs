use std::{collections::HashMap, future::ready};

use proptest::prelude::*;
use rawbyte_core::{ErrorCode, PermissionClass, Risk};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Registry, RegistryError, check_schema, schema};
use crate::{
    Action, Caller, Command, Context, Definition, Effect, Outcome, Preview, Undo,
    testing::{Probe, World},
};
use rawbyte_core::CommandError;

fn definition(name: &'static str) -> Definition {
    Definition::new(name, "Reads.", PermissionClass::Read, Risk::Passive)
}

fn register(definition: Definition) -> Result<(), RegistryError> {
    Registry::new().register(Probe {
        definition,
        ..Probe::read()
    })
}

#[test]
fn names_have_one_form() {
    assert_eq!(register(definition("traffic.search_2")), Ok(()));
    for name in [
        "",
        "traffic",
        "traffic.",
        ".search",
        "a.b.c",
        "Traffic.search",
        "a b.c",
        "a.2b",
        "a.b-c",
        "a.b\n",
    ] {
        assert_eq!(
            register(definition(name)),
            Err(RegistryError::InvalidName(name))
        );
    }
    assert_eq!(
        register(definition("a.b").tool("Bad-Tool")),
        Err(RegistryError::InvalidTool("Bad-Tool"))
    );
}

#[test]
fn a_name_or_tool_can_be_taken_only_once() {
    let mut registry = Registry::new();
    let mut add = |definition| {
        registry.register(Probe {
            definition,
            ..Probe::read()
        })
    };
    assert_eq!(add(definition("a.b").tool("a_b")), Ok(()));
    assert_eq!(add(definition("a.b")), Err(RegistryError::Duplicate("a.b")));
    assert_eq!(
        add(definition("a.c").tool("a_b")),
        Err(RegistryError::Duplicate("a_b"))
    );
}

#[test]
fn contradictory_definitions_are_refused() {
    let of = |class, risk| Definition::new("a.b", "Works.", class, risk);
    let write = of(PermissionClass::Write, Risk::Passive);
    assert_eq!(register(write.clone()), Ok(()));
    assert_eq!(register(write.clone().cannot_undo("It is gone.")), Ok(()));
    for bad in [
        Definition::new("a.b", "", PermissionClass::Read, Risk::Passive),
        write.clone().undo(Undo::NotNeeded),
        write.cannot_undo(""),
        definition("a.b").undo(Undo::Supported),
        definition("a.b").cannot_undo("It reads."),
        of(PermissionClass::Read, Risk::Low),
        of(PermissionClass::Write, Risk::Low),
        of(PermissionClass::Send, Risk::Passive),
        of(PermissionClass::Send, Risk::Low).undo(Undo::Supported),
        definition("a.b").person_only().tool("a_b"),
        definition("a.b").timeout(std::time::Duration::ZERO),
        definition("a.b").max_input(usize::MAX),
    ] {
        assert!(
            matches!(
                register(bad.clone()),
                Err(RegistryError::Inconsistent { .. })
            ),
            "{bad:?}"
        );
    }
}

#[derive(Deserialize, JsonSchema)]
#[expect(dead_code, reason = "only the schema matters")]
struct Open {
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "only the schema matters")]
struct Nested {
    items: Vec<Option<Open>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "only the schema matters")]
struct Untyped {
    any: Value,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "only the schema matters")]
struct Closed {
    /// A field may have the name of a schema keyword.
    properties: String,
    choice: Choice,
    names: HashMap<String, u8>,
    maybe: Option<Box<Closed>>,
    pair: (u8, String),
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind", deny_unknown_fields)]
#[expect(dead_code, reason = "only the schema matters")]
enum Choice {
    One { value: u8 },
    Two,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind")]
#[expect(dead_code, reason = "only the schema matters")]
enum OpenChoice {
    One { value: u8 },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "only the schema matters")]
struct HoldsOpenChoice {
    choice: OpenChoice,
}

#[test]
fn an_input_type_that_ignores_unknown_fields_is_refused_at_any_depth() {
    let check = |schema: Value| check_schema("a.b", "input", &schema, true);
    assert_eq!(check(schema::<Closed>()), Ok(()));
    for (name, open) in [
        ("top", schema::<Open>()),
        ("nested", schema::<Nested>()),
        ("untyped", schema::<Untyped>()),
        ("variant", schema::<HoldsOpenChoice>()),
        ("not an object", schema::<String>()),
    ] {
        assert!(
            matches!(check(open), Err(RegistryError::Schema { .. })),
            "{name}"
        );
    }
}

#[test]
fn a_hidden_command_looks_exactly_like_a_missing_one() {
    let world = World::new(|registry, _| {
        registry.register(Probe::read()).unwrap();
        registry
            .register(Probe {
                definition: definition("test.secret").person_only(),
                ..Probe::read()
            })
            .unwrap();
        registry
            .register(Probe {
                definition: definition("test.other").tool("test_other"),
                ..Probe::read()
            })
            .unwrap();
    });
    crate::lock(&world.policy.hidden).push("test.other");
    let names = |caller: &Caller| -> Vec<_> {
        world
            .executor
            .commands(caller)
            .map(|command| command.definition().name)
            .collect()
    };
    let (agent, person) = (world.agent(), world.person());
    assert_eq!(names(&agent), ["test.read"]);
    assert_eq!(names(&person), ["test.other", "test.read", "test.secret"]);

    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let _guard = runtime.enter();
    let error = |name: &str, input: &str| {
        let call = crate::Call::new(agent.clone(), name, input);
        world.executor.start(call).err().unwrap()
    };
    let missing = error("test.missing", "{}");
    assert_eq!(missing.code, ErrorCode::UnknownCommand);
    // Bad input must not reveal that a hidden command exists either.
    for name in ["test.secret", "test.other", "test_other"] {
        for input in ["{}", "not json", r#"{"x":1}"#] {
            assert_eq!(error(name, input), missing, "{name}");
        }
    }
}

#[test]
fn input_is_checked_for_size_fields_and_types() {
    let world = World::new(|registry, _| {
        registry
            .register(Probe {
                definition: definition("test.read").max_input(40),
                ..Probe::read()
            })
            .unwrap();
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let _guard = runtime.enter();
    let code = |input: &str| {
        let call = crate::Call::new(world.person(), "test.read", input);
        world.executor.start(call).err().map(|error| error.code)
    };
    assert_eq!(code(r#"{"text":"a"}"#), None);
    assert_eq!(code(&format!("{{}}{}", " ".repeat(38))), None);
    assert_eq!(
        code(&format!("{{}}{}", " ".repeat(39))),
        Some(ErrorCode::TooLarge)
    );
    for bad in [
        "",
        "null",
        "[]",
        "{",
        "{}{}",
        r#"{"actor":{"kind":"user"}}"#,
        r#"{"text":1}"#,
        r#"{"count":-1}"#,
        r#"{"count":4294967296}"#,
        "\u{0}",
    ] {
        assert_eq!(code(bad), Some(ErrorCode::InvalidInput), "{bad:?}");
    }
    let nested = "[".repeat(100_000);
    let call = crate::Call::new(world.person(), "test.read", nested);
    assert!(world.executor.start(call).is_err());
}

struct BadOutput;

#[derive(Serialize, JsonSchema)]
struct Item {
    id: u8,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Nothing {}

impl Command for BadOutput {
    type Input = Nothing;
    type Work = ();
    type Output = Vec<Item>;

    fn definition(&self) -> Definition {
        definition("test.list")
    }

    fn prepare(
        &self,
        _: &Nothing,
        _: &Caller,
    ) -> impl Future<Output = Result<(Action, ()), CommandError>> + Send {
        let action = Action::new(Effect::ReadProject, Preview::new("Read."));
        ready(Ok((action, ())))
    }

    fn run(
        &self,
        (): (),
        _: Context,
    ) -> impl Future<Output = Result<Outcome<Vec<Item>>, CommandError>> + Send {
        ready(Ok(Outcome::new(vec![Item { id: 1 }], "Read.")))
    }
}

#[test]
fn an_output_that_is_not_an_object_is_refused() {
    assert!(matches!(
        Registry::new().register(BadOutput),
        Err(RegistryError::Schema { side: "output", .. })
    ));
}

#[test]
fn schemas_are_published_with_the_command() {
    let mut registry = Registry::new();
    registry.register(Probe::read()).unwrap();
    let command = registry.all().next().unwrap();
    assert_eq!(command.input_schema()["additionalProperties"], json!(false));
    assert!(command.input_schema()["properties"]["count"].is_object());
    assert!(command.output_schema()["properties"]["run"].is_object());
}

proptest! {
    #[test]
    fn hostile_input_never_panics(input in prop::collection::vec(any::<u8>(), 0..200)) {
        let mut registry = Registry::new();
        registry.register(Probe::read()).unwrap();
        let _ = registry.all().next().unwrap().decode(&input);
    }
}
