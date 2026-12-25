//! Every form of the syntax, its unclear cases, and its errors.

use crate::support::{NOW, Sample, matches};
use rawbyte_core::{CommandError, ErrorCode};
use rawbyte_query::{
    Area, Evaluator, Expr, Field, FieldValue, ProblemCode, Query, QueryTree, Test, limits, parse,
};

fn query(text: &str) -> Query {
    parse(text, Area::Traffic).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

fn numbers(values: &[(Field, u64)]) -> Sample {
    values
        .iter()
        .fold(Sample::default(), |sample, (field, value)| {
            sample.with(*field, FieldValue::Number(*value))
        })
}

#[test]
fn formatted_text_is_canonical() {
    for (text, formatted) in [
        ("", ""),
        ("  ", ""),
        ("method:POST", "method:POST"),
        ("METHOD:post", "method:post"),
        (
            "host:api.example.com status:5xx body~\"trace\"",
            "host:api.example.com status:5xx body~trace",
        ),
        ("path~admin", "path~admin"),
        ("path~api/v1", "path~api/v1"),
        ("path:../a..b", "path:../a..b"),
        ("host:::1", "host:[::1]"),
        ("header:a:b", "header:\"a: b\""),
        ("body=/token_[a-z0-9]+/i", "body=/token_[a-z0-9]+/i"),
        (r"body=/a\/b (c)\\/smi", r"body=/a\/b (c)\\/ims"),
        ("status>=400", "status>=400"),
        ("status = 200", "status:200"),
        ("status:500..599", "status:5xx"),
        ("status:400..", "status>=400"),
        ("status:..399", "status<=399"),
        ("size:1000..5000", "size:1000..5000"),
        ("size:1.5mb", "size:1500kb"),
        ("method:( PUT , PATCH,DELETE )", "method:(PUT,PATCH,DELETE)"),
        ("method:(\"a,b\",c)", "method:(\"a,b\",c)"),
        ("has:auth has:comment", "has:auth has:comment"),
        ("-type:image", "-type:image"),
        ("--type:image", "--type:image"),
        ("-(a or b)", "-(a or b)"),
        ("-(a)", "-a"),
        ("a AND b Or c", "a b or c"),
        ("(a b) or (c d)", "a b or c d"),
        ("a (b c)", "a (b c)"),
        ("a or (b or c)", "a or (b or c)"),
        (
            "(status:401 or status:403) and path~api",
            "(status:401 or status:403) path~api",
        ),
        ("(a)(b)", "a b"),
        ("since:120m", "since:2h"),
        ("time>=2h", "since:2h"),
        ("after:2026-12-25", "after:2026-12-25"),
        ("since:2026-12-25T16:30+02:00", "since:2026-12-25T14:30Z"),
        ("response.size>request.size", "response.size > request.size"),
        (
            "limit:100 sort:-time a sort:host",
            "a sort:-time sort:host limit:100",
        ),
        ("password reset", "password reset"),
        ("\"password reset\"", "\"password reset\""),
        (
            "cs:Admin cs:path~Admin -cs:x",
            "cs:Admin cs:path~Admin -cs:x",
        ),
        (
            "\"or\" \"-x\" \"a\\u{202e}b\" \"\\\\\"",
            "\"or\" \"-x\" \"a\\u{202e}b\" \"\\\\\"",
        ),
        ("title:\"\"", "title:\"\""),
        ("ip:10.1.2.3/8", "ip:10.0.0.0/8"),
        ("naïve", "naïve"),
    ] {
        let parsed = query(text);
        assert_eq!(parsed.to_string(), formatted, "{text}");
        assert_eq!(query(formatted), parsed, "{text}");
    }
}

#[test]
fn minus_binds_before_and_before_or() {
    let word = |texts: &[&'static str]| Sample {
        texts: texts.to_vec(),
        ..Sample::default()
    };
    // a b or -c d  =  (a b) or ((-c) d)
    let text = "a b or -c d";
    assert!(matches(text, &word(&["a", "b", "c"])));
    assert!(matches(text, &word(&["d"])));
    assert!(!matches(text, &word(&["a"])));
    assert!(!matches(text, &word(&["c", "d"])));
    assert!(matches("a (b or c)", &word(&["a", "c"])));
    assert!(!matches("a (b or c)", &word(&["c"])));
    assert!(matches("-(a or b)", &word(&["c"])));
    assert!(!matches("-(a or b)", &word(&["b"])));
    assert!(matches("--a", &word(&["a"])));
}

#[test]
fn plain_words_search_each_text() {
    let record = Sample {
        texts: vec!["Password hint", "reset link"],
        ..Sample::default()
    };
    assert!(matches("password reset", &record));
    assert!(matches("PASS", &record));
    assert!(!matches("\"password reset\"", &record));
    assert!(!matches("cs:password", &record));
    assert!(matches("", &record));
}

#[test]
fn fields_compare_with_each_other() {
    let record = numbers(&[(Field::ResponseSize, 5), (Field::RequestSize, 3)]);
    for (operator, expected) in [
        (">", true),
        (">=", true),
        ("=", false),
        ("<=", false),
        ("<", false),
    ] {
        let text = format!("response.size {operator} request.size");
        assert_eq!(matches(&text, &record), expected, "{text}");
    }
    let half = numbers(&[(Field::ResponseSize, 5)]);
    for operator in [">", "<", "="] {
        assert!(!matches(
            &format!("response.size {operator} request.size"),
            &half
        ));
    }
}

#[test]
fn sort_puts_missing_values_last_and_limit_cuts() {
    let sizes = [Some(5), None, Some(9), Some(1)];
    let records: Vec<_> = sizes
        .iter()
        .map(|size| size.map_or_else(Sample::default, |size| numbers(&[(Field::Size, size)])))
        .collect();
    let order = |text: &str| -> Vec<Option<u64>> {
        Evaluator::new(&query(text), NOW)
            .unwrap()
            .select(&records)
            .iter()
            .map(|record| match record.values.first() {
                Some((_, FieldValue::Number(size))) => Some(*size),
                _ => None,
            })
            .collect()
    };
    assert_eq!(order("sort:size"), [Some(1), Some(5), Some(9), None]);
    assert_eq!(order("sort:-size"), [Some(9), Some(5), Some(1), None]);
    assert_eq!(order("sort:-size limit:2"), [Some(9), Some(5)]);
    assert_eq!(order("sort:host"), sizes);
    assert_eq!(order("size>1 limit:1"), [Some(5)]);
}

#[test]
fn a_relative_time_moves_with_the_clock() {
    let parsed = query("since:1h");
    let record = Sample::default().with(Field::Time, FieldValue::Time(NOW));
    let later = NOW.saturating_add(std::time::Duration::from_secs(7_200));
    assert!(Evaluator::new(&parsed, NOW).unwrap().matches(&record));
    assert!(!Evaluator::new(&parsed, later).unwrap().matches(&record));
}

/// Text, code, the marked part, and the text after the correction.
const MISTAKES: &[(&str, ProblemCode, &str, Option<&str>)] = &[
    (
        "statsu:200",
        ProblemCode::UnknownField,
        "statsu",
        Some("status:200"),
    ),
    (
        "a content-type:json",
        ProblemCode::UnknownField,
        "content-type",
        Some("a type:json"),
    ),
    (
        "response.host:x",
        ProblemCode::UnknownField,
        "response.host",
        Some("host:x"),
    ),
    (
        "before:2026-12-25",
        ProblemCode::UnknownField,
        "before",
        Some("time<2026-12-25"),
    ),
    (
        "https://x.test/a",
        ProblemCode::UnknownField,
        "https",
        Some("\"https://x.test/a\""),
    ),
    (
        "has:coment",
        ProblemCode::UnknownField,
        "coment",
        Some("has:comment"),
    ),
    (
        "sort:-tme",
        ProblemCode::UnknownField,
        "tme",
        Some("sort:-time"),
    ),
    (
        "scheme:htps",
        ProblemCode::WrongValue,
        "htps",
        Some("scheme:https"),
    ),
    (
        "status:200,404",
        ProblemCode::WrongValue,
        "200,404",
        Some("status:(200,404)"),
    ),
    ("size:10..x", ProblemCode::WrongValue, "x", None),
    (
        "size:5..1",
        ProblemCode::WrongValue,
        "5..1",
        Some("size:1..5"),
    ),
    (
        "duration>500",
        ProblemCode::WrongValue,
        "500",
        Some("duration>500ms"),
    ),
    (
        "host:https://x.test/a",
        ProblemCode::WrongValue,
        "https://x.test/a",
        Some("host:x.test"),
    ),
    (
        "status:>=400",
        ProblemCode::WrongOperator,
        ":",
        Some("status>=400"),
    ),
    (
        "path~(a,\"b c\")",
        ProblemCode::WrongOperator,
        "~",
        Some("(path~a or path~\"b c\")"),
    ),
    (
        "auth:yes",
        ProblemCode::WrongOperator,
        ":",
        Some("has:auth"),
    ),
    (
        "cs:status:200",
        ProblemCode::WrongOperator,
        "cs:",
        Some("status:200"),
    ),
    (
        "cs:path=/a/",
        ProblemCode::WrongOperator,
        "cs:",
        Some("path=/a/"),
    ),
    (
        "sort>time",
        ProblemCode::WrongOperator,
        ">",
        Some("sort:time"),
    ),
    ("status>path", ProblemCode::WrongValue, "path", None),
    (
        "path:",
        ProblemCode::MissingValue,
        "path:",
        Some("has:path"),
    ),
    (
        "(path:)",
        ProblemCode::MissingValue,
        "path:",
        Some("(has:path)"),
    ),
    (
        "method:(a,,b)",
        ProblemCode::MissingValue,
        ",",
        Some("method:(a,b)"),
    ),
    (
        "method:(a b)",
        ProblemCode::Spacing,
        " ",
        Some("method:(a,b)"),
    ),
    (
        "method:(a or b)",
        ProblemCode::Spacing,
        "or",
        Some("method:(a,b)"),
    ),
    (
        "status: 200",
        ProblemCode::Spacing,
        ": ",
        Some("status:200"),
    ),
    (
        "status :200",
        ProblemCode::Spacing,
        " :",
        Some("status:200"),
    ),
    ("cs: Admin", ProblemCode::Spacing, " ", Some("cs:Admin")),
    ("\"a\"b", ProblemCode::Spacing, "b", Some("\"a\" b")),
    ("a\"b\"", ProblemCode::Spacing, "\"", Some("a \"b\"")),
    (
        "status!=200",
        ProblemCode::Unsupported,
        "!=",
        Some("-status:200"),
    ),
    (
        "!type:image",
        ProblemCode::Unsupported,
        "!",
        Some("-type:image"),
    ),
    (
        "not type:image",
        ProblemCode::Unsupported,
        "not",
        Some("-type:image"),
    ),
    ("a && b", ProblemCode::Unsupported, "&&", Some("a and b")),
    (
        "title:'a b'",
        ProblemCode::Unsupported,
        "'a b'",
        Some("title:\"a b\""),
    ),
    ("“a b”", ProblemCode::Unsupported, "“a b”", Some("\"a b\"")),
    (
        "path:f(x)",
        ProblemCode::Unsupported,
        "f(x)",
        Some("path:\"f(x)\""),
    ),
    (
        "(path:f(x))",
        ProblemCode::Unsupported,
        "f(x)",
        Some("(path:\"f(x)\")"),
    ),
    ("a - b", ProblemCode::MissingTerm, "-", Some("a \"-\" b")),
    ("a or", ProblemCode::MissingTerm, "or", Some("a \"or\"")),
    ("and a", ProblemCode::MissingTerm, "and", Some("\"and\" a")),
    ("a ()", ProblemCode::MissingTerm, "()", Some("a ")),
    (">5", ProblemCode::MissingField, ">", Some("\">5\"")),
    ("(a", ProblemCode::Unclosed, "(", Some("(a)")),
    ("a)", ProblemCode::Unopened, ")", Some("a")),
    ("path:\"a", ProblemCode::Unclosed, "\"", Some("path:\"a\"")),
    ("method:(a", ProblemCode::Unclosed, "(", Some("method:(a)")),
    ("body=/a", ProblemCode::Unclosed, "/", Some("body=/a/")),
    (r#""a\d""#, ProblemCode::BadEscape, r"\d", Some(r#""a\\d""#)),
    ("body=/a(b/", ProblemCode::BadPattern, "(", None),
    (r"body=/x\/(?=a)/", ProblemCode::BadPattern, "(?=", None),
    (
        "path=/api/v1",
        ProblemCode::BadPattern,
        "v1",
        Some("path:/api/v1"),
    ),
    ("(sort:time a)", ProblemCode::Misplaced, "sort:time", None),
    ("-limit:5", ProblemCode::Misplaced, "limit:5", None),
    (
        "limit:5 limit:6",
        ProblemCode::Misplaced,
        "limit:6",
        Some("limit:5 "),
    ),
    (
        "sort:time,-host",
        ProblemCode::WrongValue,
        "time,-host",
        Some("sort:time sort:-host"),
    ),
    ("limit:0", ProblemCode::WrongValue, "0", None),
    ("sort:tag", ProblemCode::WrongValue, "tag", None),
];

#[test]
fn mistakes_are_marked_explained_and_corrected() {
    for (text, code, marked, corrected) in MISTAKES {
        let error = parse(text, Area::Traffic).expect_err(text);
        assert_eq!(error.len(), 1, "{text}: {error:?}");
        let problem = &error[0];
        assert_eq!(problem.code, *code, "{text}: {problem:?}");
        assert_eq!(problem.span.slice(text), *marked, "{text}: {problem:?}");
        assert!(problem.message.ends_with(['.', '?']), "{}", problem.message);
        let fixed = problem.fix.as_ref().map(|fix| fix.apply(text));
        assert_eq!(fixed.as_deref(), *corrected, "{text}");
        if let Some(fixed) = fixed {
            query(&fixed);
        }
    }
}

#[test]
fn several_mistakes_are_reported_in_order() {
    let text = "statsu:200 (port:x or scheme:ftp) method:(a b) ok";
    let error = parse(text, Area::Traffic).unwrap_err();
    let marked: Vec<_> = error
        .iter()
        .map(|problem| problem.span.slice(text))
        .collect();
    assert_eq!(marked, ["statsu", "x", "ftp", " "]);
    let entries = parse("status:(a,200,b)", Area::Traffic).unwrap_err();
    assert_eq!(entries.len(), 2);
}

#[test]
fn areas_limit_fields_and_settings() {
    let error = parse("color:red", Area::Rules).unwrap_err();
    assert_eq!(error[0].code, ProblemCode::WrongArea);
    let error = parse("a sort:time", Area::Rules).unwrap_err();
    assert_eq!(error[0].code, ProblemCode::Misplaced);
}

#[test]
fn errors_never_repeat_a_value() {
    for text in [
        "port:hunter2",
        "ip:hunter2",
        "since:hunter2",
        "scope:hunter2",
        "sort:hunter2",
        "body=/hunter2(/",
    ] {
        for problem in parse(text, Area::Traffic).unwrap_err().iter() {
            assert!(!problem.message.contains("hunter2"), "{}", problem.message);
        }
    }
}

#[test]
fn oversized_queries_are_refused() {
    let code = |text: &str| parse(text, Area::Traffic).unwrap_err()[0].code;
    let nested = |depth| format!("{}a{}", "(".repeat(depth), ")".repeat(depth));
    query(&nested(limits::MAX_DEPTH));
    assert_eq!(code(&nested(limits::MAX_DEPTH + 1)), ProblemCode::TooDeep);
    assert_eq!(code(&nested(4_000)), ProblemCode::TooDeep);
    assert_eq!(
        code(&format!("{}a", "-".repeat(8_000))),
        ProblemCode::TooDeep
    );
    query(&"a ".repeat(limits::MAX_TERMS));
    assert_eq!(
        code(&"a ".repeat(limits::MAX_TERMS + 1)),
        ProblemCode::TooMany
    );
    let list = "1,".repeat(limits::MAX_TERMS);
    assert_eq!(code(&format!("status:({list}1)")), ProblemCode::TooMany);
    query(&"body=/a/ ".repeat(limits::MAX_PATTERNS));
    assert_eq!(
        code(&"body=/a/ ".repeat(limits::MAX_PATTERNS + 1)),
        ProblemCode::TooMany
    );
    query(&"é".repeat(limits::MAX_LENGTH / 2));
    assert_eq!(
        code(&format!("a{}", "é".repeat(limits::MAX_LENGTH / 2))),
        ProblemCode::TooLong
    );
    // Every control character takes more room once it is written as an escape.
    assert_eq!(
        code(&format!("\"{}\"", "\u{1}".repeat(8_000))),
        ProblemCode::TooLong
    );
}

#[test]
fn problems_become_command_errors() {
    let error = |text: &str| CommandError::from(parse(text, Area::Traffic).unwrap_err());
    assert_eq!(error("port:x").code, ErrorCode::InvalidInput);
    assert_eq!(
        error("port:x").reason,
        "This must be a whole number. (at 5)"
    );
    assert_eq!(error(&"(".repeat(99)).code, ErrorCode::TooLarge);
}

#[test]
fn a_tree_survives_json_and_is_checked_again() {
    let parsed = query(
        "-(status:5xx or path~api) header:\"a: b\" ip:10.0.0.0/8 since:2h body=/x/i sort:-time limit:5",
    );
    let json = serde_json::to_string(&parsed).unwrap();
    let tree: QueryTree = serde_json::from_str(&json).unwrap();
    assert_eq!(tree.check(Area::Traffic).unwrap(), parsed);
    assert!(tree.check(Area::Map).is_err());
}

#[test]
fn trees_that_no_text_produces_are_refused() {
    let code = |tree: &QueryTree| tree.check(Area::Traffic).unwrap_err()[0].code;
    let tree = |filter: Expr| QueryTree {
        filter: Some(filter.into()),
        ..QueryTree::default()
    };
    // An empty group would format as nothing, which matches every record.
    assert_eq!(code(&tree(Expr::And(vec![]))), ProblemCode::InvalidTree);
    let one = query("a").into_tree().filter.unwrap();
    assert_eq!(
        code(&tree(Expr::Or(vec![one.clone()]))),
        ProblemCode::InvalidTree
    );

    let mut wrong_type = query("port:80").into_tree();
    if let Some(Expr::Field(term)) = wrong_type.filter.as_mut().map(|filter| &mut filter.value) {
        term.test = Test::Contains("80".into()).into();
    }
    assert_eq!(code(&wrong_type), ProblemCode::WrongOperator);

    let mut deep = one.value;
    for _ in 0..1_000 {
        deep = Expr::Not(Box::new(deep.into()));
    }
    assert_eq!(code(&tree(deep)), ProblemCode::TooDeep);
}

#[test]
fn a_slash_in_a_pattern_may_be_escaped_or_not() {
    let mut tree = query("path=/x/").into_tree();
    for source in ["a/b", r"a\/b"] {
        if let Some(Expr::Field(term)) = tree.filter.as_mut().map(|filter| &mut filter.value)
            && let Test::Matches(pattern) = &mut term.test.value
        {
            source.clone_into(&mut pattern.source);
        }
        assert_eq!(tree.check(Area::Traffic).unwrap(), query(r"path=/a\/b/"));
    }
}
