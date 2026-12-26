//! The hash that ties an approval to one exact action.

use std::fmt;

use blake3::Hasher;
use rawbyte_core::{
    Risk,
    id::{ApprovalId, IdentityId, ProjectId},
};
use serde_json::Value;

use crate::{approval::Choice, command::Action};

const ACTION: &str = "Rawbyte 2026 action v2";
const INPUT: &str = "Rawbyte 2026 command input v1";

/// Hash of everything that an approval covers: project, command, input, effect, targets, identity,
/// body, risk, every difference and the preview that the person read.
///
/// SECURITY: it is not serializable on purpose. A body can hold a short secret such as a PIN, and a
/// stored hash would let someone guess it offline. It stays in memory, as do approvals.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActionHash([u8; 32]);

impl fmt::Debug for ActionHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ActionHash")
    }
}

impl ActionHash {
    pub(crate) fn of_action(
        project: ProjectId,
        command: &str,
        input: &Value,
        action: &Action,
        risk: Risk,
    ) -> Self {
        let mut encoder = Encoder::new(ACTION);
        encoder.text(&project.to_string());
        encoder.text(command);
        encoder.json(input);
        encoder.text(action.effect.name());
        encoder.text(action.effect.secret_kind().unwrap_or_default());
        encoder.list(action.targets.iter().map(String::as_bytes));
        encoder.option(action.identity.map(|identity| identity.to_string()));
        encoder.list(action.bodies.iter().map(Vec::as_slice));
        encoder.byte(match risk {
            Risk::Passive => 0,
            Risk::Low => 1,
            Risk::Medium => 2,
            Risk::High => 3,
        });
        encoder.byte(u8::from(action.denial_of_service));
        encoder.number(u64::from(action.requests));
        encoder.option(action.variant.clone());
        encoder.length(action.differences.len());
        for difference in &action.differences {
            encoder.text(difference.label);
            encoder.option(difference.before.clone());
            encoder.option(difference.after.clone());
        }
        encoder.list(
            action
                .cautions
                .iter()
                .map(|caution| caution.text().as_bytes()),
        );
        encoder.byte(u8::from(action.states_permission));
        encoder.byte(u8::from(action.tightens));
        encoder.text(action.preview.sentence());
        encoder.length(action.preview.details().len());
        for detail in action.preview.details() {
            encoder.text(detail.label);
            encoder.text(&detail.value.untrusted_content);
        }
        encoder.finish()
    }

    /// Ties an answer to the confirmation, its action, the choice and everything that was shown. Without the key, nobody can make one.
    pub(crate) fn question(
        self,
        key: &[u8; 32],
        id: ApprovalId,
        choice: Choice,
        shown: &str,
    ) -> blake3::Hash {
        let mut encoder = Encoder(Hasher::new_keyed(key));
        encoder.text(&id.to_string());
        encoder.bytes(&self.0);
        encoder.byte(match choice {
            Choice::Once => 0,
            Choice::ThisRun => 1,
            Choice::ProjectUntil(_) => 2,
            Choice::Deny => 3,
        });
        if let Choice::ProjectUntil(until) = choice {
            encoder.text(&until.as_millis().to_string());
        }
        encoder.text(shown);
        encoder.0.finalize()
    }

    /// Covers a command, its input and the identity of the caller, to notice when an operation ID is
    /// reused for something else.
    pub(crate) fn of_input(command: &str, input: &Value, identity: Option<IdentityId>) -> Self {
        let mut encoder = Encoder::new(INPUT);
        encoder.text(command);
        encoder.json(input);
        encoder.option(identity.map(|identity| identity.to_string()));
        encoder.finish()
    }
}

/// Feeds values to the hash so that two different lists of values never produce the same bytes.
///
/// Every variable part is preceded by its length and every choice by a tag. Joining the parts
/// without them would let text move from one field to the next unnoticed.
struct Encoder(Hasher);

impl Encoder {
    fn new(purpose: &str) -> Self {
        Self(Hasher::new_derive_key(purpose))
    }

    fn byte(&mut self, value: u8) {
        self.0.update(&[value]);
    }

    fn number(&mut self, value: u64) {
        self.0.update(&value.to_le_bytes());
    }

    fn length(&mut self, value: usize) {
        self.0.update(&(value as u128).to_le_bytes());
    }

    fn bytes(&mut self, value: &[u8]) {
        self.length(value.len());
        self.0.update(value);
    }

    fn text(&mut self, value: &str) {
        self.bytes(value.as_bytes());
    }

    fn option(&mut self, value: Option<String>) {
        match value {
            None => self.byte(0),
            Some(value) => {
                self.byte(1);
                self.text(&value);
            }
        }
    }

    fn list<'a>(&mut self, values: impl ExactSizeIterator<Item = &'a [u8]>) {
        self.length(values.len());
        for value in values {
            self.bytes(value);
        }
    }

    /// The recursion is bounded, because the JSON parser refuses more than 128 levels.
    fn json(&mut self, value: &Value) {
        match value {
            Value::Null => self.byte(0),
            Value::Bool(value) => {
                self.byte(1);
                self.byte(u8::from(*value));
            }
            Value::Number(number) => {
                self.byte(2);
                self.text(&number.to_string());
            }
            Value::String(text) => {
                self.byte(3);
                self.text(text);
            }
            Value::Array(items) => {
                self.byte(4);
                self.length(items.len());
                for item in items {
                    self.json(item);
                }
            }
            Value::Object(fields) => {
                self.byte(5);
                // Another crate can switch serde_json to insertion order, so sort here.
                let mut fields: Vec<_> = fields.iter().collect();
                fields.sort_unstable_by_key(|(key, _)| key.as_str());
                self.length(fields.len());
                for (key, value) in fields {
                    self.text(key);
                    self.json(value);
                }
            }
        }
    }

    fn finish(&self) -> ActionHash {
        ActionHash(*self.0.finalize().as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rawbyte_core::{
        Risk,
        id::{IdentityId, ProjectId},
    };
    use serde_json::{Value, json};

    use super::ActionHash;
    use crate::{
        command::{Action, Effect, Preview},
        difference::Difference,
    };

    #[derive(Clone, Debug, PartialEq)]
    struct Parts {
        command: String,
        input: Value,
        effect: Effect,
        targets: Vec<String>,
        identity: Option<IdentityId>,
        bodies: Vec<Vec<u8>>,
        risk: Risk,
        denial_of_service: bool,
        requests: u32,
        sentence: String,
        details: Vec<String>,
        variant: Option<String>,
        differences: Vec<(Option<String>, Option<String>)>,
        tightens: bool,
    }

    fn hash(project: ProjectId, parts: &Parts) -> ActionHash {
        let mut preview = Preview::new(parts.sentence.clone());
        for detail in &parts.details {
            preview = preview.detail("Value", detail);
        }
        let mut action = Action::new(parts.effect, preview)
            .requests(parts.requests)
            .denial_of_service(parts.denial_of_service)
            .tightens(parts.tightens);
        action.variant.clone_from(&parts.variant);
        for (before, after) in &parts.differences {
            let mut difference = Difference::added("Value", "");
            difference.before.clone_from(before);
            difference.after.clone_from(after);
            action = action.difference(difference);
        }
        action.targets.clone_from(&parts.targets);
        action.identity = parts.identity;
        action.bodies.clone_from(&parts.bodies);
        ActionHash::of_action(project, &parts.command, &parts.input, &action, parts.risk)
    }

    fn value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            (0_i64..3).prop_map(Value::from),
            "[ab]{0,2}".prop_map(Value::from),
        ];
        leaf.prop_recursive(3, 12, 3, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..3).prop_map(Value::from),
                prop::collection::btree_map("[ab]{0,2}", inner, 0..3)
                    .prop_map(|fields| Value::Object(fields.into_iter().collect())),
            ]
        })
    }

    prop_compose! {
        // A tiny alphabet makes near collisions, such as text moving between fields, common.
        fn parts()(
            command in "[ab]{0,2}",
            input in value(),
            effect in prop_oneof![
                Just(Effect::SendRead),
                Just(Effect::SendChange),
                Just(Effect::RevealSecret { kind: "a" }),
                Just(Effect::RevealSecret { kind: "ab" }),
            ],
            targets in prop::collection::vec("[ab]{0,2}", 0..3),
            identity in prop::option::of(Just("idn_00000000000000000000000000000001".parse().unwrap())),
            bodies in prop::collection::vec(prop::collection::vec(97_u8..99, 0..3), 0..3),
            risk in prop_oneof![Just(Risk::Passive), Just(Risk::Low), Just(Risk::Medium), Just(Risk::High)],
            denial_of_service in any::<bool>(),
            requests in 0_u32..3,
            sentence in "[ab]{0,2}",
            details in prop::collection::vec("[ab]{0,2}", 0..3),
            (variant, differences, tightens) in (
                prop::option::of("[ab]{0,2}"),
                prop::collection::vec((prop::option::of("[ab]{0,2}"), prop::option::of("[ab]{0,2}")), 0..3),
                any::<bool>(),
            ),
        ) -> Parts {
            Parts { command, input, effect, targets, identity, bodies, risk, denial_of_service, requests, sentence, details, variant, differences, tightens }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn different_actions_never_share_a_hash(one in parts(), two in parts()) {
            let project = ProjectId::new();
            prop_assert_eq!(one == two, hash(project, &one) == hash(project, &two));
        }

        #[test]
        fn changing_one_field_changes_the_hash(base in parts(), other in parts(), field in 0..14) {
            let mut changed = base.clone();
            match field {
                0 => changed.command = other.command,
                1 => changed.input = other.input,
                2 => changed.effect = other.effect,
                3 => changed.targets = other.targets,
                4 => changed.identity = other.identity,
                5 => changed.bodies = other.bodies,
                6 => changed.risk = other.risk,
                7 => changed.denial_of_service = other.denial_of_service,
                8 => changed.requests = other.requests,
                9 => changed.sentence = other.sentence,
                10 => changed.variant = other.variant,
                11 => changed.differences = other.differences,
                12 => changed.tightens = other.tightens,
                _ => changed.details = other.details,
            }
            let project = ProjectId::new();
            prop_assert_eq!(base == changed, hash(project, &base) == hash(project, &changed));
        }

        #[test]
        fn text_cannot_move_between_neighbours(left in "[a-c]{1,6}", right in "[a-c]{1,6}") {
            let text = format!("{left}{right}");
            let project = ProjectId::new();
            let whole = Parts {
                command: String::new(), input: Value::Null, effect: Effect::SendRead,
                targets: vec![text], identity: None, bodies: vec![], risk: Risk::Low,
                denial_of_service: false, requests: 1, sentence: String::new(), details: vec![],
                variant: None, differences: vec![], tightens: false,
            };
            let split = Parts { targets: vec![left.clone(), right.clone()], ..whole.clone() };
            let moved = Parts { targets: vec![left], bodies: vec![right.into()], ..whole.clone() };
            prop_assert_ne!(hash(project, &whole), hash(project, &split));
            prop_assert_ne!(hash(project, &whole), hash(project, &moved));
            prop_assert_ne!(hash(project, &split), hash(project, &moved));
        }
    }

    #[test]
    fn another_project_has_another_hash() {
        let action = Action::new(Effect::ReadProject, Preview::new("Read."));
        let hash =
            |project| ActionHash::of_action(project, "a.b", &Value::Null, &action, Risk::Passive);
        assert_ne!(hash(ProjectId::new()), hash(ProjectId::new()));
    }

    #[test]
    fn field_order_in_the_input_does_not_matter() {
        let one: Value = serde_json::from_str(r#"{"a":1,"b":{"c":2,"d":3}}"#).unwrap();
        let two: Value = serde_json::from_str(r#"{"b":{"d":3,"c":2},"a":1}"#).unwrap();
        assert_eq!(
            ActionHash::of_input("a.b", &one, None),
            ActionHash::of_input("a.b", &two, None)
        );
        assert_ne!(
            ActionHash::of_input("a.b", &json!({"a": 1}), None),
            ActionHash::of_input("a.b", &json!({"a": "1"}), None)
        );
    }

    #[test]
    fn the_hash_is_not_printed() {
        let hash = ActionHash::of_input("a.b", &Value::Null, None);
        assert_eq!(format!("{hash:?}"), "ActionHash");
    }
}
