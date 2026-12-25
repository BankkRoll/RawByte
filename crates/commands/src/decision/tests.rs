use rawbyte_core::{AgentMode, ErrorCode, PermissionClass, Risk};

use super::{
    Acting, Conditions, Decision, Refusal, Row, Rule, Situation, TABLE, decide, decide_with,
    records_first, refuse_early, situations,
};
use crate::command::{Definition, Effect, Undo};

const PERSON: Acting = Acting::Person;
const OFF: Acting = Acting::InMode(AgentMode::Off);
const WATCH: Acting = Acting::InMode(AgentMode::Watch);
const ASK: Acting = Acting::InMode(AgentMode::Ask);
const AUTO: Acting = Acting::InMode(AgentMode::AutoInScope);

const NONE: Conditions = Conditions {
    within_budget: false,
    change_in_plan: false,
    identity_in_plan: false,
    denial_of_service_on: false,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Expect {
    Allow,
    Ask,
    Deny,
}

fn answer(acting: Acting, found: &[Situation], conditions: Conditions) -> Expect {
    match decide(acting, found, conditions) {
        Decision::Allow => Expect::Allow,
        Decision::Ask(_) => Expect::Ask,
        Decision::Deny(_) => Expect::Deny,
    }
}

/// Every row without any plan or switch, written out by hand: person, Off, Watch, Ask, Auto.
#[test]
fn every_row_in_every_mode() {
    use Expect::{Allow as A, Ask as Q, Deny as D};
    use Situation as S;
    let expected = [
        (S::ReadProject, [A, D, A, A, A]),
        (S::ChangeLocal, [A, D, Q, A, A]),
        (S::ChangeLocalForGood, [A, D, Q, Q, Q]),
        (S::SendRead, [A, D, D, Q, Q]),
        (S::SendChange, [A, D, D, Q, Q]),
        (S::OtherIdentity, [A, D, D, Q, Q]),
        (S::HighRisk, [A, D, D, Q, Q]),
        (S::DenialOfService, [D, D, D, D, D]),
        (S::OutOfScope, [D, D, D, D, D]),
        (S::RevealSecret, [A, D, D, Q, Q]),
        (S::ChangeControls, [A, D, D, D, D]),
        (S::DeleteForGood, [A, D, D, D, D]),
    ];
    assert_eq!(TABLE.len(), expected.len());
    for (situation, answers) in expected {
        assert_eq!(
            TABLE
                .iter()
                .filter(|row| row.situation == situation)
                .count(),
            1,
            "{situation:?}"
        );
        for (acting, expected) in [PERSON, OFF, WATCH, ASK, AUTO].into_iter().zip(answers) {
            assert_eq!(
                answer(acting, &[situation], NONE),
                expected,
                "{situation:?} as {acting:?}"
            );
        }
    }
}

/// Each condition changes only the rows it belongs to, and only in Auto in scope mode.
#[test]
fn a_plan_only_helps_where_the_table_says_so() {
    let budget = Conditions {
        within_budget: true,
        ..NONE
    };
    let change = Conditions {
        change_in_plan: true,
        ..NONE
    };
    let planned_change = Conditions {
        within_budget: true,
        ..change
    };
    let identity = Conditions {
        identity_in_plan: true,
        ..NONE
    };
    for row in TABLE {
        for conditions in [budget, change, planned_change, identity] {
            let helps = match row.situation {
                Situation::SendRead => conditions.within_budget,
                Situation::SendChange => conditions == planned_change,
                Situation::OtherIdentity => conditions == identity,
                _ => false,
            };
            for acting in [PERSON, OFF, WATCH, ASK, AUTO] {
                let expected = if helps && acting == AUTO {
                    Expect::Allow
                } else {
                    answer(acting, &[row.situation], NONE)
                };
                assert_eq!(
                    answer(acting, &[row.situation], conditions),
                    expected,
                    "{:?} as {acting:?} with {conditions:?}",
                    row.situation
                );
            }
        }
    }
}

#[test]
fn denial_of_service_still_asks_after_a_person_switched_it_on() {
    let on = Conditions {
        denial_of_service_on: true,
        within_budget: true,
        change_in_plan: true,
        identity_in_plan: true,
    };
    let found = [Situation::SendRead, Situation::DenialOfService];
    assert_eq!(answer(PERSON, &found, on), Expect::Allow);
    assert_eq!(answer(OFF, &found, on), Expect::Deny);
    assert_eq!(answer(WATCH, &found, on), Expect::Deny);
    assert_eq!(answer(ASK, &found, on), Expect::Ask);
    assert_eq!(answer(AUTO, &found, on), Expect::Ask);
}

#[test]
fn the_strictest_situation_wins_in_any_order() {
    for first in TABLE {
        for second in TABLE {
            for acting in [PERSON, OFF, WATCH, ASK, AUTO] {
                for conditions in [NONE, Conditions::BEST] {
                    let one = answer(acting, &[first.situation], conditions);
                    let two = answer(acting, &[second.situation], conditions);
                    let expected = if one == Expect::Deny || two == Expect::Deny {
                        Expect::Deny
                    } else if one == Expect::Ask || two == Expect::Ask {
                        Expect::Ask
                    } else {
                        Expect::Allow
                    };
                    for pair in [
                        [first.situation, second.situation],
                        [second.situation, first.situation],
                    ] {
                        assert_eq!(answer(acting, &pair, conditions), expected, "{pair:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn what_no_rule_covers_is_refused() {
    assert_eq!(
        decide(PERSON, &[], Conditions::BEST),
        Decision::Deny(Refusal::NoRule)
    );
    let short: &[Row] = &[Row {
        situation: Situation::ReadProject,
        person: Rule::Allow,
        off: Rule::Allow,
        watch: Rule::Allow,
        ask: Rule::Allow,
        auto_in_scope: Rule::Allow,
    }];
    let found = [Situation::ReadProject, Situation::SendRead];
    assert_eq!(
        decide_with(short, PERSON, &found, Conditions::BEST),
        Decision::Deny(Refusal::NoRule)
    );
    // Off refuses even when a row is wrong.
    assert_eq!(
        decide_with(short, OFF, &found[..1], Conditions::BEST),
        Decision::Deny(Refusal::Off)
    );
}

#[test]
fn an_action_is_in_every_situation_that_applies() {
    assert_eq!(
        situations(
            Effect::SendChange,
            Undo::NotNeeded,
            Risk::High,
            true,
            true,
            true
        ),
        [
            Situation::SendChange,
            Situation::OtherIdentity,
            Situation::HighRisk,
            Situation::DenialOfService,
            Situation::OutOfScope,
        ]
    );
    let local = |undo| {
        situations(
            Effect::ChangeLocal,
            undo,
            Risk::Passive,
            false,
            false,
            false,
        )
    };
    assert_eq!(local(Undo::Supported), [Situation::ChangeLocal]);
    assert_eq!(
        local(Undo::Impossible { reason: "x" }),
        [Situation::ChangeLocalForGood]
    );
}

#[test]
fn scope_is_the_reason_that_a_caller_sees() {
    let found = [
        Situation::SendRead,
        Situation::DenialOfService,
        Situation::OutOfScope,
    ];
    let Decision::Deny(refusal) = decide(ASK, &found, NONE) else {
        panic!("it was not refused");
    };
    assert_eq!(refusal.error().code, ErrorCode::OutOfScope);
}

#[test]
fn hopeless_commands_are_refused_before_they_look_at_anything() {
    for class in PermissionClass::ALL {
        let definition = Definition::new("a.b", "Works.", class, Risk::Low);
        assert_eq!(refuse_early(OFF, &definition), Some(Refusal::Off));
        assert_eq!(
            refuse_early(WATCH, &definition).is_some(),
            records_first(class)
        );
        for acting in [PERSON, ASK, AUTO] {
            assert_eq!(refuse_early(acting, &definition), None, "{class:?}");
        }
    }
}
