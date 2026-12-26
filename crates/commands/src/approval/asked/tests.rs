use std::time::Duration;

use rawbyte_core::{
    Actor, ErrorCode, Risk, Timestamp,
    id::{ApprovalId, ProjectId, RunId},
};
use serde_json::{Value as Json, json};

use super::{MAX_QUESTION, MAX_VALUE, MAX_VALUES};
use crate::{
    Redacted,
    approval::{ApprovalRequest, Choice, Description, ShownDetail, ShownDifference},
    rule::{OfferedRule, Unit},
    testing::redactor,
    text::Part,
};

fn shown(text: &str) -> Redacted {
    Redacted::exact(&redactor(), ProjectId::new(), text).unwrap()
}

fn request() -> ApprovalRequest {
    let run = RunId::new();
    let asked = Timestamp::now();
    ApprovalRequest {
        id: ApprovalId::new(),
        project: ProjectId::new(),
        actor: Actor::Agent { run },
        run: Some(run),
        action: Description {
            command: "test.act",
            effect: "send_read",
            sentence: shown("Send one request."),
            undo_note: None,
            differences: Vec::new(),
            cautions: Vec::new(),
            statement: None,
            details: Vec::new(),
            targets: Vec::new(),
            target_count: 0,
            identity: None,
            secret_kind: None,
            requests: 1,
            risk: Risk::Low,
            tightens: false,
        },
        reasons: Vec::new(),
        rule: Some(OfferedRule {
            for_run: Some("For the run.".into()),
            until_date: Some("Until a date.".into()),
            latest_date: asked.saturating_add(Duration::from_hours(48)),
            limit: 250,
            unit: Unit::Requests,
            most_requests: 3,
            identity: None,
        }),
        waiting: 1,
        renewed: false,
        asked,
        ends: asked,
    }
}

fn change(text: &str) -> ShownDifference {
    ShownDifference {
        label: "Testing allowed",
        before: None,
        after: Some(shown(text)),
        meaning: None,
    }
}

fn detail(text: &str) -> ShownDetail {
    ShownDetail {
        label: "Body",
        untrusted_content: shown(text),
        not_shown: 0,
    }
}

fn long(length: usize) -> Redacted {
    shown(&"x".repeat(length))
}

#[test]
fn a_question_shows_everything_or_nothing() {
    let largest: [fn(&mut Description); 3] = [
        |action| action.differences = vec![change("x"); MAX_VALUES],
        |action| action.differences[0].after = Some(long(MAX_VALUE)),
        |action| action.details[0].untrusted_content = long(MAX_VALUE),
    ];
    let too_large: [fn(&mut Description); 9] = [
        |action| action.differences = vec![change("x"); MAX_VALUES + 1],
        |action| action.details = vec![detail("x"); MAX_VALUES],
        |action| action.differences[0].before = Some(long(MAX_VALUE + 1)),
        |action| action.differences[0].after = Some(long(MAX_VALUE + 1)),
        |action| action.differences[0].meaning = Some(long(MAX_VALUE + 1)),
        |action| action.details[0].untrusted_content = long(MAX_VALUE + 1),
        |action| action.details[0].not_shown = 1,
        |action| action.target_count = 1,
        |action| {
            action.details = vec![detail(&"x".repeat(MAX_VALUE)); MAX_QUESTION / MAX_VALUE + 1];
        },
    ];
    for (fill, fits) in largest
        .iter()
        .map(|fill| (fill, true))
        .chain(too_large.iter().map(|fill| (fill, false)))
    {
        let mut request = request();
        request.action.differences = vec![change("x")];
        request.action.details = vec![detail("x")];
        fill(&mut request.action);
        if request.action.differences.len() == MAX_VALUES {
            request.action.details.clear();
        }
        assert_eq!(request.fits().is_ok(), fits);
        for choice in [Choice::Once, Choice::ThisRun] {
            match request.question(choice) {
                Ok(_) => assert!(fits),
                Err(error) => {
                    assert!(!fits);
                    assert_eq!(error.code, ErrorCode::InvalidInput);
                }
            }
        }
    }
}

#[test]
fn the_question_says_what_the_answer_gives() {
    let request = request();
    let fact = |question: &super::Question, label| {
        let mut facts = question.facts.iter();
        facts
            .find(|fact| fact.label == label)
            .unwrap()
            .value
            .clone()
    };
    let once = request.question(Choice::Once).unwrap();
    assert_eq!((once.rule.as_deref(), once.allow), (None, "Allow once"));
    assert_eq!(once.heading, "The built-in agent asks for this");
    assert_eq!(fact(&once, "Requests"), [Part::Text("1".into())]);

    let run = request.question(Choice::ThisRun).unwrap();
    assert_eq!(run.rule.as_deref(), Some("For the run."));
    assert_eq!(run.allow, "Allow all of this kind");
    assert!(run.heading.ends_with("without asking you again"));
    assert_eq!(
        fact(&run, "Requests in total, at most"),
        [Part::Text("250".into())]
    );

    let until = Timestamp::now().saturating_add(Duration::from_hours(24));
    let dated = request.question(Choice::ProjectUntil(until)).unwrap();
    assert_eq!(dated.rule.as_deref(), Some("Until a date."));
    assert_eq!(fact(&dated, "Ends"), [Part::Time(until)]);
}

#[test]
fn a_choice_that_is_not_offered_has_no_question() {
    let mut request = request();
    assert!(request.question(Choice::Deny).is_err());
    request.rule = None;
    let soon = Choice::ProjectUntil(Timestamp::now().saturating_add(Duration::from_hours(1)));
    for choice in [Choice::ThisRun, soon] {
        assert!(request.question(choice).is_err());
    }
    assert!(request.fits().is_ok());
}

/// The app draws each field in its own place, so text of others may be only in these fields.
#[test]
fn text_of_others_is_only_in_its_own_fields() {
    let mut request = request();
    request.actor = Actor::Script {
        name: "odd name".into(),
    };
    request.action.differences = vec![ShownDifference {
        before: Some(shown("odd rule")),
        meaning: Some(shown("odd host")),
        ..change("odd rule")
    }];
    request.action.details = vec![detail("odd detail")];
    request.action.targets = vec![shown("odd target")];
    request.action.target_count = 1;
    let mut question = serde_json::to_value(request.question(Choice::ThisRun).unwrap()).unwrap();
    let contents = question["contents"].take();
    let texts: Vec<_> = contents
        .as_array()
        .unwrap()
        .iter()
        .map(|fact| fact["value"][0]["text"].clone())
        .collect();
    assert_eq!(texts, ["odd name", "odd target", "odd detail"]);
    for part in ["before", "after", "opens"] {
        let value: Json = question["changes"][0][part].take();
        assert_eq!(value[0]["kind"], "text");
        assert!(value[0]["text"].as_str().unwrap().starts_with("odd"));
    }
    assert!(!question.to_string().contains("odd"), "{question}");
}

#[test]
fn a_name_of_a_script_or_pack_cannot_hide_characters() {
    for actor in [
        Actor::Script {
            name: "a\u{202e}b".into(),
        },
        Actor::Pack {
            name: "a\u{202e}b".into(),
        },
    ] {
        let mut request = request();
        request.actor = actor;
        let question = request.question(Choice::Once).unwrap();
        assert_eq!(
            question.contents[0].value[1],
            Part::Code(r"\u{202e}".into())
        );
    }
}

#[test]
fn an_action_fits_only_when_every_offered_answer_fits() {
    let mut request = request();
    assert!(request.fits().is_ok());
    let words = Some("x".repeat(MAX_QUESTION));
    let rule = request.rule.as_mut().unwrap();
    let short = std::mem::replace(&mut rule.for_run, words.clone());
    assert_eq!(request.fits().unwrap_err().code, ErrorCode::InvalidInput);
    let rule = request.rule.as_mut().unwrap();
    rule.for_run = short;
    rule.until_date = words;
    assert_eq!(request.fits().unwrap_err().code, ErrorCode::InvalidInput);
}

#[test]
fn a_code_cannot_be_confused_with_the_same_text() {
    let mut request = request();
    request.action.details = vec![detail("a\u{202e}b"), detail(r"a\u{202e}b"), detail("a  b")];
    let question = serde_json::to_value(request.question(Choice::Once).unwrap()).unwrap();
    let part = |kind: &str, text: &str| json!({ "kind": kind, "text": text });
    let values = &question["contents"];
    assert_eq!(
        values[0]["value"],
        json!([
            part("text", "a"),
            part("code", r"\u{202e}"),
            part("text", "b")
        ])
    );
    assert_eq!(
        values[1]["value"],
        json!([
            part("text", "a"),
            part("code", r"\u{5c}"),
            part("text", "u{202e}b")
        ])
    );
    assert_eq!(
        values[2]["value"],
        json!([
            part("text", "a "),
            part("code", r"\u{20}"),
            part("text", "b")
        ])
    );
}
