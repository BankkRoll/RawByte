//! Building an HTTP/1 message from its parts.

use crate::Entry;

/// Where a URL leads, and the exact text behind the authority.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) scheme: Option<String>,
    pub(crate) host: Option<String>,
    pub(crate) port: Option<u16>,
    /// `host` or `host:port` as the file has it.
    pub(crate) authority: String,
    /// Path and query, never empty.
    pub(crate) target: String,
    /// `name:password` in front of the host.
    pub(crate) user: Option<String>,
}

impl Place {
    /// Splits a URL without changing its path. `None` when it has no clear reading.
    pub(crate) fn parse(url: &str) -> Option<Self> {
        let url = url.split('#').next()?;
        if url.bytes().any(|byte| byte <= b' ' || byte == 0x7F) {
            return None;
        }
        let Some((scheme, rest)) = url.split_once("://") else {
            return url.starts_with('/').then(|| Self {
                target: url.to_owned(),
                ..Self::default()
            });
        };
        let scheme = scheme.to_ascii_lowercase();
        if !is_scheme(&scheme) {
            return None;
        }
        let end = rest.find(['/', '?', '\\']).unwrap_or(rest.len());
        let (authority, target) = rest.split_at_checked(end)?;
        let (user, authority) = match authority.rsplit_once('@') {
            Some((user, authority)) => (Some(user.to_owned()), authority),
            None => (None, authority),
        };
        let (host, port) = split_port(authority)?;
        let target = if target.starts_with('/') {
            target.to_owned()
        } else {
            format!("/{target}")
        };
        Some(Self {
            port: port.or(match scheme.as_str() {
                "https" | "wss" => Some(443),
                _ => Some(80),
            }),
            scheme: Some(scheme),
            host: Some(host.to_owned()),
            authority: authority.to_owned(),
            target,
            user,
        })
    }

    pub(crate) fn entry(self, request: Vec<u8>) -> Entry {
        Entry {
            scheme: self.scheme,
            host: self.host,
            port: self.port,
            request,
            ..Entry::default()
        }
    }
}

pub(crate) fn is_scheme(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "ws" | "wss")
}

/// Splits `host:port`, also with an IPv6 address in brackets.
pub(crate) fn split_port(authority: &str) -> Option<(&str, Option<u16>)> {
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => {
            (host, Some(port).filter(|port| !port.is_empty()))
        }
        _ => (authority, None),
    };
    if host.is_empty() || (host.contains(':') && !host.starts_with('[')) {
        return None;
    }
    let port = match port {
        Some(port) => Some(port.parse().ok()?),
        None => None,
    };
    Some((host, port))
}

/// Joins the parts. `None` when a part would end its line and so add another header or message.
pub(crate) fn build(first: &str, headers: &[(String, String)], body: &[u8]) -> Option<Vec<u8>> {
    let is_line = |text: &str| !text.bytes().any(|byte| matches!(byte, b'\r' | b'\n' | 0));
    let is_name = |name: &str| {
        !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !b"\"(),/:;<=>?@[\\]{}".contains(&byte))
    };
    if !is_line(first) {
        return None;
    }
    let mut message = format!("{first}\r\n");
    for (name, value) in headers {
        if !is_name(name) || !is_line(value) {
            return None;
        }
        message.push_str(name);
        message.push_str(": ");
        message.push_str(value);
        message.push_str("\r\n");
    }
    message.push_str("\r\n");
    let mut message = message.into_bytes();
    message.extend_from_slice(body);
    Some(message)
}

pub(crate) fn has(headers: &[(String, String)], wanted: &str) -> bool {
    headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(wanted))
}

/// Makes the headers fit a body that the file holds without its transfer or content encoding.
/// Returns the headers that this removed.
pub(crate) fn fit(
    headers: &mut Vec<(String, String)>,
    body: &[u8],
    is_decoded: bool,
) -> Vec<(String, String)> {
    let length = body.len().to_string();
    let mut removed = Vec::new();
    headers.retain(|(name, value)| {
        let is_wrong = name.eq_ignore_ascii_case("transfer-encoding")
            || (is_decoded && name.eq_ignore_ascii_case("content-encoding"))
            || (name.eq_ignore_ascii_case("content-length") && value.trim() != length);
        if is_wrong {
            removed.push((name.clone(), value.clone()));
        }
        !is_wrong
    });
    if !has(headers, "content-length") && (!body.is_empty() || !removed.is_empty()) {
        headers.push(("Content-Length".to_owned(), length));
    }
    removed
}

/// Whether this is one word that can be a method.
pub(crate) fn is_method(method: &str) -> bool {
    !method.is_empty()
        && method.len() <= 64
        && method
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_!#$%&'*+.^`|~".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::{Place, build, fit};

    #[test]
    fn a_url_keeps_its_exact_path() {
        let place = Place::parse("https://me:pw@App.example:8443/a/../b?x=%2f#frag").unwrap();
        assert_eq!(place.scheme.as_deref(), Some("https"));
        assert_eq!(place.host.as_deref(), Some("App.example"));
        assert_eq!(place.port, Some(8443));
        assert_eq!(place.target, "/a/../b?x=%2f");
        assert_eq!(place.user.as_deref(), Some("me:pw"));
        let place = Place::parse("http://[::1]?q").unwrap();
        assert_eq!(
            (place.host.as_deref(), place.port),
            (Some("[::1]"), Some(80))
        );
        assert_eq!(place.target, "/?q");
        for bad in [
            "",
            "ftp://a/",
            "file:///etc/passwd",
            "http://a/\r\nX: y",
            "http://a b/",
            "http://a:99999/",
            "http://::1/",
            "http:///x",
        ] {
            assert_eq!(Place::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn no_part_can_add_a_header_or_a_message() {
        let header = |name: &str, value: &str| vec![(name.to_owned(), value.to_owned())];
        assert!(build("GET / HTTP/1.1", &header("A", "b"), b"").is_some());
        assert_eq!(build("GET / HTTP/1.1\r\nX: y", &[], b""), None);
        for (name, value) in [
            ("A", "b\r\nC: d"),
            ("A", "b\nC"),
            ("A: b\r\nC", "d"),
            ("", "x"),
        ] {
            assert_eq!(build("GET / HTTP/1.1", &header(name, value), b""), None);
        }
    }

    #[test]
    fn a_decoded_body_gets_headers_that_fit() {
        let mut headers: Vec<_> = [
            ("Content-Encoding", "gzip"),
            ("transfer-encoding", "chunked"),
            ("X", "y"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into();
        assert_eq!(fit(&mut headers, b"abc", true).len(), 2);
        let left: Vec<_> = headers.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(left, ["X", "Content-Length"]);
    }
}
