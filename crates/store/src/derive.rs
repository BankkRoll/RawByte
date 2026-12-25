//! Fields computed from exact bytes. Nothing here is ever a second source of truth: every value
//! can be computed again from the stored message.

use std::borrow::Cow;

use crate::message::{Head, split_target};

/// Longest title kept, in characters.
const MAX_TITLE: usize = 300;

/// How far into a page its title is looked for.
const TITLE_WITHIN: usize = 256 * 1024;

/// Most operations read from one GraphQL batch.
const MAX_OPERATIONS: usize = 100;

/// Request headers that carry credentials.
const CREDENTIALS: [&str; 5] = [
    "authorization",
    "cookie",
    "proxy-authorization",
    "x-api-key",
    "x-auth-token",
];

/// Whole value of the content type, with its parameters.
fn content_type(head: Head<'_>) -> Option<String> {
    head.header("content-type").map(|value| text(&value))
}

/// What a request head says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RequestFields {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) query: Option<String>,
    pub(crate) content_type: Option<String>,
    pub(crate) has_credentials: bool,
    pub(crate) grpc_method: Option<String>,
}

/// What a response head says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ResponseFields {
    pub(crate) status: Option<u16>,
    pub(crate) content_type: Option<String>,
    pub(crate) redirect: Option<String>,
}

pub(crate) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub(crate) fn request_fields(head: Head<'_>) -> RequestFields {
    let (method, target) = head.request_line();
    let (path, query) = split_target(target);
    let is_grpc = head.media_type().starts_with("application/grpc");
    RequestFields {
        method: text(method),
        path: text(path),
        query: query.map(text),
        has_credentials: CREDENTIALS.iter().any(|name| head.header(name).is_some()),
        grpc_method: is_grpc
            .then(|| text(path.strip_prefix(b"/").unwrap_or(path)))
            .filter(|method| !method.is_empty()),
        content_type: content_type(head),
    }
}

pub(crate) fn response_fields(head: Head<'_>) -> ResponseFields {
    let status = head.status();
    ResponseFields {
        status,
        content_type: content_type(head),
        redirect: status
            .filter(|status| (300..400).contains(status))
            .and_then(|_| head.header("location"))
            .map(|location| text(&location)),
    }
}

/// Title of an HTML page.
pub(crate) fn title(head: Head<'_>, body: &[u8]) -> Option<String> {
    if !head.media_type().contains("html") {
        return None;
    }
    let page = body.get(..body.len().min(TITLE_WITHIN))?;
    let lower = page.to_ascii_lowercase();
    let open = find(&lower, b"<title")?;
    let start = open
        .checked_add(find(lower.get(open..)?, b">")?)?
        .checked_add(1)?;
    let length = find(lower.get(start..)?, b"</title")?;
    let raw = text(page.get(start..start.checked_add(length)?)?);
    let mut title = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    for (entity, character) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&nbsp;", " "),
        // Last, so that `&amp;lt;` becomes `&lt;` and not `<`.
        ("&amp;", "&"),
    ] {
        title = title.replace(entity, character);
    }
    Some(title.chars().take(MAX_TITLE).collect())
}

fn find(text: &[u8], wanted: &[u8]) -> Option<usize> {
    text.windows(wanted.len()).position(|part| part == wanted)
}

/// Operation names in a GraphQL request body.
pub(crate) fn graphql_operations(head: Head<'_>, body: &[u8]) -> Vec<String> {
    if !head.media_type().ends_with("json") {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let requests = match &value {
        serde_json::Value::Array(batch) => batch.as_slice(),
        single => std::slice::from_ref(single),
    };
    let mut names: Vec<String> = requests
        .iter()
        .take(MAX_OPERATIONS)
        .filter(|request| request.get("query").is_some() || request.get("extensions").is_some())
        .filter_map(|request| request.get("operationName")?.as_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// A name with its value, such as a cookie.
pub(crate) type Pair<'a> = (Cow<'a, [u8]>, Cow<'a, [u8]>);

/// Parameters of the query string and of a form body, percent-decoded, in order.
pub(crate) fn parameters(head: Head<'_>, body: &[u8]) -> Vec<Pair<'static>> {
    let (_, target) = head.request_line();
    let (_, query) = split_target(target);
    let mut pairs = form_pairs(query.unwrap_or_default());
    if head.media_type() == "application/x-www-form-urlencoded" {
        pairs.extend(form_pairs(body));
    }
    pairs
}

fn form_pairs(text: &[u8]) -> Vec<Pair<'static>> {
    text.split(|&byte| byte == b'&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (name, value) = split_pair(part);
            (
                Cow::Owned(percent_decode(name)),
                Cow::Owned(percent_decode(value)),
            )
        })
        .collect()
}

fn split_pair(text: &[u8]) -> (&[u8], &[u8]) {
    match text.iter().position(|&byte| byte == b'=') {
        Some(at) => (
            text.get(..at).unwrap_or_default(),
            text.get(at.saturating_add(1)..).unwrap_or_default(),
        ),
        None => (text, b""),
    }
}

/// Decodes `%41` and `+`. A broken escape stays as it is.
fn percent_decode(text: &[u8]) -> Vec<u8> {
    let hex = |byte: Option<&u8>| char::from(*byte?).to_digit(16);
    let mut decoded = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&first, after)) = rest.split_first() {
        rest = after;
        match (first, hex(after.first()), hex(after.get(1))) {
            (b'%', Some(high), Some(low)) => {
                let value = high.saturating_mul(16).saturating_add(low);
                decoded.push(u8::try_from(value).unwrap_or(first));
                rest = after.get(2..).unwrap_or_default();
            }
            (b'+', ..) => decoded.push(b' '),
            _ => decoded.push(first),
        }
    }
    decoded
}

/// Cookies sent in a request.
pub(crate) fn request_cookies(head: Head<'_>) -> Vec<Pair<'static>> {
    values_of(head, "cookie")
        .iter()
        .flat_map(|line| line.split(|&byte| byte == b';').map(<[u8]>::to_vec))
        .filter_map(|cookie| cookie_pair(&cookie))
        .collect()
}

/// Cookies set by a response, without their attributes.
pub(crate) fn response_cookies(head: Head<'_>) -> Vec<Pair<'static>> {
    values_of(head, "set-cookie")
        .iter()
        .filter_map(|line| cookie_pair(line.split(|&byte| byte == b';').next()?))
        .collect()
}

fn values_of(head: Head<'_>, name: &str) -> Vec<Vec<u8>> {
    head.headers()
        .into_iter()
        .filter(|header| {
            header
                .name
                .trim_ascii()
                .eq_ignore_ascii_case(name.as_bytes())
        })
        .map(|header| header.value.into_owned())
        .collect()
}

fn cookie_pair(cookie: &[u8]) -> Option<Pair<'static>> {
    let (name, value) = split_pair(cookie.trim_ascii());
    (!name.is_empty() || !value.is_empty()).then(|| {
        (
            Cow::Owned(name.trim_ascii().to_vec()),
            Cow::Owned(value.trim_ascii().to_vec()),
        )
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{
        graphql_operations, parameters, percent_decode, request_cookies, request_fields,
        response_cookies, response_fields, title,
    };
    use crate::message::Head;

    fn html() -> Head<'static> {
        Head::new(b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\r\n")
    }

    fn shown(pairs: &[super::Pair<'_>]) -> Vec<String> {
        pairs
            .iter()
            .map(|(name, value)| format!("{}={}", super::text(name), super::text(value)))
            .collect()
    }

    #[test]
    fn reads_a_request() {
        let head = Head::new(
            b"POST http://a.example/pkg.Users/Get?x=1 HTTP/2\r\ncontent-type: Application/gRPC+proto\r\nX-API-Key: k\r\n\r\n",
        );
        let fields = request_fields(head);
        assert_eq!(fields.method, "POST");
        assert_eq!(fields.path, "/pkg.Users/Get");
        assert_eq!(fields.query.as_deref(), Some("x=1"));
        assert_eq!(
            fields.content_type.as_deref(),
            Some("Application/gRPC+proto")
        );
        assert_eq!(fields.grpc_method.as_deref(), Some("pkg.Users/Get"));
        assert!(fields.has_credentials);
        assert!(!request_fields(Head::new(b"\xff\x00")).has_credentials);
    }

    #[test]
    fn a_location_counts_only_on_a_redirect() {
        let read = |status: u16| {
            let head = format!("HTTP/1.1 {status} x\r\nLocation: /next\r\n\r\n");
            response_fields(Head::new(head.as_bytes())).redirect
        };
        assert_eq!(read(302).as_deref(), Some("/next"));
        assert_eq!(read(200), None);
    }

    #[test]
    fn reads_titles() {
        for (body, expected) in [
            (
                "<html><TITLE lang=en>\n A &amp;lt; B </Title>",
                Some("A &lt; B"),
            ),
            ("<title>open", None),
            ("<title", None),
            ("no title", None),
        ] {
            assert_eq!(
                title(html(), body.as_bytes()).as_deref(),
                expected,
                "{body}"
            );
        }
        let json = Head::new(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n");
        assert_eq!(title(json, b"<title>x</title>"), None);
    }

    #[test]
    fn reads_graphql_names() {
        let head = Head::new(b"POST / HTTP/1.1\r\nContent-Type: application/json\r\n\r\n");
        let body = br#"[{"query":"q","operationName":"B"},{"query":"q","operationName":"A"},{"operationName":"no"}]"#;
        assert_eq!(graphql_operations(head, body), ["A", "B"]);
        assert!(graphql_operations(head, b"{").is_empty());
        let deep = "[".repeat(100_000);
        assert!(graphql_operations(head, deep.as_bytes()).is_empty());
    }

    #[test]
    fn reads_parameters_and_cookies() {
        let head = Head::new(
            b"POST /?a=%41+b&flag&&c=%zz HTTP/1.1\r\nContent-Type: application/x-www-form-urlencoded\r\nCookie: one=1; two=2=3;; three\r\n\r\n",
        );
        assert_eq!(
            shown(&parameters(head, b"d=%2e%2E%2")),
            ["a=A b", "flag=", "c=%zz", "d=..%2"]
        );
        assert_eq!(
            shown(&request_cookies(head)),
            ["one=1", "two=2=3", "three="]
        );
        let head =
            Head::new(b"HTTP/1.1 200 OK\r\nSet-Cookie: s=1; Path=/\r\nset-cookie: t=2\r\n\r\n");
        assert_eq!(shown(&response_cookies(head)), ["s=1", "t=2"]);
    }

    proptest! {
        #[test]
        fn hostile_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
            let head = Head::new(&bytes);
            let _ = (request_fields(head), response_fields(head), title(html(), &bytes));
            let _ = (parameters(head, &bytes), request_cookies(head), response_cookies(head));
            prop_assert!(percent_decode(&bytes).len() <= bytes.len());
        }
    }
}
