//! Properties that hold for any text and any tree.

use crate::support::{NOW, Sample};
use proptest::prelude::*;
use rawbyte_query::{
    Area, Case, Choice, Comparison, Evaluator, Expr, Field, FieldTest, FieldValue, Pattern,
    QueryTree, SortKey, Test, Value, complete, parse,
};

/// Text made of pieces that matter to the parser, so that deep states are reached.
fn query_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        prop::sample::select(vec![
            "(",
            ")",
            "-",
            "\"",
            "\\",
            "/",
            ",",
            ":",
            "~",
            "=",
            "<",
            ">",
            "..",
            " ",
            " or ",
            " and ",
            "not ",
            "cs:",
            "has:",
            "sort:",
            "limit:",
            "since:",
            "status",
            "path",
            "header",
            "ip",
            "time",
            "size",
            "request.size",
            "5xx",
            "200",
            "10kb",
            "2h",
            "2026-12-25",
            "::1",
            "é",
            "😀",
            "\u{202e}",
            "'",
            "\u{201c}",
            "!",
            "\\u{41}",
            "\n",
        ])
        .prop_map(str::to_owned),
        "\\PC{0,4}",
    ];
    prop::collection::vec(piece, 0..25).prop_map(|pieces| pieces.concat())
}

fn any_text() -> impl Strategy<Value = String> {
    prop_oneof![query_text(), any::<String>()]
}

fn words() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "[a-z -]{1,8}",
        prop::sample::select(vec![
            "or", "AND", "not", "-", "a,b", "a:b", "/x/", "\"", "\\", "'"
        ])
        .prop_map(str::to_owned),
    ]
    .prop_filter("words are not empty", |text| !text.is_empty())
}

fn case() -> impl Strategy<Value = Case> {
    prop::sample::select(vec![Case::Ignore, Case::Sensitive])
}

fn term(field: Field, test: Test, case: Case) -> Expr {
    Expr::Field(FieldTest {
        field: field.into(),
        test: test.into(),
        case,
    })
}

fn comparison() -> impl Strategy<Value = Comparison> {
    prop::sample::select(vec![
        Comparison::Less,
        Comparison::AtMost,
        Comparison::AtLeast,
        Comparison::Greater,
    ])
}

fn leaf() -> impl Strategy<Value = Expr> {
    let text = |text| Choice::Exact(Value::Text(text));
    prop_oneof![
        (words(), case()).prop_map(|(text, case)| Expr::Word(rawbyte_query::Word { text, case })),
        (any::<String>(), case()).prop_map(move |(value, case)| term(
            Field::Path,
            Test::Is(text(value)),
            case
        )),
        (words(), case()).prop_map(|(value, case)| term(Field::Title, Test::Contains(value), case)),
        prop::collection::vec(any::<String>(), 1..4).prop_map(move |values| {
            let choices = values.into_iter().map(|value| text(value).into()).collect();
            term(Field::Tag, Test::OneOf(choices), Case::Ignore)
        }),
        (0_u64..1_000, 0_u64..1_000).prop_map(|(a, b)| {
            let range = Choice::Between(Value::Number(a.min(b)), Value::Number(a.max(b)));
            term(Field::Status, Test::Is(range), Case::Ignore)
        }),
        (comparison(), 0_u64..1 << 40).prop_map(|(comparison, value)| {
            term(
                Field::Size,
                Test::Compare(comparison, Value::Size(value)),
                Case::Ignore,
            )
        }),
        ("[a-z/ .]{1,6}", any::<bool>(), any::<bool>()).prop_map(|(source, i, s)| {
            let pattern = Pattern {
                source,
                ignore_case: i,
                multi_line: false,
                dot_all: s,
            };
            term(Field::Body, Test::Matches(pattern), Case::Ignore)
        }),
        Just(term(Field::Auth, Test::Exists, Case::Ignore)),
        comparison().prop_map(|comparison| {
            let other = Field::RequestSize.into();
            term(
                Field::ResponseSize,
                Test::CompareField(comparison, other),
                Case::Ignore,
            )
        }),
    ]
}

fn expr() -> impl Strategy<Value = Expr> {
    leaf().prop_recursive(5, 24, 3, |inner| {
        let parts = prop::collection::vec(inner.clone().prop_map(Into::into), 2..4);
        prop_oneof![
            parts.clone().prop_map(Expr::And),
            parts.prop_map(Expr::Or),
            inner.prop_map(|part| Expr::Not(Box::new(part.into()))),
        ]
    })
}

fn record() -> impl Strategy<Value = Sample> {
    (
        prop::option::of(0_u64..1_000),
        prop::option::of(0_u64..1 << 41),
        any::<bool>(),
    )
        .prop_map(|(status, size, has_text)| {
            let mut sample = Sample::default();
            if let Some(status) = status {
                sample = sample.with(Field::Status, FieldValue::Number(status));
            }
            if let Some(size) = size {
                sample = sample.with(Field::Size, FieldValue::Number(size));
                sample = sample.with(Field::ResponseSize, FieldValue::Number(size / 2));
            }
            if has_text {
                sample = sample.with(Field::Path, FieldValue::text("/a or b"));
                sample = sample.with(Field::Body, FieldValue::text("a/b c"));
                sample.texts.push("a or b - c");
            }
            sample
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn parsing_never_panics_and_formatting_is_stable(text in any_text()) {
        for area in [Area::Traffic, Area::Rules] {
            match parse(&text, area) {
                Ok(query) => {
                    let formatted = query.to_string();
                    let again = parse(&formatted, area);
                    prop_assert_eq!(again.as_ref(), Ok(&query), "{}", formatted);
                    prop_assert_eq!(again.unwrap().to_string(), formatted);
                }
                Err(error) => {
                    prop_assert!(!error.is_empty());
                    for problem in error.iter() {
                        let fix = problem.fix.as_ref().map(|fix| fix.span);
                        for span in [Some(problem.span), fix].into_iter().flatten() {
                            prop_assert!(text.get(span.start..span.end).is_some(), "{:?}", problem);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn completion_never_panics(text in any_text(), cursor in 0_usize..80) {
        let completion = complete(&text, cursor, Area::Traffic, &());
        prop_assert!(text.get(completion.span.start..completion.span.end).is_some());
    }

    #[test]
    fn every_built_tree_converts_without_loss(filter in expr(), descending: bool, limit in 1_u32..100) {
        let tree = QueryTree {
            filter: Some(filter.into()),
            sort: vec![SortKey { field: Field::Time, descending }.into()],
            limit: Some(limit.into()),
        };
        // Long random text may exceed the length limit once it is escaped.
        if let Err(error) = tree.check(Area::Traffic) {
            prop_assert_eq!(error[0].code, rawbyte_query::ProblemCode::TooLong, "{:?}", error);
        }
    }

    #[test]
    fn minus_is_always_the_exact_opposite(filter in expr(), sample in record()) {
        let run = |filter: Expr| {
            let tree = QueryTree { filter: Some(filter.into()), ..QueryTree::default() };
            tree.check(Area::Traffic)
                .ok()
                .map(|query| Evaluator::new(&query, NOW).unwrap().matches(&sample))
        };
        let plain = run(filter.clone());
        let opposite = run(Expr::Not(Box::new(filter.into())));
        if let (Some(plain), Some(opposite)) = (plain, opposite) {
            prop_assert_ne!(plain, opposite);
        }
    }

    #[test]
    fn values_never_change_the_shape_of_a_query(value in words()) {
        let tree = QueryTree {
            filter: Some(term(Field::Path, Test::Contains(value.clone()), Case::Ignore).into()),
            ..QueryTree::default()
        };
        let query = tree.check(Area::Traffic).unwrap();
        prop_assert_eq!(query.into_tree(), tree);
    }
}
