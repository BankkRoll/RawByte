//! Looks for hidden requests in a body that is sent while it arrives.
//!
//! A body in memory is searched before the first byte leaves. Here the start has left already when
//! the rest arrives, so a byte is held back until it is certain that no server could find a
//! request in what has left. If one appears, the connection ends before the byte that would make
//! it a request.

use super::{
    clear::parse_head,
    lines::{is_token_byte, is_wide_space},
    target::is_clear_start,
};

/// Most bytes held back. A body that needs more is refused, which is stricter than the search in
/// memory.
const MOST_HELD: usize = 8 * 1024;

const PREFACE: &[u8] = b"PRI * HTTP/2";

/// The words that stand before the number of a version.
const NAMES: [&[u8]; 3] = [b"http/", b"rtsp/", b"ice/"];

/// A server that ignores where the body ends could find a request in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hidden;

/// Where the first line with content is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum First {
    /// Nothing but space so far.
    Blank,
    /// In the first word. `get` counts how much of `GET` it matches, up to 4 for anything longer.
    Method { is_token: bool, get: u8 },
    /// Between the first and the second word, or in the second one.
    Target { is_token: bool, is_get: bool },
    /// The line can no longer be a request without a version.
    Past,
}

/// The state between two parts of a body.
#[derive(Debug)]
pub(crate) struct UploadScan {
    first: First,
    /// Whether a word stands before the current one on this line.
    is_later_word: bool,
    is_in_word: bool,
    /// The start of the current word, as much as a version name needs.
    start: Vec<u8>,
    /// Whether the current word is a version so far.
    is_version: bool,
    preface: usize,
    /// The second word of the first line.
    target: Vec<u8>,
    held: Vec<u8>,
}

impl UploadScan {
    pub(crate) const fn new() -> Self {
        Self {
            first: First::Blank,
            is_later_word: false,
            is_in_word: false,
            start: Vec::new(),
            is_version: false,
            preface: 0,
            target: Vec::new(),
            held: Vec::new(),
        }
    }

    /// Takes the next part, and adds to `output` what may leave now.
    pub(crate) fn feed(&mut self, part: &[u8], output: &mut Vec<u8>) -> Result<(), Hidden> {
        for &byte in part {
            self.preface(byte)?;
            if is_wide_space(byte) {
                self.space(byte)?;
            } else {
                self.letter(byte)?;
            }
            let holds = self.is_version || !self.target.is_empty();
            if holds {
                if self.held.len() >= MOST_HELD {
                    return Err(Hidden);
                }
                self.held.push(byte);
            } else {
                output.append(&mut self.held);
                output.push(byte);
            }
        }
        Ok(())
    }

    /// Ends the body, and adds the rest to `output`.
    pub(crate) fn finish(&mut self, output: &mut Vec<u8>) -> Result<(), Hidden> {
        // A body can end where a line does not, and the end of the connection ends both.
        self.space(b'\n')?;
        output.append(&mut self.held);
        Ok(())
    }

    fn preface(&mut self, byte: u8) -> Result<(), Hidden> {
        let fits = |at: usize| PREFACE.get(at) == Some(&byte);
        // The `P` of `HTTP` can also be the start of another one.
        let is_restart = self.preface == PREFACE.len().saturating_sub(2) && fits(1);
        self.preface = match self.preface {
            at if fits(at) => at.saturating_add(1),
            _ if is_restart => 2,
            _ => usize::from(fits(0)),
        };
        if self.preface == PREFACE.len() {
            return Err(Hidden);
        }
        Ok(())
    }

    fn space(&mut self, byte: u8) -> Result<(), Hidden> {
        if self.is_version {
            return Err(Hidden);
        }
        let ends_line = matches!(byte, b'\r' | b'\n');
        self.first = match self.first {
            First::Method { is_token, get } if !ends_line => First::Target {
                is_token,
                is_get: get == 3,
            },
            First::Method { .. } => First::Past,
            First::Target { is_get, .. } if ends_line => {
                // `GET word` and nothing more is a whole request for some servers.
                if is_get && !self.target.is_empty() {
                    return Err(Hidden);
                }
                First::Past
            }
            // A word that has ended is no URL any more.
            First::Target { is_get: false, .. } if !self.target.is_empty() => First::Past,
            other => other,
        };
        if self.first == First::Past {
            self.target.clear();
        }
        self.is_later_word = !ends_line && (self.is_later_word || self.is_in_word);
        self.is_in_word = false;
        self.start.clear();
        Ok(())
    }

    fn letter(&mut self, byte: u8) -> Result<(), Hidden> {
        let is_new = !self.is_in_word;
        self.is_in_word = true;
        if self.is_version {
            self.is_version = byte.is_ascii_digit() || byte == b'.';
        } else if self.is_later_word && byte.is_ascii_digit() {
            self.is_version = NAMES
                .iter()
                .any(|name| self.start.eq_ignore_ascii_case(name));
        }
        // One more than a name needs, so that a longer word never fits.
        if self.start.len() < 6 {
            self.start.push(byte);
        }
        self.first = match self.first {
            First::Blank => First::Method {
                is_token: is_token_byte(byte),
                get: u8::from(byte == b'G'),
            },
            First::Method { is_token, get } => First::Method {
                is_token: is_token && is_token_byte(byte),
                get: match (get, byte) {
                    (1, b'E') => 2,
                    (2, b'T') => 3,
                    _ => 4,
                },
            },
            // The third word begins.
            First::Target { .. } if is_new && !self.target.is_empty() => First::Past,
            First::Target { is_token, is_get } => {
                self.target.push(byte);
                if is_token && is_clear_start(&self.target) {
                    return Err(Hidden);
                }
                let could_be_url = is_token
                    && self
                        .target
                        .iter()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"+-.:/".contains(byte));
                if is_get || could_be_url {
                    First::Target { is_token, is_get }
                } else {
                    First::Past
                }
            }
            First::Past => First::Past,
        };
        if self.first == First::Past {
            self.target.clear();
        }
        Ok(())
    }
}

/// The length that this head announces, if its body can be sent while it arrives.
///
/// Every server has to read the head the same way: one plain `Content-Length`, and no chunks. The
/// answer is `None` for anything else, also for a request without a body.
pub fn upload_length(head: &[u8]) -> Option<u64> {
    let (_, length) = parse_head(head)?;
    u64::try_from(length).ok()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Hidden, UploadScan, upload_length};
    use crate::reading::has_request_line;

    /// Everything that left, and whether the body was refused.
    fn scan(parts: &[&[u8]]) -> (Vec<u8>, bool) {
        let mut scan = UploadScan::new();
        let mut output = Vec::new();
        for part in parts {
            if scan.feed(part, &mut output) == Err(Hidden) {
                return (output, true);
            }
        }
        let is_refused = scan.finish(&mut output) == Err(Hidden);
        (output, is_refused)
    }

    #[test]
    fn a_request_never_leaves() {
        for (body, left) in [
            (
                &b"x\r\nGET /admin HTTP/1.1\r\n"[..],
                &b"x\r\nGET /admin HTTP/"[..],
            ),
            (b"a b rtsp/1.0", b"a b rtsp/"),
            (b"PRI * HTTP/2x", b"PRI * HTTP/"),
            (b"PPRI * HTTPRI * HTTP/2x", b"PPRI * HTTPRI * HTTP/"),
            (b" \r\nPOST /", b" \r\nPOST "),
            (b"POST http://a", b"POST "),
            (b"GET word", b"GET "),
            (b"GET word \n", b"GET "),
        ] {
            let (output, is_refused) = scan(&[body]);
            assert!(is_refused, "{}", body.escape_ascii());
            assert_eq!(output, left, "{}", body.escape_ascii());
        }
    }

    #[test]
    fn ordinary_bodies_pass() {
        for body in [
            &b""[..],
            b"HTTP/1.1 is a version",
            b"a log of \"GET / HTTP/1.1\" lines",
            b"GET word and more",
            b"key=value&url=http://a.test/",
            b"{\"url\": \"/x\"}",
            b"--boundary\r\nContent-Type: x/y\r\n\r\n/path\r\n",
            b"x shttp/1 http/x http//1",
        ] {
            assert_eq!(scan(&[body]), (body.to_vec(), false));
        }
        let long = "ab".repeat(100_000);
        assert_eq!(scan(&[long.as_bytes()]), (long.clone().into(), false));
        // It could become a URL at any time, so it would have to stay in memory.
        assert!(scan(&[format!("a {long}").as_bytes()]).1);
    }

    #[test]
    fn only_a_plain_length_can_be_streamed() {
        for (rest, expected) in [
            ("Content-Length: 5\r\n\r\n", Some(5)),
            ("Content-Length: 999999999\r\n\r\n", Some(999_999_999)),
            ("Content-Length: 1000000000\r\n\r\n", None),
            ("Content-Length: 0\r\n\r\n", None),
            ("Content-Length: 5\r\n\r\nx", None),
            ("Content-Length: 5\r\nContent-Length: 5\r\n\r\n", None),
            ("Content_Length: 5\r\n\r\n", None),
            ("Transfer-Encoding: chunked\r\n\r\n", None),
            ("\r\n", None),
        ] {
            let head = format!("POST / HTTP/1.1\r\nHost: a.test\r\n{rest}");
            assert_eq!(upload_length(head.as_bytes()), expected, "{rest:?}");
        }
        let connect = b"CONNECT a.test:1 HTTP/1.1\r\nContent-Length: 5\r\n\r\n";
        assert_eq!(upload_length(connect), None);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4000))]

        /// The search in parts and the search in memory agree, wherever the parts are cut.
        #[test]
        fn it_finds_what_the_search_in_memory_finds(
            words in prop::collection::vec(prop::sample::select(vec![
                "GET", "get", "POST", "PRI", "*", " ", " ", " ", "\r\n", "\n", "\r", "\t", "\u{b}",
                "/", "/x", "http", "HTTP", "ice", "RTSP/", "HTTP/", "://", "1", "2", ".1", "1.1",
                "x", "\"", "http://a", "a.b", "P", "{", "\0",
            ]), 0..14),
            cuts in prop::collection::vec(0_usize..60, 0..4),
        ) {
            let body = words.concat().into_bytes();
            let mut cuts: Vec<usize> = cuts.into_iter().map(|cut| cut.min(body.len())).collect();
            cuts.extend([0, body.len()]);
            cuts.sort_unstable();
            let parts: Vec<&[u8]> = cuts.windows(2).map(|cut| &body[cut[0]..cut[1]]).collect();
            let (output, is_refused) = scan(&parts);
            prop_assert_eq!(is_refused, has_request_line(&body));
            prop_assert!(body.starts_with(&output));
            if is_refused {
                prop_assert!(!has_request_line(&output), "{}", output.escape_ascii());
            } else {
                prop_assert_eq!(output, body);
            }
        }

        #[test]
        fn any_bytes_agree(body in prop::collection::vec(any::<u8>(), 0..200)) {
            let (output, is_refused) = scan(&[&body]);
            prop_assert_eq!(is_refused, has_request_line(&body));
            prop_assert_eq!(output == body, !is_refused);
        }
    }
}
