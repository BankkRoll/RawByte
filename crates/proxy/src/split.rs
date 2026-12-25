//! Divides the bytes of an HTTP/1.1 server into heads and bodies without changing them.

use bytes::Bytes;

use crate::{
    Piece,
    http1::{Body, Framing, HeadEnd, Malformed, ResponseHead},
};

/// Follows the answer to one request.
pub(crate) struct Splitter {
    is_head_request: bool,
    limit: usize,
    /// Bytes of a head that is not complete yet.
    pending: Vec<u8>,
    end: HeadEnd,
    /// The final head and where its body ends.
    started: Option<(ResponseHead, Body)>,
    is_damaged: bool,
}

/// A part of an answer.
pub(crate) enum Part {
    /// An interim answer, such as `103 Early Hints`, with its status.
    Interim(u16, Piece),
    /// The final head.
    Head(Piece),
    Body(Piece),
}

impl Splitter {
    pub(crate) fn new(is_head_request: bool, limit: usize) -> Self {
        Self {
            is_head_request,
            limit,
            pending: Vec::new(),
            end: HeadEnd::default(),
            started: None,
            is_damaged: false,
        }
    }

    /// The final head, once it is complete.
    pub(crate) fn head(&self) -> Option<&ResponseHead> {
        self.started.as_ref().map(|(head, _)| head)
    }

    /// Whether the whole answer has arrived. If its end is the end of the connection, this stays
    /// false, and [`Splitter::may_end_here`] is true.
    pub(crate) fn is_done(&self) -> bool {
        self.started
            .as_ref()
            .is_some_and(|(_, body)| body.is_done())
    }

    /// Whether the answer is complete if the connection ends now.
    pub(crate) fn may_end_here(&self) -> bool {
        self.started
            .as_ref()
            .is_some_and(|(_, body)| body.may_end_here())
            && !self.is_damaged
    }

    /// Whether every client finds the end of the answer at the same byte, and may use the
    /// connection again.
    pub(crate) fn keeps_open(&self) -> bool {
        self.is_done() && !self.is_damaged && self.head().is_some_and(ResponseHead::keeps_open)
    }

    /// Takes the next bytes. What follows the end of the answer is left in `bytes`.
    pub(crate) fn feed(&mut self, bytes: &mut Bytes) -> Result<Vec<Part>, Malformed> {
        let mut parts = Vec::new();
        while !bytes.is_empty() {
            if let Some((_, body)) = &mut self.started {
                let used = body.feed(bytes).unwrap_or_else(|_| {
                    // A browser reads a damaged body in its own way, so it gets every byte.
                    *body = Body::new(Framing::UntilClose);
                    self.is_damaged = true;
                    bytes.len()
                });
                if used == 0 {
                    break;
                }
                parts.push(Part::Body(Piece::Body(bytes.split_to(used))));
                continue;
            }
            let before = self.pending.len();
            self.pending.extend_from_slice(bytes);
            let Some(length) = self.end.find(&self.pending, false)? else {
                if self.pending.len() > self.limit {
                    return Err(Malformed::TooLarge);
                }
                bytes.clear();
                break;
            };
            if length > self.limit {
                return Err(Malformed::TooLarge);
            }
            let _ = bytes.split_to(length.saturating_sub(before).min(bytes.len()));
            self.pending.truncate(length);
            let raw = std::mem::take(&mut self.pending);
            self.end = HeadEnd::default();
            let head = ResponseHead::parse(raw, self.is_head_request);
            let piece = Piece::Head(Bytes::copy_from_slice(&head.raw));
            match head.status {
                Some(status) if head.is_interim() => parts.push(Part::Interim(status, piece)),
                _ => {
                    parts.push(Part::Head(piece));
                    let body = Body::new(head.framing);
                    self.started = Some((head, body));
                    if self.is_done() {
                        break;
                    }
                }
            }
        }
        Ok(parts)
    }

    /// Bytes that never became a head, as from a server that speaks HTTP/0.9.
    pub(crate) fn rest(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::arithmetic_side_effects,
        reason = "every number in these tests is small"
    )]

    use bytes::Bytes;
    use proptest::prelude::*;

    use super::{Part, Splitter};
    use crate::Piece;

    fn all(answer: &[u8], sizes: &[usize]) -> (Vec<u8>, Vec<u16>, Splitter, usize) {
        let mut splitter = Splitter::new(false, 1000);
        let (mut output, mut interim) = (Vec::new(), Vec::new());
        let (mut at, mut left) = (0, 0);
        for size in sizes.iter().copied().chain([usize::MAX]) {
            let end = at + size.min(answer.len() - at);
            let mut bytes = Bytes::copy_from_slice(&answer[at..end]);
            at = end;
            for part in splitter.feed(&mut bytes).unwrap() {
                let (Part::Interim(_, piece) | Part::Head(piece) | Part::Body(piece)) = &part;
                match piece {
                    Piece::Head(bytes) | Piece::Body(bytes) => output.extend_from_slice(bytes),
                    _ => panic!("{piece:?}"),
                }
                if let Part::Interim(status, _) = part {
                    interim.push(status);
                }
            }
            left += bytes.len();
        }
        (output, interim, splitter, left)
    }

    const ANSWER: &[u8] = b"HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;x=y\r\nabc\r\n0\r\nT: 1\r\n\r\n";

    proptest! {
        #[test]
        fn the_division_of_the_network_does_not_matter(sizes in prop::collection::vec(0_usize..30, 0..20)) {
            let followed = [ANSWER, b"HTTP/1.1 200 X"].concat();
            let (output, interim, splitter, left) = all(&followed, &sizes);
            prop_assert_eq!(output, ANSWER);
            prop_assert_eq!(interim, [103]);
            prop_assert!(splitter.keeps_open());
            prop_assert_eq!(left, 14);
        }

        #[test]
        fn no_byte_of_a_server_is_lost(answer in prop::collection::vec(any::<u8>(), 0..300)) {
            let mut splitter = Splitter::new(false, 1000);
            let mut bytes = Bytes::from(answer.clone());
            let mut output = Vec::new();
            for part in splitter.feed(&mut bytes).unwrap() {
                let (Part::Interim(_, piece) | Part::Head(piece) | Part::Body(piece)) = part;
                if let Piece::Head(bytes) | Piece::Body(bytes) = piece {
                    output.extend_from_slice(&bytes);
                }
            }
            output.extend(splitter.rest());
            output.extend_from_slice(&bytes);
            prop_assert_eq!(output, answer);
        }
    }

    #[test]
    fn unclear_answers_close_the_connection() {
        for (answer, is_done, may_end) in [
            (&b"HTTP/1.1 200 OK\r\n\r\nrest"[..], false, true),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nrest",
                false,
                false,
            ),
            (
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nabc",
                false,
                false,
            ),
            (b"HTTP/1.1 200 OK\nContent-Length: 2\n\nok", true, true),
        ] {
            let (output, _, splitter, _) = all(answer, &[]);
            assert_eq!(output, answer);
            assert!(!splitter.keeps_open());
            assert_eq!(splitter.is_done(), is_done);
            assert_eq!(splitter.may_end_here(), may_end);
        }
    }
}
