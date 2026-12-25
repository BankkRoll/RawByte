//! Path rules that resist encoding tricks.
//!
//! Servers disagree on what a path like `/admin%2f..%2fpublic` means. The gate settles doubt
//! toward blocking: an exclusion matches if any reasonable reading falls under it, and an
//! inclusion matches only if the path has a single clear reading.

/// Decoding deeper than this adds nothing: a server that decodes four times is not realistic.
const MAX_DECODES: usize = 4;

/// A path prefix that ends at a segment boundary. `/api` covers `/api` and `/api/x`, not `/apix`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PathPrefix(Vec<String>);

impl PathPrefix {
    /// Reads a prefix from a rule. Returns `None` if the prefix has no single clear reading.
    pub fn parse(text: &str) -> Option<Self> {
        clear_segments(text).map(Self)
    }

    /// Whether an inclusion with this prefix covers a request path.
    pub fn includes(&self, path: &str) -> bool {
        clear_segments(path).is_some_and(|segments| segments.starts_with(&self.0))
    }

    /// Whether an exclusion with this prefix covers any reasonable reading of a request path.
    pub fn excludes(&self, path: &str) -> bool {
        let prefix: Vec<String> = self.0.iter().map(|s| s.to_lowercase()).collect();
        let mut bytes = strip_query(path).as_bytes().to_vec();
        for _ in 0..=MAX_DECODES {
            let text = String::from_utf8_lossy(&bytes)
                .to_lowercase()
                .replace('\\', "/");
            let as_written: Vec<&str> = split(&text).collect();
            // A path that climbs out of the prefix is still refused, because a server may apply
            // access rules before it resolves the dots.
            if starts_with(&as_written, &prefix) || starts_with(&resolve(&as_written), &prefix) {
                return true;
            }
            let decoded = percent_decode(&bytes);
            if decoded == bytes {
                break;
            }
            bytes = decoded;
        }
        false
    }
}

fn starts_with(segments: &[&str], prefix: &[String]) -> bool {
    segments.len() >= prefix.len() && segments.iter().zip(prefix).all(|(a, b)| a == b)
}

fn strip_query(path: &str) -> &str {
    path.split(['?', '#']).next().unwrap_or_default()
}

/// Splits into segments, ignoring repeated slashes and `;parameters`.
fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split('/')
        .map(|segment| segment.split(';').next().unwrap_or_default())
        .filter(|segment| !segment.is_empty())
}

fn resolve<'a>(segments: &[&'a str]) -> Vec<&'a str> {
    let mut output = Vec::new();
    for &segment in segments {
        match segment {
            "." => {}
            ".." => {
                output.pop();
            }
            other => output.push(other),
        }
    }
    output
}

/// Returns decoded segments, or `None` when servers could read the path differently.
fn clear_segments(path: &str) -> Option<Vec<String>> {
    let path = strip_query(path).strip_prefix('/')?;
    let mut segments = Vec::new();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        if part.is_empty() {
            // Only a single trailing slash is clear.
            if parts.peek().is_some() {
                return None;
            }
            continue;
        }
        let decoded = String::from_utf8(percent_decode(part.as_bytes())).ok()?;
        let unclear = decoded == "."
            || decoded == ".."
            || decoded.contains(['/', '\\', '%', ';'])
            || decoded.chars().any(char::is_control);
        if unclear {
            return None;
        }
        segments.push(decoded);
    }
    Some(segments)
}

fn percent_decode(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut rest = input;
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%'
            && let [high, low, after @ ..] = tail
            && let (Some(high), Some(low)) = (hex_value(*high), hex_value(*low))
        {
            output.push((high << 4) | low);
            rest = after;
        } else {
            output.push(byte);
            rest = tail;
        }
    }
    output
}

const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte.wrapping_sub(b'0')),
        b'a'..=b'f' => Some(byte.wrapping_sub(b'a').wrapping_add(10)),
        b'A'..=b'F' => Some(byte.wrapping_sub(b'A').wrapping_add(10)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::PathPrefix;

    fn prefix(text: &str) -> PathPrefix {
        PathPrefix::parse(text).unwrap()
    }

    #[test]
    fn prefixes_end_at_a_segment() {
        let api = prefix("/api");
        assert!(api.includes("/api"));
        assert!(api.includes("/api/"));
        assert!(api.includes("/api/users?id=1"));
        assert!(!api.includes("/apix"));
        assert!(!api.includes("/"));
    }

    #[test]
    fn inclusions_refuse_unclear_paths() {
        let api = prefix("/api");
        for path in [
            "/api/../admin",
            "/api/%2e%2e/admin",
            "/api/%252e%252e/admin",
            "/api/..%2fadmin",
            "/api/..;/admin",
            "/api//../admin",
            "/api\\..\\admin",
            "/api/x%00",
            "api/users",
        ] {
            assert!(!api.includes(path), "{path}");
        }
    }

    #[test]
    fn exclusions_match_every_reading() {
        let admin = prefix("/admin");
        for path in [
            "/admin",
            "/ADMIN/users",
            "//admin",
            "/./admin",
            "/x/../admin",
            "/%61dmin",
            "/%2561dmin",
            "/x/%2e%2e/admin",
            "/x/..%2fadmin",
            "/x/..%5cadmin",
            "/\\admin",
            "/admin;x=1/users",
            "/x/..;/admin",
            "/admin/../public",
        ] {
            assert!(admin.excludes(path), "{path}");
        }
        for path in ["/administrator", "/x/admin", "/public?next=/admin"] {
            assert!(!admin.excludes(path), "{path}");
        }
    }

    proptest! {
        #[test]
        fn never_panics(path in "\\PC{0,80}") {
            let admin = prefix("/admin");
            let _ = (admin.includes(&path), admin.excludes(&path));
        }

        #[test]
        fn encoding_any_letters_does_not_avoid_an_exclusion(mask in prop::collection::vec(0..3u8, 5)) {
            let letters = "admin".bytes().zip(mask).map(|(letter, depth)| match depth {
                0 => char::from(letter).to_string(),
                1 => format!("%{letter:02x}"),
                _ => format!("%25{letter:02X}"),
            });
            let path = format!("/{}", letters.collect::<String>());
            prop_assert!(prefix("/admin").excludes(&path), "{}", path);
        }
    }
}
