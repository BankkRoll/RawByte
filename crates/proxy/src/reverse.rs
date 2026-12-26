//! A listener that stands for one site.
//!
//! SECURITY: this listener answers like a website, and every website that the person visits can
//! send requests to it. A page of another site must neither act on the target through it nor read
//! its answers under a name of its own that leads here. So a request has to name this listener or
//! the target, and must not come from a page of another site.

use std::net::SocketAddr;

use rawbyte_gate::{Host, Scheme, Target};

use crate::http1::RequestHead;

/// Reads `host` or `host:port` without any second reading.
pub(crate) fn authority_of(scheme: &str, value: &[u8]) -> Option<Target> {
    let is_plain = |byte: &u8| byte.is_ascii_alphanumeric() || b".-_:[]".contains(byte);
    if value.is_empty() || !value.iter().all(is_plain) {
        return None;
    }
    let text = str::from_utf8(value).ok()?;
    let (target, _) = Target::from_url(&format!("{scheme}://{text}")).ok()?;
    Some(target)
}

const fn scheme_of(target: &Target) -> &'static str {
    match target.scheme {
        Scheme::Https => "https",
        Scheme::Http | Scheme::Tcp => "http",
    }
}

fn is_this_machine(host: &Host) -> bool {
    host.name() == Some("localhost") || host.ip().is_some_and(|address| address.is_loopback())
}

/// Whether the request was meant for this listener.
pub(crate) fn is_meant(head: &RequestHead, listener: SocketAddr, target: &Target) -> bool {
    let mut hosts = head.values("host");
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return false;
    };
    let is_listener = ["http", "https"].iter().any(|scheme| {
        authority_of(scheme, host)
            .is_some_and(|named| named.port == listener.port() && is_this_machine(&named.host))
    });
    if !is_listener && authority_of(scheme_of(target), host).as_ref() != Some(target) {
        return false;
    }
    let mut origins = head.values("origin").peekable();
    if origins.peek().is_some() {
        return origins.all(|origin| is_near(origin, target));
    }
    !head
        .values("sec-fetch-site")
        .any(|value| value.eq_ignore_ascii_case(b"cross-site"))
}

/// Whether a page of this origin is on this computer, or belongs to the target.
fn is_near(origin: &[u8], target: &Target) -> bool {
    ["http", "https"].iter().any(|scheme| {
        origin
            .strip_prefix(scheme.as_bytes())
            .and_then(|rest| rest.strip_prefix(b"://"))
            .and_then(|rest| authority_of(scheme, rest))
            .is_some_and(|named| is_this_machine(&named.host) || named == *target)
    })
}

/// The `Host` that the target expects.
pub(crate) fn host_header(target: &Target) -> String {
    let host = match target.host.ip() {
        Some(address) if address.is_ipv6() => format!("[{address}]"),
        Some(address) => address.to_string(),
        None => target.host.name().unwrap_or_default().to_owned(),
    };
    let usual = match target.scheme {
        Scheme::Https => 443,
        Scheme::Http | Scheme::Tcp => 80,
    };
    if target.port == usual {
        host
    } else {
        format!("{host}:{}", target.port)
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_gate::Target;

    use super::{host_header, is_meant};
    use crate::http1::RequestHead;

    #[test]
    fn other_websites_cannot_use_the_listener() {
        let listener = "127.0.0.1:8080".parse().unwrap();
        let (target, _) = Target::from_url("https://a.test").unwrap();
        for (headers, expected) in [
            ("Host: 127.0.0.1:8080\r\n", true),
            ("Host: localhost:8080\r\n", true),
            ("Host: [::1]:8080\r\n", true),
            ("Host: a.test\r\n", true),
            ("Host: a.test:443\r\n", true),
            ("", false),
            ("Host: 127.0.0.1\r\n", false),
            ("Host: 127.0.0.1:8081\r\n", false),
            ("Host: evil.test:8080\r\n", false),
            ("Host: localhost.evil.test:8080\r\n", false),
            ("Host: evil@localhost:8080\r\n", false),
            ("Host: localhost:8080\r\nHost: localhost:8080\r\n", false),
            (
                "Host: localhost:8080\r\nOrigin: http://localhost:3000\r\n",
                true,
            ),
            ("Host: localhost:8080\r\nOrigin: https://a.test\r\n", true),
            ("Host: localhost:8080\r\nOrigin: http://a.test\r\n", false),
            (
                "Host: localhost:8080\r\nOrigin: https://evil.test\r\n",
                false,
            ),
            ("Host: localhost:8080\r\nOrigin: null\r\n", false),
            (
                "Host: localhost:8080\r\nOrigin: http://localhost\r\nOrigin: http://evil.test\r\n",
                false,
            ),
            ("Host: localhost:8080\r\nSec-Fetch-Site: none\r\n", true),
            (
                "Host: localhost:8080\r\nSec-Fetch-Site: cross-site\r\n",
                false,
            ),
        ] {
            let head = format!("GET / HTTP/1.1\r\n{headers}\r\n");
            let head = RequestHead::parse(head.into()).unwrap();
            assert_eq!(is_meant(&head, listener, &target), expected, "{headers:?}");
        }
    }

    #[test]
    fn the_target_sees_its_own_name() {
        for (url, expected) in [
            ("https://a.test", "a.test"),
            ("http://a.test:443", "a.test:443"),
            ("http://[::1]", "[::1]"),
            ("https://127.0.0.1:8443", "127.0.0.1:8443"),
        ] {
            assert_eq!(host_header(&Target::from_url(url).unwrap().0), expected);
        }
    }
}
