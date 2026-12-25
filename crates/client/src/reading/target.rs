//! Request targets and host values.

use std::fmt::Write;

use rawbyte_gate::{Host, Scheme, Target};

/// Turns bytes into text for path rules without losing any. Bytes that are not UTF-8 become
/// percent-encoded, which path rules decode again.
pub(super) fn path_text(bytes: &[u8]) -> String {
    str::from_utf8(bytes).map_or_else(
        |_| {
            let mut text = String::with_capacity(bytes.len());
            for &byte in bytes {
                if byte.is_ascii() {
                    text.push(char::from(byte));
                } else {
                    let _ = write!(text, "%{byte:02X}");
                }
            }
            text
        },
        ToOwned::to_owned,
    )
}

/// Whether a word starts like a full URL, such as `http://`.
pub(super) fn has_scheme(word: &[u8]) -> bool {
    let name = word
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(byte))
        .count();
    name > 0
        && word.first().is_some_and(u8::is_ascii_alphabetic)
        && word
            .get(name..)
            .is_some_and(|rest| rest.starts_with(b"://"))
}

/// Whether a word is certainly a path or URL, and not part of a sentence.
pub(super) fn is_clear_start(word: &[u8]) -> bool {
    word.starts_with(b"/") || has_scheme(word)
}

/// The part of a path or full URL from the first slash of its path on.
pub(super) fn path_part(word: &[u8]) -> &[u8] {
    if !has_scheme(word) {
        return word;
    }
    let mut slashes = word.iter().enumerate().filter(|(_, byte)| **byte == b'/');
    slashes
        .nth(2)
        .and_then(|(at, _)| word.get(at..))
        .unwrap_or(b"/")
}

/// Reads a full HTTP URL. Returns `None` if it has another scheme, sign-in data or an unclear
/// host.
pub(super) fn absolute(word: &[u8]) -> Option<(Target, String)> {
    let at = memchr::memmem::find(word, b"://")?.checked_add(3)?;
    let rest = word.get(at..)?;
    let end = rest
        .iter()
        .position(|byte| b"/?#".contains(byte))
        .unwrap_or(rest.len());
    let origin = str::from_utf8(word.get(..at.checked_add(end)?)?).ok()?;
    let (target, _) = Target::from_url(origin).ok()?;
    if target.scheme == Scheme::Tcp {
        return None;
    }
    let path = path_text(rest.get(end..)?);
    let path = if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    };
    Some((target, path))
}

/// Reads a host with an optional port. Without a port it means the port of the connection.
pub(crate) fn authority(value: &[u8], connection: &Target) -> Option<Target> {
    let text = str::from_utf8(value).ok()?;
    if text.contains(['/', '?', '#']) {
        return None;
    }
    if !text.contains(':') || text.ends_with(']') {
        return Some(Target {
            host: Host::parse(text).ok()?,
            ..connection.clone()
        });
    }
    let scheme = match connection.scheme {
        Scheme::Http => "http",
        Scheme::Https => "https",
        Scheme::Tcp => "tcp",
    };
    let (target, _) = Target::from_url(&format!("{scheme}://{text}")).ok()?;
    Some(target)
}

/// The host in a path such as `//host.test/x`, which some servers read as a URL without a scheme.
///
/// Only something with a dot counts. Otherwise the common test path `//admin` would name a host.
pub(super) fn host_after_slashes(path: &[u8], connection: &Target) -> Option<Target> {
    let slashes = path
        .iter()
        .take_while(|byte| matches!(byte, b'/' | b'\\'))
        .count();
    if slashes < 2 {
        return None;
    }
    let rest = path.get(slashes..)?;
    let name = rest
        .split(|byte| b"/\\?#".contains(byte))
        .next()
        .unwrap_or_default();
    let name = name.rsplit(|&byte| byte == b'@').next().unwrap_or_default();
    if !name.contains(&b'.') && !name.starts_with(b"[") {
        return None;
    }
    authority(name, connection)
}

#[cfg(test)]
mod tests {
    use super::{absolute, authority, has_scheme, host_after_slashes, path_part, path_text};
    use rawbyte_gate::Target;

    fn connection() -> Target {
        Target::from_url("https://a.test:8443/").unwrap().0
    }

    fn read(value: &str) -> Option<String> {
        authority(value.as_bytes(), &connection()).map(|target| target.to_string())
    }

    #[test]
    fn a_host_without_a_port_means_the_port_of_the_connection() {
        assert_eq!(read("B.test."), Some("https://b.test:8443".to_owned()));
        assert_eq!(read("b.test:80"), Some("https://b.test:80".to_owned()));
        assert_eq!(read("[::1]"), Some("https://[::1]:8443".to_owned()));
        assert_eq!(read("[::1]:1"), Some("https://[::1]:1".to_owned()));
        for value in [
            "a.test@b.test",
            "a.test/",
            "a.test#b.test",
            "a.test?b",
            "a.test\\b.test",
            "a.test b.test",
            "a.test,b.test",
            "a.test:x",
            "a.test:",
            "a.test:1:2",
            "a.test:80@b.test",
            "a.test\0",
            "::1",
        ] {
            assert_eq!(read(value), None, "{value:?}");
        }
    }

    #[test]
    fn full_urls_keep_their_path_as_written() {
        for (url, target, path) in [
            ("HTTP://B.test/x/../y?z", "http://b.test:80", "/x/../y?z"),
            ("https://b.test", "https://b.test:443", "/"),
            ("https://b.test?x", "https://b.test:443", "/?x"),
            (
                "https://b.test#/../admin",
                "https://b.test:443",
                "/#/../admin",
            ),
            ("https://b.test/a\\b", "https://b.test:443", "/a\\b"),
        ] {
            let (found, rest) = absolute(url.as_bytes()).unwrap();
            assert_eq!((found.to_string().as_str(), rest.as_str()), (target, path));
        }
        for url in [
            "http://a.test@b.test/",
            "http://a.test\\@b.test/",
            "http:///b.test/",
            "ftp://b.test/",
            "gopher://b.test:1/",
            "tcp://b.test:1/",
            "http://",
        ] {
            assert!(absolute(url.as_bytes()).is_none(), "{url}");
        }
        assert!(!has_scheme(b"://x") && !has_scheme(b"http:/x") && !has_scheme(b"\"http://x"));
        assert_eq!(path_part(b"http://a.test/x/y"), b"/x/y");
        assert_eq!(path_part(b"http://a.test"), b"/");
    }

    #[test]
    fn a_host_after_two_slashes_needs_a_dot() {
        let read = |path: &str| {
            host_after_slashes(path.as_bytes(), &connection()).map(|target| target.host.to_string())
        };
        assert_eq!(read("//b.test/x"), Some("b.test".to_owned()));
        assert_eq!(read("/\\b.test/x"), Some("b.test".to_owned()));
        assert_eq!(read("///a.test@b.test"), Some("b.test".to_owned()));
        assert_eq!(read("//admin/x.y"), None);
        assert_eq!(read("/b.test/x"), None);
    }

    #[test]
    fn path_text_keeps_every_byte() {
        assert_eq!(path_text("/é".as_bytes()), "/é");
        assert_eq!(path_text(b"/\xc0\xafx"), "/%C0%AFx");
    }
}
