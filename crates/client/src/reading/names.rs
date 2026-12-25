//! Headers that name a host or path other than the request line does.
//!
//! Each of these is acted on by a real server or framework, so the client treats its value as one
//! more place where the request could end up:
//!
//! - `X-Original-URL` and `X-Rewrite-URL` replace the path in IIS, Symfony and Laminas.
//!   `X-Original-URI`, `X-Forwarded-Uri`, `X-Replaced-Path` and similar ones carry the path from
//!   nginx, Caddy, Traefik or Envoy to the server that decides about access.
//! - `X-Forwarded-Prefix` is put in front of the path. `SCRIPT_NAME` and `PATH_INFO` split the path
//!   in two for WSGI servers such as gunicorn, which takes both from a trusted proxy.
//! - `Destination` names the second resource of a `WebDAV` `COPY` or `MOVE`.
//! - `X-Forwarded-Host`, `Forwarded`, `X-Host` and similar ones replace the host in most
//!   frameworks, and some proxies choose the server by them. Any other name that ends with
//!   `-Host` counts too, because every product has its own.
//!
//! Headers about the sender, such as `X-Forwarded-For`, change no receiver. `Referer` and `Origin`
//! name other sites in normal traffic and never route a request. Neither kind is checked.

/// What a header can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// Its value is a host with an optional port.
    Host,
    /// Its value lists hosts.
    Hosts,
    /// The `Forwarded` header, with a `host=` part.
    Forwarded,
    /// Its value is a path or URL.
    Url,
    /// Its value is put in front of the path.
    Prefix,
    /// It decides where the message ends.
    Framing,
}

const NAMES: &[(&str, Role)] = &[
    ("host", Role::Host),
    ("x-forwarded-host", Role::Hosts),
    ("x-forwarded-server", Role::Hosts),
    ("x-host", Role::Hosts),
    ("x-http-host-override", Role::Hosts),
    ("x-original-host", Role::Hosts),
    ("x-proxy-host", Role::Hosts),
    ("x-rewrite-host", Role::Hosts),
    ("forwarded", Role::Forwarded),
    ("destination", Role::Url),
    ("path-info", Role::Url),
    ("request-uri", Role::Url),
    ("x-envoy-original-path", Role::Url),
    ("x-forwarded-path", Role::Url),
    ("x-forwarded-uri", Role::Url),
    ("x-forwarded-url", Role::Url),
    ("x-http-destinationurl", Role::Url),
    ("x-http-path-override", Role::Url),
    ("x-original-uri", Role::Url),
    ("x-original-url", Role::Url),
    ("x-override-url", Role::Url),
    ("x-proxy-url", Role::Url),
    ("x-replaced-path", Role::Url),
    ("x-rewrite-uri", Role::Url),
    ("x-rewrite-url", Role::Url),
    ("script-name", Role::Prefix),
    ("x-forwarded-prefix", Role::Prefix),
    ("x-script-name", Role::Prefix),
    ("content-length", Role::Framing),
    ("transfer-encoding", Role::Framing),
];

/// Longer than every name above.
const LONGEST: usize = 40;

/// The end of a name the way the most tolerant server reads it: lowercase, without spaces, control
/// characters and bytes above ASCII, and with `_` as `-`, which CGI and WSGI cannot tell apart.
/// The flag says whether that is the whole name.
fn normalize(name: &[u8]) -> (String, bool) {
    let mut letters = name
        .iter()
        .rev()
        .filter(|byte| byte.is_ascii_graphic())
        .map(|&byte| match byte {
            b'_' => '-',
            other => char::from(other.to_ascii_lowercase()),
        });
    let mut end: Vec<char> = letters.by_ref().take(LONGEST).collect();
    end.reverse();
    (end.into_iter().collect(), letters.next().is_none())
}

/// What this header can change, if anything. With `any_start`, a name also counts when other bytes
/// stand before it.
pub(super) fn role(name: &[u8], any_start: bool) -> Option<Role> {
    let (name, is_whole) = normalize(name);
    let exact = NAMES
        .iter()
        .find(|(known, _)| is_whole && *known == name)
        .or_else(|| {
            NAMES
                .iter()
                .filter(|(known, _)| any_start && name.ends_with(known))
                .max_by_key(|(known, _)| known.len())
        });
    let is_other_host = is_whole && name.ends_with("-host");
    exact
        .map(|(_, role)| *role)
        .or_else(|| is_other_host.then_some(Role::Hosts))
}

/// Whether some server takes the host or path of a request from a header with this name, also
/// from a name that only a tolerant server recognizes. `Host` itself is one of them.
///
/// [`crate::Client`] checks the values of these headers. This is for a component that has to refuse
/// or notice them in a request which does not go through it.
pub fn changes_receiver(name: &[u8]) -> bool {
    match role(name, false) {
        Some(Role::Host | Role::Hosts | Role::Forwarded | Role::Url | Role::Prefix) => true,
        Some(Role::Framing) | None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, NAMES, Role, changes_receiver, role};

    #[test]
    fn only_names_that_lead_elsewhere_change_the_receiver() {
        for name in [
            "host",
            " X_Forwarded-Host",
            "X-Any-Host",
            "Forwarded",
            "x-original-url\t",
            "SCRIPT_NAME",
        ] {
            assert!(changes_receiver(name.as_bytes()), "{name:?}");
        }
        for name in [
            "Content-Length",
            "Transfer-Encoding",
            "Referer",
            "Cookie",
            "",
        ] {
            assert!(!changes_receiver(name.as_bytes()), "{name:?}");
        }
    }

    #[test]
    fn tolerant_spellings_are_recognized() {
        for name in [
            &b"Host"[..],
            b"HOST ",
            b"\tHost",
            b"Host\x0b",
            b"Ho\0st",
            b"Host\xa0",
        ] {
            assert_eq!(role(name, false), Some(Role::Host), "{name:?}");
        }
        assert_eq!(role(b"X_Original_URL", false), Some(Role::Url));
        assert_eq!(
            role(&[b"Host", &[b' '; 9000][..]].concat(), false),
            Some(Role::Host)
        );
        assert_eq!(role(b"X-Backend-Host", false), Some(Role::Hosts));
        assert_eq!(role(b"Ghost", false), None);
        assert_eq!(role(b"abcHost", true), Some(Role::Host));
        assert_eq!(
            role(&[&[b'x'; 90][..], b"host"].concat(), true),
            Some(Role::Host)
        );
        assert_eq!(role(&[&[b'x'; 90][..], b"host"].concat(), false), None);
        assert_eq!(role(b"Referer", true), None);
    }

    #[test]
    fn every_name_fits() {
        assert!(NAMES.iter().all(|(name, _)| name.len() < LONGEST));
    }
}
