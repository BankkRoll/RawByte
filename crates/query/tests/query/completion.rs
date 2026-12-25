//! Autocomplete on finished, unfinished and broken text.

use rawbyte_query::{Area, Field, Vocabulary, complete, parse};

struct Hosts;

impl Vocabulary for Hosts {
    fn values(&self, field: Field, typed: &str) -> Vec<String> {
        let known = match field {
            Field::Host => vec!["api.example.com", "www.example.com"],
            Field::Tag => vec!["to do", "a,b"],
            _ => vec![],
        };
        known
            .into_iter()
            .filter(|value| value.starts_with(typed))
            .map(str::to_owned)
            .collect()
    }
}

/// Completes at `|` and returns the texts after each suggestion is applied.
fn applied(marked: &str, area: Area) -> Vec<String> {
    let cursor = marked.find('|').unwrap();
    let text = marked.replacen('|', "", 1);
    let completion = complete(&text, cursor, area, &Hosts);
    let (before, after) = (&text[..completion.span.start], &text[completion.span.end..]);
    completion
        .suggestions
        .iter()
        .map(|suggestion| format!("{before}{}{after}", suggestion.text))
        .collect()
}

#[test]
fn the_best_suggestion_comes_first() {
    for (marked, first) in [
        ("sta|", "status:"),
        ("a sta|", "a status:"),
        ("(sta|", "(status:"),
        ("-sta|", "-status:"),
        ("sta|tus:200", "status:200"),
        ("aut|", "has:auth"),
        ("hots|", "host:"),
        ("a o|", "a or "),
        ("method:P|", "method:POST"),
        ("method:(PUT,D|", "method:(PUT,DELETE"),
        ("method:(P|,GET)", "method:(POST,GET)"),
        ("method:(|", "method:(GET"),
        ("scope:\"o|", "scope:out"),
        ("scope:\"o|\" a", "scope:out a"),
        ("has:com|", "has:comment"),
        ("sort:-tim|", "sort:-time"),
        ("since:|", "since:15m"),
        ("response.size > req|", "response.size > request.size"),
        ("host:api|", "host:api.example.com"),
        ("tag:|", "tag:\"to do\""),
        ("statsu:200 met|", "statsu:200 method:"),
    ] {
        let found = applied(marked, Area::Traffic);
        assert_eq!(
            found.first().map(String::as_str),
            Some(first),
            "{marked}: {found:?}"
        );
    }
}

#[test]
fn an_empty_query_offers_every_field_of_the_area() {
    for area in Area::ALL {
        let found = applied("|", *area);
        for field in Field::ALL {
            let is_offered = found
                .iter()
                .any(|text| *text == format!("{field}:") || *text == format!("has:{field}"));
            assert_eq!(is_offered, field.is_in(*area), "{field} {area:?}");
        }
    }
    assert!(!applied("|", Area::Traffic).contains(&"or ".to_owned()));
    assert!(applied("a |", Area::Traffic).contains(&"a or ".to_owned()));
    assert!(!applied("|", Area::Rules).contains(&"sort:".to_owned()));
}

#[test]
fn finished_text_and_patterns_offer_nothing() {
    for marked in [
        "body=/sta|",
        "\"sta|",
        "title:\"a\"|",
        "nothing:x|",
        "port~8|",
    ] {
        assert_eq!(
            applied(marked, Area::Traffic),
            Vec::<String>::new(),
            "{marked}"
        );
    }
}

#[test]
fn known_values_are_valid() {
    for field in Field::ALL {
        let area = field.info().areas[0];
        for text in applied(&format!("{field}:|"), area) {
            assert!(parse(&text, area).is_ok(), "{text}");
        }
    }
}

#[test]
fn a_cursor_inside_a_character_is_moved_back() {
    for cursor in 0..12 {
        complete("path:é😀", cursor, Area::Traffic, &());
    }
}
