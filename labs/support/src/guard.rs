//! Refuses requests that name an unexpected host.
//!
//! A website can point its own domain at `127.0.0.1` and then talk to a local server as if it
//! were its own origin. Such a request still carries the website's name in `Host`, so a lab
//! answers only to an address or to `localhost`, with its own port.

use std::net::{IpAddr, SocketAddr};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};

/// Decides which `Host` values a lab answers to.
#[derive(Clone, Copy, Debug)]
pub struct HostGuard {
    port: u16,
    remote: bool,
}

impl HostGuard {
    /// Creates the guard for a listening address.
    pub const fn new(address: SocketAddr) -> Self {
        Self {
            port: address.port(),
            remote: !address.ip().to_canonical().is_loopback(),
        }
    }

    /// Whether a `Host` or `:authority` value names this lab.
    ///
    /// SECURITY: names other than `localhost` are always refused, because a name can be pointed
    /// anywhere by whoever controls it. An address cannot.
    pub fn allows(self, host: &str) -> bool {
        let (name, port) = match host.rsplit_once(':') {
            Some((name, port)) if !port.ends_with(']') => (name, port.parse().ok()),
            _ => (host, Some(80)),
        };
        if port != Some(self.port) {
            return false;
        }
        if name.eq_ignore_ascii_case("localhost") {
            return true;
        }
        let address = match name.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
            Some(inner) => inner.parse().map(IpAddr::V6),
            None => name.parse().map(IpAddr::V4),
        };
        address.is_ok_and(|address| self.remote || address.to_canonical().is_loopback())
    }

    /// Whether a whole request names this lab, in its target and in exactly one `Host` header.
    pub fn allows_request(self, uri: &Uri, headers: &HeaderMap) -> bool {
        let authority = uri.authority().map(axum::http::uri::Authority::as_str);
        let mut hosts = headers.get_all(header::HOST).iter();
        let host = hosts.next().map(|value| value.to_str().unwrap_or_default());
        if hosts.next().is_some() || (authority.is_none() && host.is_none()) {
            return false;
        }
        authority
            .into_iter()
            .chain(host)
            .all(|name| self.allows(name))
    }

    /// Puts the guard in front of every route.
    pub fn protect(self, router: Router) -> Router {
        router.layer(middleware::from_fn_with_state(self, check))
    }
}

async fn check(State(guard): State<HostGuard>, request: Request, next: Next) -> Response {
    if guard.allows_request(request.uri(), request.headers()) {
        next.run(request).await
    } else {
        (
            StatusCode::MISDIRECTED_REQUEST,
            "This lab answers only to its own address.\n",
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, Uri};

    use super::HostGuard;

    fn guard(address: &str) -> HostGuard {
        HostGuard::new(address.parse().unwrap())
    }

    #[test]
    fn answers_only_to_its_own_address() {
        let local = guard("127.0.0.1:4000");
        for host in [
            "127.0.0.1:4000",
            "localhost:4000",
            "LOCALHOST:4000",
            "[::1]:4000",
        ] {
            assert!(local.allows(host), "refused {host}");
        }
        for host in [
            "",
            "127.0.0.1",
            "127.0.0.1:4001",
            "127.0.0.1:",
            "evil.example:4000",
            "localhost.evil.example:4000",
            "127.0.0.1.evil.example:4000",
            "evil.example",
            "192.168.1.10:4000",
            "[::1]",
            "[::1:4000",
            "user@127.0.0.1:4000",
            "localhost.:4000",
        ] {
            assert!(!local.allows(host), "accepted {host}");
        }
        assert!(guard("127.0.0.1:80").allows("127.0.0.1"));
        assert!(guard("[::1]:80").allows("[::1]"));
    }

    #[test]
    fn a_remote_lab_still_refuses_names() {
        let remote = guard("192.168.1.10:4000");
        assert!(remote.allows("192.168.1.10:4000"));
        assert!(!remote.allows("evil.example:4000"));
    }

    #[test]
    fn a_request_must_name_the_lab_everywhere() {
        let local = guard("127.0.0.1:4000");
        let request = |uri: &str, hosts: &[&'static str]| {
            let mut headers = HeaderMap::new();
            for host in hosts {
                headers.append("host", HeaderValue::from_static(host));
            }
            local.allows_request(&uri.parse::<Uri>().unwrap(), &headers)
        };
        assert!(request("/", &["127.0.0.1:4000"]));
        assert!(request("http://127.0.0.1:4000/", &["127.0.0.1:4000"]));
        assert!(!request("/", &[]));
        assert!(!request("/", &["127.0.0.1:4000", "127.0.0.1:4000"]));
        assert!(!request("http://evil.example/", &["127.0.0.1:4000"]));
        assert!(!request("http://127.0.0.1:4000/", &["evil.example"]));
    }
}
