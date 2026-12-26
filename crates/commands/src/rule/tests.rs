use std::{collections::BTreeSet, sync::Arc, time::Duration};

use proptest::prelude::*;
use rawbyte_core::{
    Actor, ErrorCode, PermissionClass, Risk, Timestamp,
    id::{ApprovalId, ClientId, IdentityId, ProjectId, RunId},
};
use serde_json::{Value, json};

use super::{
    Facts, OfferedRule, PROJECT_LIFETIME, Pattern, Place, RUN_LIFETIME, Reach, Rules, StoredRule,
    Unit,
};
use crate::{Action, ActionHash, Caller, Definition, Effect, Preview, decision::Situation};

fn definition(class: PermissionClass) -> Definition {
    Definition::new("test.send", "Sends.", class, Risk::Low)
}

fn places(names: &[&str]) -> Option<BTreeSet<Place>> {
    names.iter().map(|name| name.parse().ok()).collect()
}

fn facts<'a>(
    definition: &'a Definition,
    action: &'a Action,
    situations: &'a [Situation],
) -> Facts<'a> {
    Facts {
        definition,
        action,
        hash: ActionHash::of_input("test.send", &json!(action.targets), None),
        situations,
        places: action
            .targets
            .iter()
            .map(|target| target.parse().ok())
            .collect(),
    }
}

fn send(effect: Effect, targets: &[&str]) -> Action {
    targets.iter().fold(
        Action::new(effect, Preview::new("Send.")),
        |action, target| action.target(*target),
    )
}

fn agent() -> Caller {
    Caller::new(Actor::Agent { run: RunId::new() }, ProjectId::new())
}

fn client() -> Caller {
    let actor = Actor::McpClient {
        client: ClientId::new(),
    };
    Caller::new(actor, ProjectId::new())
}

const HOST: &str = "https://a.test:443";

/// Gives a rule for read requests to [`HOST`].
fn give(rules: &Rules, caller: &Caller, reach: Reach) -> ApprovalId {
    let id = ApprovalId::new();
    let definition = definition(PermissionClass::Send);
    let action = send(Effect::SendRead, &[HOST]);
    let draft = facts(&definition, &action, &[Situation::SendRead])
        .draft(&[])
        .unwrap();
    rules.add(id, caller, draft, reach).unwrap();
    id
}

fn covered(rules: &Arc<Rules>, caller: &Caller) -> bool {
    let definition = definition(PermissionClass::Send);
    let action = send(Effect::SendRead, &[HOST]);
    rules
        .take(caller, &facts(&definition, &action, &[Situation::SendRead]))
        .is_some()
}

fn in_a_day() -> Reach {
    Reach::Until(Timestamp::now().saturating_add(Duration::from_hours(24)))
}

#[test]
fn a_place_has_one_spelling() {
    for good in [
        "https://a.test:443",
        "http://[::1]:80",
        "wss://10.0.0.1:8443",
    ] {
        assert!(good.parse::<Place>().is_ok(), "{good}");
    }
    for bad in [
        "a.test",
        "https://a.test",
        "https://A.test:443",
        "HTTPS://a.test:443",
        "https://a.test:0443",
        "https://a.test:0",
        "https://a.test:99999",
        "https://a.test.:443",
        "https://a.test:443/x",
        "https://user@a.test:443",
        "https://\u{430}.test:443",
        "https://a.test, and everywhere:443",
        "https://[a.test]:443",
        "https://:443",
        "://a.test:443",
    ] {
        assert!(bad.parse::<Place>().is_err(), "{bad}");
    }
}

/// Whatever cannot be stated exactly becomes the narrowest rule.
#[test]
fn a_rule_is_only_as_wide_as_its_words_can_be_exact() {
    use Situation as S;
    let many: Vec<_> = (0..6).map(|n| format!("https://{n}.test:443")).collect();
    let many: Vec<_> = many.iter().map(String::as_str).collect();
    let change = |targets: &[&str]| send(Effect::SendChange, targets);
    let normal = PermissionClass::Send;
    for (class, action, situations, expected) in [
        (
            normal,
            send(Effect::SendRead, &[HOST]),
            vec![S::SendRead],
            "places",
        ),
        (
            normal,
            send(Effect::SendRead, &["odd"]),
            vec![S::SendRead],
            "action",
        ),
        (
            normal,
            send(Effect::SendRead, &many),
            vec![S::SendRead],
            "action",
        ),
        (
            normal,
            change(&[HOST]).variant("POST"),
            vec![S::SendChange],
            "targets",
        ),
        (normal, change(&[HOST]), vec![S::SendChange], "action"),
        (
            normal,
            change(&many).variant("POST"),
            vec![S::SendChange],
            "action",
        ),
        (
            normal,
            change(&[HOST]).variant("POST, and all others"),
            vec![S::SendChange],
            "action",
        ),
        (
            normal,
            change(&[HOST]).variant("POST"),
            vec![S::SendChange, S::HighRisk],
            "action",
        ),
        (
            PermissionClass::Destructive,
            change(&[HOST]).variant("POST"),
            vec![S::SendChange],
            "action",
        ),
        (
            normal,
            send(Effect::SendRead, &[HOST]),
            vec![S::SendRead, S::DenialOfService],
            "none",
        ),
        (
            PermissionClass::Sensitive,
            send(Effect::ChangeControls, &[]),
            vec![S::ChangeControls],
            "none",
        ),
        (
            PermissionClass::Destructive,
            send(Effect::DeleteForGood, &[]),
            vec![S::DeleteForGood],
            "none",
        ),
        (
            PermissionClass::Write,
            send(Effect::ChangeLocal, &[]),
            vec![S::ChangeLocal],
            "command",
        ),
    ] {
        let definition = definition(class);
        let found = facts(&definition, &action, &situations)
            .draft(&[])
            .map_or("none", |draft| match draft.pattern {
                Pattern::Action(_) => "action",
                Pattern::Targets(_) => "targets",
                Pattern::Places(_) => "places",
                Pattern::Command => "command",
            });
        assert_eq!(found, expected, "{situations:?} {action:?}");
    }
}

/// Everything is the same except one fact that the words of the rule do not include.
#[test]
fn one_different_fact_is_enough_to_ask() {
    use Situation as S;
    let sends = definition(PermissionClass::Send);
    let other = Definition::new("test.other", "Sends.", PermissionClass::Send, Risk::Low);
    let identity = IdentityId::new();
    let plain = || send(Effect::SendRead, &[HOST]);
    let own = [S::SendRead];
    let borrowed = [S::SendRead, S::OtherIdentity];

    let action = plain();
    let rule = facts(&sends, &action, &own).draft(&[]).unwrap();
    assert!(rule.covers(&facts(&sends, &action, &own)));
    assert!(!rule.covers(&facts(&other, &action, &own)));
    assert!(!rule.covers(&facts(&sends, &action, &borrowed)));

    let action = plain().identity(identity);
    let rule = facts(&sends, &action, &borrowed).draft(&[]).unwrap();
    assert!(rule.covers(&facts(&sends, &action, &borrowed)));
    let someone = plain().identity(IdentityId::new());
    assert!(!rule.covers(&facts(&sends, &someone, &borrowed)));
}

#[test]
fn only_plain_reads_of_an_agent_or_client_may_outlast_the_run() {
    let definition = definition(PermissionClass::Send);
    let offered = |caller: &Caller, situations: &[Situation]| {
        let action = send(Effect::SendRead, &[HOST]);
        let draft = facts(&definition, &action, situations).draft(&[])?;
        OfferedRule::new(&draft, caller)
    };
    let read = [Situation::SendRead];
    assert!(offered(&agent(), &read).unwrap().until_date.is_some());
    let outside = offered(&client(), &read).unwrap();
    assert!(outside.until_date.is_some() && outside.for_run.is_none());
    let other = [Situation::SendRead, Situation::OtherIdentity];
    assert!(offered(&agent(), &other).unwrap().until_date.is_none());
    let script = Caller::new(Actor::Script { name: "s".into() }, ProjectId::new());
    assert_eq!(offered(&script, &read), None);
    let person = Caller::new(Actor::User, ProjectId::new());
    assert_eq!(offered(&person, &read), None);
}

#[tokio::test(start_paused = true)]
async fn a_rule_belongs_to_one_caller_and_ends_with_run_project_client_and_time() {
    let rules = Arc::new(Rules::default());
    let caller = agent();
    let run = || Reach::Run(caller.run().unwrap());
    give(&rules, &caller, run());
    assert!(covered(&rules, &caller));
    let next_run = Caller::new(Actor::Agent { run: RunId::new() }, caller.project());
    assert!(!covered(&rules, &next_run));
    let elsewhere = Caller::new(caller.actor().clone(), ProjectId::new());
    assert!(!covered(&rules, &elsewhere));
    let script = Caller::new(Actor::Script { name: "s".into() }, caller.project())
        .in_run(caller.run().unwrap());
    assert!(!covered(&rules, &script));
    rules.end_run(caller.run().unwrap());
    assert!(!covered(&rules, &caller));

    give(&rules, &caller, run());
    tokio::time::advance(RUN_LIFETIME).await;
    assert!(!covered(&rules, &caller));
    assert!(rules.list(caller.project()).is_empty());

    give(&rules, &caller, in_a_day());
    rules.end_run(caller.run().unwrap());
    assert!(covered(&rules, &next_run));
    rules.close_project(caller.project());
    assert!(!covered(&rules, &caller));

    let outside = client();
    give(&rules, &outside, in_a_day());
    assert!(covered(&rules, &outside));
    let Actor::McpClient { client } = *outside.actor() else {
        panic!("it is a client");
    };
    rules.forget_client(client);
    assert!(!covered(&rules, &outside));
}

#[tokio::test]
async fn only_a_person_can_end_a_rule_directly() {
    let rules = Arc::new(Rules::default());
    let caller = agent();
    let id = give(&rules, &caller, in_a_day());
    let end = |by: &Actor, project| rules.revoke(by, project, id).unwrap_err().code;
    assert_eq!(
        end(caller.actor(), caller.project()),
        ErrorCode::PermissionDenied
    );
    assert_eq!(end(&Actor::User, ProjectId::new()), ErrorCode::NotFound);
    assert!(covered(&rules, &caller));
    rules.revoke(&Actor::User, caller.project(), id).unwrap();
    assert!(!covered(&rules, &caller));
}

#[tokio::test]
async fn a_caller_sees_only_its_own_rules() {
    let rules = Arc::new(Rules::default());
    let caller = agent();
    give(&rules, &caller, in_a_day());
    let other = Caller::new(client().actor().clone(), caller.project());
    assert!(rules.of(&other).is_empty());
    assert_eq!(rules.of(&caller).len(), 1);
    let person = Caller::new(Actor::User, caller.project());
    assert_eq!(rules.of(&person).len(), 1);
}

#[tokio::test]
async fn the_limit_counts_only_what_started() {
    let rules = Arc::new(Rules::default());
    let caller = agent();
    give(&rules, &caller, in_a_day());
    let definition = definition(PermissionClass::Send);
    let action = send(Effect::SendRead, &[HOST]);
    let take = || {
        rules.take(
            &caller,
            &facts(&definition, &action, &[Situation::SendRead]),
        )
    };
    drop(take().unwrap());
    assert_eq!(rules.list(caller.project())[0].used, 0);
    for _ in 0..250 {
        take().unwrap().spend();
    }
    assert!(take().is_none());
    let view = &rules.list(caller.project())[0];
    assert_eq!(
        (view.used, view.limit, view.unit),
        (250, 250, Unit::Requests)
    );
}

fn stored(rules: &Rules, caller: &Caller) -> Vec<Value> {
    rules
        .stored(caller.project())
        .iter()
        .map(|rule| serde_json::to_value(rule).unwrap())
        .collect()
}

#[tokio::test]
async fn stored_rules_return_with_their_count_and_run_rules_do_not() {
    let rules = Arc::new(Rules::default());
    let caller = agent();
    give(&rules, &caller, in_a_day());
    give(&rules, &caller, Reach::Run(caller.run().unwrap()));
    let definition = definition(PermissionClass::Send);
    let action = send(Effect::SendRead, &[HOST]);
    let found = [Situation::SendRead];
    while rules
        .list(caller.project())
        .iter()
        .all(|rule| rule.run.is_some() || rule.used == 0)
    {
        rules
            .take(&caller, &facts(&definition, &action, &found))
            .unwrap()
            .spend();
    }
    let kept = rules.stored(caller.project());
    assert_eq!(kept.len(), 1);
    let next = Arc::new(Rules::default());
    assert_eq!(next.restore(caller.project(), kept.clone()), 1);
    assert_eq!(next.restore(caller.project(), kept), 0);
    assert_eq!(next.list(caller.project())[0].used, 1);
    assert!(covered(&next, &caller));
    let changed = send(Effect::SendRead, &["https://b.test:443"]);
    assert!(
        next.take(&caller, &facts(&definition, &changed, &found))
            .is_none()
    );
}

/// A damaged or edited store must not give more than a person can give.
#[tokio::test]
async fn a_stored_rule_that_nobody_could_give_is_dropped() {
    let rules = Arc::new(Rules::default());
    let caller = agent();
    give(&rules, &caller, in_a_day());
    let good = stored(&rules, &caller).remove(0);
    let now = Timestamp::now();
    let far = now.saturating_add(PROJECT_LIFETIME + Duration::from_hours(1));
    for (field, value) in [
        ("until", json!(far)),
        ("until", json!(now)),
        (
            "created",
            json!(now.saturating_add(Duration::from_hours(1))),
        ),
        ("max_risk", json!("high")),
        ("holder", json!({"kind": "script", "name": "s"})),
        ("places", json!([])),
        ("limit", json!(1_000_000)),
        ("command", json!("a `b` anything")),
        ("variant", json!("x and everything")),
    ] {
        let mut bad = good.clone();
        bad[field] = value.clone();
        let bad: StoredRule = serde_json::from_value(bad).unwrap();
        let count = Rules::default().restore(caller.project(), vec![bad]);
        assert_eq!(count, 0, "{field} {value}");
    }
    for (field, value) in [
        ("places", json!(["https://a.test:443/x"])),
        ("kind", json!("command")),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        assert!(serde_json::from_value::<StoredRule>(bad).is_err());
    }
}

proptest! {
    /// A rule never covers a place that its words do not name.
    #[test]
    fn a_rule_covers_only_named_places(
        given in prop::collection::btree_set(0..8_u8, 1..5),
        asked in prop::collection::btree_set(0..8_u8, 1..5),
    ) {
        let name = |all: &BTreeSet<u8>| -> Vec<String> {
            all.iter().map(|n| format!("https://h{n}.test:443")).collect()
        };
        let definition = definition(PermissionClass::Send);
        let action = |all: &[String]| {
            send(Effect::SendRead, &all.iter().map(String::as_str).collect::<Vec<_>>())
        };
        let (given, asked) = (name(&given), name(&asked));
        let (first, next) = (action(&given), action(&asked));
        let found = [Situation::SendRead];
        let draft = facts(&definition, &first, &found).draft(&[]).unwrap();
        let words = draft.words(&super::Holder::Agent, super::Ends::Run);
        let named = asked.iter().all(|place| words.contains(place.as_str()));
        prop_assert_eq!(draft.covers(&facts(&definition, &next, &found)), named);
    }
}

#[test]
fn a_missing_place_makes_all_places_unknown() {
    assert_eq!(places(&[HOST, "odd"]), None);
}
