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
    ///
    /// The path is read at every decoding depth, decoded before and after it is split, with and
    /// without treating backslashes as slashes, repeated slashes as one, and decoded `?`, `#` and
    /// zero bytes as the end. The cost grows linearly with the length of the path.
    pub fn excludes(&self, path: &str) -> bool {
        let path = path.split('?').next().unwrap_or_default();
        if !path.starts_with('/') {
            // A full URL, `*` or an empty target says nothing certain about the path.
            return true;
        }
        let prefix: Vec<String> = self.0.iter().map(|part| clean(&fold(part))).collect();
        let prefix: Vec<&str> = prefix.iter().map(String::as_str).collect();

        let mut whole = path.as_bytes().to_vec();
        let mut parts: Vec<Vec<u8>> = path.split('/').map(Into::into).collect();
        for _ in 0..=MAX_DECODES {
            let text = fold(&String::from_utf8_lossy(&unshorten(&whole)));
            if text_falls_under(&text, &prefix) {
                return true;
            }
            let split_first: Vec<String> = parts
                .iter()
                .map(|part| clean(&fold(&String::from_utf8_lossy(&unshorten(part)))))
                .collect();
            if walks_into(&split_first, &prefix) {
                return true;
            }
            let decoded = percent_decode(&whole);
            if decoded == whole {
                break;
            }
            whole = decoded;
            parts = parts.iter().map(|part| percent_decode(part)).collect();
        }
        false
    }
}

fn text_falls_under(text: &str, prefix: &[&str]) -> bool {
    let ended = text.split(['?', '#', '\0']).next().unwrap_or_default();
    // Some servers read `//host/path` as a host followed by a path.
    let after_host = text
        .strip_prefix("//")
        .and_then(|rest| rest.split_once('/'))
        .map_or("", |(_, path)| path);
    [text, ended, after_host].into_iter().any(|reading| {
        let split =
            |separators: &[char]| -> Vec<String> { reading.split(separators).map(clean).collect() };
        walks_into(&split(&['/', '\\']), prefix)
            || (reading.contains('\\') && walks_into(&split(&['/']), prefix))
    })
}

/// Follows the segments and reports whether they are ever inside the prefix.
///
/// A path that climbs out again still counts, because a server may apply access rules before it
/// resolves the dots.
fn walks_into(segments: &[String], prefix: &[&str]) -> bool {
    [true, false].into_iter().any(|join_slashes| {
        let mut steps: Vec<&str> = Vec::new();
        // The same steps without empty ones, kept separately so that a path of a thousand slashes
        // does not have to be searched again at each step.
        let mut inside: Vec<&str> = Vec::new();
        let last = segments.iter().rposition(|segment| !segment.is_empty());
        segments.iter().enumerate().any(|(index, segment)| {
            match segment.as_str() {
                "" if join_slashes => {}
                "" => steps.push(""),
                "." => {}
                ".." => {
                    if steps.pop().is_some_and(|step| !step.is_empty()) {
                        inside.pop();
                    }
                }
                other => {
                    steps.push(other);
                    inside.push(other);
                }
            }
            is_under(&inside, prefix, Some(index) == last)
        })
    })
}

fn is_under(steps: &[&str], prefix: &[&str], at_end: bool) -> bool {
    if steps.starts_with(prefix) {
        return true;
    }
    // Several frameworks serve `/admin.json` from the same handler as `/admin`.
    let (Some((last, before)), Some((expected, rest))) = (steps.split_last(), prefix.split_last())
    else {
        return false;
    };
    at_end
        && before == rest
        && last
            .strip_prefix(expected)
            .and_then(|end| end.strip_prefix('.'))
            .is_some_and(|format| format.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// Removes `;parameters`, and the trailing dots and spaces that Windows servers ignore.
fn clean(segment: &str) -> String {
    let segment = segment.split(';').next().unwrap_or_default();
    let trimmed = segment.trim_end_matches(' ');
    if matches!(trimmed, "." | "..") {
        return trimmed.to_owned();
    }
    trimmed.trim_end_matches([' ', '.']).to_owned()
}

/// Lowercases, turns full-width characters into ASCII and drops control characters except zero
/// bytes, which some servers treat as the end.
fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\0')
        .map(narrow)
        .flat_map(char::to_lowercase)
        .collect()
}

fn narrow(character: char) -> char {
    match u32::from(character) {
        code @ 0xff01..=0xff5e => code
            .checked_sub(0xfee0)
            .and_then(char::from_u32)
            .unwrap_or(character),
        _ => character,
    }
}

/// Turns the invalid two-byte UTF-8 forms of ASCII, such as `C0 AF` for a slash, into ASCII.
fn unshorten(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut rest = input;
    while let Some((&byte, tail)) = rest.split_first() {
        if let (0xc0 | 0xc1, Some((&next @ 0x80..=0xbf, after))) = (byte, tail.split_first()) {
            output.push(((byte & 1) << 6) | (next & 0x3f));
            rest = after;
        } else {
            output.push(byte);
            rest = tail;
        }
    }
    output
}

/// Returns decoded segments, or `None` when servers could read the path differently.
fn clear_segments(path: &str) -> Option<Vec<String>> {
    let path = path.split('?').next()?.strip_prefix('/')?;
    if path.contains('#') {
        return None;
    }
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
        let unclear = decoded.trim_end_matches([' ', '.']).is_empty()
            || decoded.contains(['/', '\\', '%', ';'])
            || decoded.chars().any(|c| c.is_control() || narrow(c) != c);
        if unclear {
            return None;
        }
        segments.push(decoded);
    }
    Some(segments)
}

/// Decodes `%XX` and the `%uXXXX` form that some Windows servers accept.
fn percent_decode(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut rest = input;
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%'
            && let [b'u' | b'U', a, b, c, d, after @ ..] = tail
            && let Some(character) = unicode_value([*a, *b, *c, *d])
        {
            let mut buffer = [0; 4];
            output.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
            rest = after;
        } else if byte == b'%'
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

fn unicode_value(digits: [u8; 4]) -> Option<char> {
    let mut code = 0_u32;
    for digit in digits {
        code = (code << 4) | u32::from(hex_value(digit)?);
    }
    char::from_u32(code)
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
            "/api#/../admin",
            "/api/..%c0%afadmin",
            "/api/%u002e%u002e/admin",
            "/api/..\u{ff0f}admin",
            "/api/x\ty",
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
            "/x/../admin/../public",
            "/x/%2e%2e/admin/%2e%2e/public",
            "/admin%3fx",
            "/admin%23x",
            "/admin%00.html",
            "/x#/../admin",
            "/admin%20",
            "/admin.",
            "/admin.json",
            "/ad\tmin",
            "/ad%0amin",
            "/x/..%c0%afadmin",
            "/x/%c0%ae%c0%ae/admin",
            "/%u0061dmin",
            "/x/..%u002fadmin",
            "/x/..\u{ff0f}admin",
            "//other.test/admin",
            "http://a.test/admin",
            "admin",
            "",
            "/x/..%5c/admin",
            "/x/.. /admin",
        ] {
            assert!(admin.excludes(path), "{path}");
        }
        for path in [
            "/administrator",
            "/x/admin",
            "/public?next=/admin",
            "/admin.v2/x",
            "/x%3f/admin",
        ] {
            assert!(!admin.excludes(path), "{path}");
        }
    }

    #[test]
    fn exclusions_match_servers_that_split_before_they_decode_or_join() {
        let admin = prefix("/x/admin");
        for path in [
            "/x//../admin",
            "/x/a%2fb/%2e%2e/admin",
            "/x/a\\b/../admin",
            "/x/admin",
        ] {
            assert!(admin.excludes(path), "{path}");
        }
        assert!(!admin.excludes("/x/a/admin"));
    }

    #[test]
    fn long_hostile_paths_are_read_quickly() {
        let started = std::time::Instant::now();
        for part in ["/", "/..", "/a", "%25", "/%2e%2e", "\\"] {
            let path = format!("/x{}", part.repeat(100_000));
            let _ = prefix("/admin").excludes(&path);
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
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
