//! Every field with a match, no match, a missing value and an invalid value.

use std::collections::HashSet;

use crate::support::{Sample, matches};
use rawbyte_core::Timestamp;
use rawbyte_query::{Area, Field, FieldValue, ValueType, parse};

struct Case {
    field: Field,
    value: FieldValue<'static>,
    hits: &'static [&'static str],
    misses: &'static [&'static str],
    invalid: &'static [&'static str],
}

fn text(
    field: Field,
    value: &'static str,
    hits: &'static [&'static str],
    misses: &'static [&'static str],
    invalid: &'static [&'static str],
) -> Case {
    Case {
        field,
        value: FieldValue::text(value),
        hits,
        misses,
        invalid,
    }
}

fn pair(
    field: Field,
    (name, value): (&'static str, &'static str),
    hits: &'static [&'static str],
    misses: &'static [&'static str],
    invalid: &'static [&'static str],
) -> Case {
    Case {
        value: FieldValue::pair(name, value),
        ..text(field, "", hits, misses, invalid)
    }
}

fn number(
    field: Field,
    value: u64,
    hits: &'static [&'static str],
    misses: &'static [&'static str],
    invalid: &'static [&'static str],
) -> Case {
    Case {
        value: FieldValue::Number(value),
        ..text(field, "", hits, misses, invalid)
    }
}

#[rustfmt::skip]
fn cases() -> Vec<Case> {
    use Field as F;
    vec![
        text(F::Method, "POST", &["method:post", "method:(PUT,POST)", "method=/^PO/"], &["method:GET", "cs:method:post"], &["method>5", "method:"]),
        text(F::Scheme, "https", &["scheme:https", "scheme:HTTPS"], &["scheme:http"], &["scheme:ftp", "scheme~http", "scheme=/h/"]),
        text(F::Host, "api.example.com", &["host:API.example.com", "host~.example.com"], &["host:example.com", "host~evil"], &["host:https://example.com/x", "host:example.com:80", "host:*.example.com", "host:\"\"", "host>a"]),
        number(F::Port, 8080, &["port:8080", "port>1024", "port:8000..9000"], &["port:80", "port<8080"], &["port:65536", "port:http", "port:-1", "port~80"]),
        text(F::Path, "/api/v1/Users", &["path:/api/v1/users", "path~api/v1", "path=/v[0-9]+/"], &["path:/api", "path=/users/", "cs:path~users"], &["path=/(/", "path~\"\"", "path>1"]),
        text(F::Query, "id=1&x=2", &["query:id=1&x=2", "query~x=2"], &["query~x=3"], &["query=/[/"]),
        pair(F::Param, ("user_id", "42"), &["param:user_id", "param:user_id=42", "param~id=4", "param=/^user_id=\\d+$/"], &["param:user", "param:user_id=4", "param:42"], &["param:=42", "param:\"\""]),
        pair(F::Header, ("X-Api-Key", "abc"), &["header:x-api-key", "header:\"x-api-key: ABC\"", "header:x-api-key:abc", "header~\"key: a\""], &["header:x-api", "cs:header:x-api-key", "header:\"x-api-key: abcd\""], &["header:\": x\"", "header<1"]),
        pair(F::Cookie, ("sid", "a=b"), &["cookie:sid", "cookie:sid=a=b", "cookie~sid=a"], &["cookie:sid=a", "cookie:id"], &["cookie:=x"]),
        text(F::Body, "token_9f and more", &["body=/token_[a-z0-9]+/i", "body~TOKEN"], &["body:token_9f", "body~absent"], &["body=/a(?=b)/", "body>1"]),
        text(F::Type, "image/png", &["type:image", "type:png", "type:image/png"], &["type:json", "type:im"], &["type>1"]),
        pair(F::RequestHeader, ("Accept", "*/*"), &["request.header:accept"], &["request.header:accept-language"], &["request.header:"]),
        text(F::RequestBody, "a=1", &["request.body:a=1"], &["request.body:a"], &["request.body=/*/"]),
        text(F::RequestType, "application/json", &["request.type:json"], &["request.type:xml"], &["request.type<5"]),
        number(F::RequestSize, 2_000, &["request.size:2kb", "request.size>=2000"], &["request.size>2kb"], &["request.size:big", "request.size:2xb"]),
        number(F::Status, 503, &["status:503", "status:5xx", "status>=400", "status:(401,5xx)", "status=503"], &["status:4xx", "status:(500,501)", "status<503"], &["status:ok", "status:1000", "status:5x", "status~50", "status=/5/", "status:\"\""]),
        pair(F::ResponseHeader, ("Server", "nginx"), &["response.header:\"server: nginx\""], &["response.header:date"], &["response.header:"]),
        text(F::ResponseBody, "Trace: x", &["response.body~trace"], &["response.body~stack"], &["response.body=/x{2,1}/"]),
        text(F::ResponseType, "text/html; charset=utf-8", &["response.type:html", "response.type:text", "response.type~utf-8"], &["response.type:utf-8"], &["response.type:"]),
        number(F::ResponseSize, 0, &["response.size:0", "response.size<1"], &["response.size>0"], &["response.size:1.5b"]),
        text(F::Title, "Sign in", &["title:\"sign in\"", "title~sign"], &["title:sign"], &["title:"]),
        text(F::Redirect, "https://x.test/login", &["redirect:https://x.test/login", "redirect~/login"], &["redirect:/login"], &["redirect=/a/q"]),
        number(F::Size, 3_000, &["size:1000..5000", "size:3kb", "size:3000..3000"], &["size:1..2999", "size:3kib"], &["size:5000..1000", "size:x..5", "size:..", "size:(1..,5)"]),
        Case {
            value: FieldValue::Time(Timestamp::from_millis(1_798_156_800_000)),
            ..text(F::Time, "",
                &["since:2026-12-25", "time:2026-12-25", "after:2026-12-24", "since:12h", "time<=2026-12-25", "time:2026-12-24..2026-12-26", "time:1d..1h"],
                &["after:2026-12-25", "since:11h", "time<2026-12-25", "time:2026-12-24"],
                &["since:yesterday", "since:5", "after:2026-02-30", "time:2h", "since>2h", "time~2026", "time:1h..1d", "time:2026-12-26..2026-12-24"])
        },
        number(F::Duration, 1_500, &["duration:1.5s", "duration>1s", "duration:1s..2s"], &["duration>1500ms"], &["duration>500", "duration:fast", "duration:1y"]),
        number(F::Count, 7, &["count:7", "count>1"], &["count:1"], &["count:1.5", "count:many"]),
        text(F::Protocol, "http/2", &["protocol:HTTP/2", "protocol~http"], &["protocol:http"], &["protocol<2"]),
        text(F::Tls, "1.3", &["tls:1.3"], &["tls:1.2"], &["tls>1.2"]),
        Case {
            value: FieldValue::Address([10, 1, 2, 3].into()),
            ..text(F::Ip, "", &["ip:10.1.2.3", "ip:10.0.0.0/8", "ip:(::1,10.1.2.3)", "ip:::ffff:10.1.2.3"], &["ip:10.1.2.4", "ip:::1"], &["ip:300.1.1.1", "ip~10.", "ip:10.0.0.0/40", "ip:example.com"])
        },
        text(F::Process, "firefox.exe", &["process~firefox"], &["process:firefox"], &["process:"]),
        text(F::Device, "Pixel 9", &["device:\"pixel 9\""], &["device:pixel"], &["device>9"]),
        text(F::Source, "agent", &["source:agent"], &["source:user"], &["source:"]),
        text(F::Identity, "admin", &["identity:admin"], &["identity:member"], &["identity:()"]),
        text(F::Role, "member", &["role:(admin,member)"], &["role:admin"], &["role:(admin,)"]),
        text(F::Tenant, "acme", &["tenant:Acme"], &["tenant:other"], &["tenant<1"]),
        text(F::Scope, "in", &["scope:in"], &["scope:out"], &["scope:maybe", "cs:scope:in"]),
        text(F::Rule, "strip-cache", &["rule:strip-cache"], &["rule:other"], &["rule:"]),
        text(F::Run, "run_1", &["run:run_1"], &["run:run_2"], &["run>1"]),
        text(F::Check, "WEB-C01", &["check:web-c01", "check~WEB-"], &["check:WEB-C02"], &["check=/a**[/"]),
        text(F::Tag, "todo", &["tag:todo"], &["tag:done"], &["tag:"]),
        text(F::Color, "red", &["color:red"], &["color:blue"], &["color<red"]),
        text(F::Comment, "Look again", &["comment~look"], &["comment:look"], &["comment~"]),
        text(F::Collection, "Login flow", &["collection:\"login flow\""], &["collection:login"], &["collection:"]),
        text(F::Finding, "confirmed", &["finding:confirmed", "finding:(lead,confirmed)"], &["finding:lead"], &["finding:maybe", "finding~con"]),
        text(F::Coverage, "not-started", &["coverage:not-started"], &["coverage:tested"], &["coverage:done"]),
        text(F::GraphqlOperation, "GetUser", &["graphql.operation:getuser"], &["cs:graphql.operation:getuser"], &["graphql.operation:"]),
        text(F::GrpcMethod, "shop.Cart/Add", &["grpc.method:shop.Cart/Add"], &["grpc.method:Add"], &["grpc.method>1"]),
        text(F::WsDirection, "sent", &["ws.direction:sent"], &["ws.direction:received"], &["ws.direction:up"]),
        text(F::Event, "message", &["event:message"], &["event:ping"], &["event:"]),
        Case {
            value: FieldValue::Present,
            ..text(F::Auth, "", &["has:auth"], &["-has:auth"], &["auth:yes", "auth~x", "sort:auth"])
        },
    ]
}

#[test]
fn every_field_is_covered() {
    let covered: HashSet<_> = cases().iter().map(|case| case.field).collect();
    for field in Field::ALL {
        assert!(covered.contains(field), "{field} has no test");
    }
}

#[test]
fn matches_and_misses() {
    for case in cases() {
        let record = Sample::default().with(case.field, case.value);
        for query in case.hits {
            assert!(matches(query, &record), "{query} should match");
            assert!(!matches(&format!("-{query}"), &record), "-{query}");
        }
        for query in case.misses {
            assert!(!matches(query, &record), "{query} should not match");
            assert!(matches(&format!("-{query}"), &record), "-{query}");
        }
        assert!(matches(&format!("has:{}", case.field), &record));
    }
}

#[test]
fn a_missing_value_fails_every_test_and_passes_its_opposite() {
    let empty = Sample::default();
    for case in cases() {
        let tests = case.hits.iter().chain(case.misses);
        for query in tests.filter(|query| !query.starts_with('-')) {
            assert!(!matches(query, &empty), "{query} matched nothing");
            assert!(matches(&format!("-{query}"), &empty), "-{query}");
        }
        assert!(!matches(&format!("has:{}", case.field), &empty));
    }
}

#[test]
fn invalid_values_are_errors_with_a_position() {
    for case in cases() {
        for query in case.invalid {
            for area in Area::ALL {
                let error = parse(query, *area).expect_err(query);
                for problem in error.iter() {
                    assert!(query.get(problem.span.start..problem.span.end).is_some());
                    assert!(problem.span.start < query.len(), "{query}: {problem:?}");
                }
            }
        }
    }
}

#[test]
fn fields_work_only_in_their_areas() {
    for field in Field::ALL {
        for area in Area::ALL {
            let result = parse(&format!("has:{field}"), *area);
            assert_eq!(result.is_ok(), field.is_in(*area), "{field} {area:?}");
        }
    }
}

#[test]
fn a_value_of_the_wrong_type_never_matches() {
    let record = Sample::default()
        .with(Field::Status, FieldValue::text("200"))
        .with(Field::Host, FieldValue::Number(5));
    for query in ["status:200", "status>1", "host:5", "host~5", "host=/5/"] {
        assert!(!matches(query, &record), "{query}");
    }
}

#[test]
fn list_fields_match_when_any_value_matches() {
    let record = Sample::default()
        .with(Field::Tag, FieldValue::text("a"))
        .with(Field::Tag, FieldValue::text("b"));
    assert!(matches("tag:a tag:b", &record));
    assert!(!matches("-tag:b", &record));
    assert!(!matches("tag:ab", &record));
}

#[test]
fn text_fields_accept_raw_bytes() {
    let record = Sample::default().with(
        Field::Body,
        FieldValue::Text(b"\xff\xfeSecret\x00\xc3".as_slice().into()),
    );
    assert!(matches("body~secret", &record));
    assert!(matches("body=/Secret/", &record));
}

#[test]
fn every_type_lists_its_operators() {
    for field in Field::ALL {
        let value_type = field.value_type();
        assert_eq!(
            value_type.operators().is_empty(),
            value_type == ValueType::Flag
        );
        assert_eq!(
            value_type.operators().contains(&">"),
            value_type.is_ordered()
        );
        assert_eq!(
            value_type.operators().contains(&"~value"),
            value_type.is_text()
        );
    }
}
