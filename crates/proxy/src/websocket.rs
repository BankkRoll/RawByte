//! `WebSocket` frames and their compression, without input or output.

use flate2::{Decompress, FlushDecompress, Status};

/// The last bytes of a compressed message, which are left out on the wire.
const TAIL: [u8; 4] = [0, 0, 0xff, 0xff];

/// The first bytes of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameHead {
    pub(crate) is_final: bool,
    /// The three reserved bits. The highest one marks compression.
    pub(crate) reserved: u8,
    pub(crate) opcode: u8,
    pub(crate) mask: Option<[u8; 4]>,
    pub(crate) length: u64,
    /// Bytes of this head.
    pub(crate) size: usize,
}

impl FrameHead {
    /// Reads a head. `None` means that more has to arrive.
    pub(crate) fn read(bytes: &[u8]) -> Option<Self> {
        let (&[first, second], rest) = bytes.split_first_chunk::<2>()?;
        let (length, rest, extra) = match second & 0x7f {
            126 => {
                let (length, rest) = rest.split_first_chunk::<2>()?;
                (u64::from(u16::from_be_bytes(*length)), rest, 2_usize)
            }
            127 => {
                let (length, rest) = rest.split_first_chunk::<8>()?;
                (u64::from_be_bytes(*length), rest, 8)
            }
            short => (u64::from(short), rest, 0),
        };
        let is_masked = second & 0x80 != 0;
        let mask = if is_masked {
            Some(*rest.first_chunk::<4>()?)
        } else {
            None
        };
        let size = extra.saturating_add(if is_masked { 6 } else { 2 });
        Some(Self {
            is_final: first & 0x80 != 0,
            reserved: first >> 4 & 7,
            opcode: first & 0x0f,
            mask,
            length,
            size,
        })
    }

    pub(crate) const fn is_control(&self) -> bool {
        self.opcode >= 8
    }

    pub(crate) const fn is_compressed(&self) -> bool {
        self.reserved & 4 != 0
    }

    /// Whether the protocol does not allow this frame.
    pub(crate) const fn is_odd(&self, from_browser: bool) -> bool {
        self.reserved & 3 != 0
            || matches!(self.opcode, 3..=7 | 11..=15)
            || self.mask.is_some() != from_browser
            || (self.is_control() && (!self.is_final || self.length > 125 || self.reserved != 0))
    }
}

/// Applies a mask to a part of a payload that starts at `offset`. Twice gives the original.
pub(crate) fn mask(bytes: &mut [u8], key: [u8; 4], offset: u64) {
    let start = usize::try_from(offset % 4).unwrap_or_default();
    for (byte, key) in bytes.iter_mut().zip(key.iter().cycle().skip(start)) {
        *byte ^= key;
    }
}

/// Writes one uncompressed frame that is a whole message.
pub(crate) fn frame(opcode: u8, payload: &[u8], key: Option<[u8; 4]>) -> Vec<u8> {
    let flag = if key.is_some() { 0x80 } else { 0 };
    let mut output = vec![0x80 | opcode];
    match (u8::try_from(payload.len()), u16::try_from(payload.len())) {
        (Ok(short @ 0..=125), _) => output.push(flag | short),
        (_, Ok(length)) => {
            output.push(flag | 0x7e);
            output.extend(length.to_be_bytes());
        }
        _ => {
            output.push(flag | 0x7f);
            let length = u64::try_from(payload.len()).unwrap_or(u64::MAX);
            output.extend(length.to_be_bytes());
        }
    }
    let Some(key) = key else {
        output.extend_from_slice(payload);
        return output;
    };
    output.extend(key);
    let start = output.len();
    output.extend_from_slice(payload);
    if let Some(payload) = output.get_mut(start..) {
        mask(payload, key, 0);
    }
    output
}

/// Whether each side keeps its compression state from one message to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Compression {
    pub(crate) browser_keeps_state: bool,
    pub(crate) server_keeps_state: bool,
}

impl Compression {
    /// Reads what the server agreed to. `None` if there is no compression, or an unknown one.
    pub(crate) fn agreed<'a>(mut values: impl Iterator<Item = &'a [u8]>) -> Option<Self> {
        let (value, None) = (str::from_utf8(values.next()?).ok()?, values.next()) else {
            return None;
        };
        let mut parts = value.split(';').map(str::trim);
        if value.contains(',') || !parts.next()?.eq_ignore_ascii_case("permessage-deflate") {
            return None;
        }
        let mut found = Self {
            browser_keeps_state: true,
            server_keeps_state: true,
        };
        for part in parts {
            let name = part.split('=').next().unwrap_or_default().trim();
            match name.to_ascii_lowercase().as_str() {
                "client_no_context_takeover" => found.browser_keeps_state = false,
                "server_no_context_takeover" => found.server_keeps_state = false,
                "client_max_window_bits" | "server_max_window_bits" => {}
                _ => return None,
            }
        }
        Some(found)
    }
}

/// Decompresses the messages of one direction.
///
/// SECURITY: a small message can become a thousand times larger. All of it is decompressed, since
/// later messages refer to it, but only the start is kept.
pub(crate) struct Inflater {
    /// `None` after damage, because nothing later can be read either.
    state: Option<Decompress>,
    keeps_state: bool,
}

impl Inflater {
    pub(crate) fn new(keeps_state: bool) -> Self {
        Self {
            state: Some(Decompress::new(false)),
            keeps_state,
        }
    }

    pub(crate) const fn keeps_state(&self) -> bool {
        self.keeps_state
    }

    /// Adds a part of a message and gives its content in pieces to `keep`.
    pub(crate) fn feed(&mut self, mut input: &[u8], mut keep: impl FnMut(&[u8])) {
        let mut buffer = [0; 16 * 1024];
        while let Some(state) = &mut self.state {
            let (read, written) = (state.total_in(), state.total_out());
            let status = state.decompress(input, &mut buffer, FlushDecompress::Sync);
            let used = usize::try_from(state.total_in().saturating_sub(read)).unwrap_or(0);
            let got = usize::try_from(state.total_out().saturating_sub(written)).unwrap_or(0);
            keep(buffer.get(..got).unwrap_or_default());
            input = input.get(used..).unwrap_or_default();
            match status {
                Ok(Status::Ok) if got == buffer.len() || (!input.is_empty() && used > 0) => {}
                Ok(Status::Ok | Status::BufError) if input.is_empty() => return,
                // An end marker inside a message is legal, and new blocks follow it.
                Ok(Status::StreamEnd) if self.keeps_state || input.is_empty() => {
                    state.reset(false);
                    if input.is_empty() {
                        return;
                    }
                }
                _ => self.state = None,
            }
        }
    }

    /// Ends a message. Returns whether its content is right.
    pub(crate) fn end(&mut self, keep: impl FnMut(&[u8])) -> bool {
        self.feed(&TAIL, keep);
        if !self.keeps_state
            && let Some(state) = &mut self.state
        {
            state.reset(false);
        }
        self.state.is_some()
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::arithmetic_side_effects,
        reason = "every number in these tests is small"
    )]

    use flate2::{Compress, Compression as Level, FlushCompress};
    use proptest::prelude::*;

    use super::{Compression, FrameHead, Inflater, frame, mask};

    #[test]
    fn heads_are_read_as_the_protocol_defines() {
        assert_eq!(FrameHead::read(&[0x81]), None);
        assert_eq!(FrameHead::read(&[0x81, 0x85, 1, 2, 3]), None);
        assert_eq!(FrameHead::read(&[0x81, 126, 1]), None);
        let head = FrameHead::read(&[0xc1, 0xfe, 1, 0, 9, 8, 7, 6, 5]).unwrap();
        assert_eq!(
            head,
            FrameHead {
                is_final: true,
                reserved: 4,
                opcode: 1,
                mask: Some([9, 8, 7, 6]),
                length: 256,
                size: 8,
            }
        );
        assert!(head.is_compressed());
        assert!(!head.is_odd(true));
        assert!(head.is_odd(false));
        for odd in [[0x91, 0], [0x83, 0], [0x09, 0], [0x89, 126]] {
            let bytes = [&odd[..], &[0, 200]].concat();
            assert!(FrameHead::read(&bytes).unwrap().is_odd(false), "{odd:?}");
        }
    }

    #[test]
    fn only_a_known_agreement_is_decoded() {
        let agreed = |values: &[&'static str]| {
            Compression::agreed(values.iter().map(|value| value.as_bytes()))
                .map(|found| (found.browser_keeps_state, found.server_keeps_state))
        };
        assert_eq!(agreed(&["permessage-deflate"]), Some((true, true)));
        assert_eq!(
            agreed(&["Permessage-Deflate; client_no_context_takeover; server_max_window_bits=10"]),
            Some((false, true))
        );
        assert_eq!(
            agreed(&["permessage-deflate; server_no_context_takeover"]),
            Some((true, false))
        );
        for unknown in [
            &[][..],
            &["x-other"],
            &["permessage-deflate; new"],
            &["permessage-deflate, x"],
            &["permessage-deflate", "x"],
        ] {
            assert_eq!(agreed(unknown), None, "{unknown:?}");
        }
    }

    fn compress(state: &mut Compress, message: &[u8]) -> Vec<u8> {
        let mut output = Vec::with_capacity(message.len() + 1000);
        state
            .compress_vec(message, &mut output, FlushCompress::Sync)
            .unwrap();
        output.truncate(output.len() - 4);
        output
    }

    fn read(inflater: &mut Inflater, message: &[u8], part: usize) -> Option<Vec<u8>> {
        let mut content = Vec::new();
        for part in message.chunks(part) {
            inflater.feed(part, |bytes| content.extend_from_slice(bytes));
        }
        inflater
            .end(|bytes| content.extend_from_slice(bytes))
            .then_some(content)
    }

    #[test]
    fn a_large_expansion_goes_through_a_small_buffer() {
        let message = vec![b'a'; 20_000_000];
        let packed = compress(&mut Compress::new(Level::best(), false), &message);
        assert!(packed.len() < 40_000);
        let mut inflater = Inflater::new(true);
        let (mut length, mut largest) = (0, 0);
        let mut keep = |bytes: &[u8]| {
            length += bytes.len();
            largest = largest.max(bytes.len());
        };
        inflater.feed(&packed, &mut keep);
        assert!(inflater.end(&mut keep));
        assert_eq!(length, message.len());
        assert!(largest <= 16 * 1024);
    }

    proptest! {
        #[test]
        fn messages_survive_compression(
            messages in prop::collection::vec(prop::collection::vec(0_u8..4, 0..40_000), 1..5),
            part in 1_usize..5000,
            keeps_state: bool,
        ) {
            let mut state = Compress::new(Level::fast(), false);
            let mut inflater = Inflater::new(keeps_state);
            for message in messages {
                let packed = compress(&mut state, &message);
                if !keeps_state {
                    state.reset();
                }
                prop_assert_eq!(read(&mut inflater, &packed, part), Some(message));
            }
        }

        #[test]
        fn damage_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..500)) {
            let _ = read(&mut Inflater::new(true), &bytes, 7);
            let _ = FrameHead::read(&bytes);
        }

        #[test]
        fn frames_can_be_read_again(payload in prop::collection::vec(any::<u8>(), 0..70_000), key: Option<[u8; 4]>) {
            let bytes = frame(2, &payload, key);
            let head = FrameHead::read(&bytes).unwrap();
            prop_assert_eq!((head.opcode, head.mask, head.is_final), (2, key, true));
            prop_assert_eq!(usize::try_from(head.length).unwrap(), payload.len());
            let mut content = bytes[head.size..].to_vec();
            if let Some(key) = key {
                let (first, second) = content.split_at_mut(payload.len() / 3);
                mask(first, key, 0);
                mask(second, key, first.len() as u64);
            }
            prop_assert_eq!(content, payload);
        }
    }
}
