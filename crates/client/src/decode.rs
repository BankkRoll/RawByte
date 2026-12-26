//! Unpacks compressed bodies for display and search. The raw bytes are always kept as they are.

use std::{
    cell::Cell,
    io::{self, BufRead, BufReader, ErrorKind, Read},
    rc::Rc,
};

use flate2::{Decompress, FlushDecompress, Status};
use ruzstd::decoding::{FrameDecoder, StreamingDecoder};

use thiserror::Error;

use crate::Response;

/// Most compression layers on one body.
const MOST_LAYERS: usize = 4;

/// Largest window that a zstd body may ask for, which is memory used before the first output.
const MOST_WINDOW: u64 = 8 * 1024 * 1024;

/// Why a body stays packed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum DecodeError {
    /// The coding is unknown.
    #[error("the body uses an unknown compression")]
    Unknown,
    /// More layers than any real server uses.
    #[error("the body is compressed too many times")]
    TooManyLayers,
}

/// How unpacking ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeEnd {
    /// All of it.
    Complete,
    /// The output reached the limit. This may be a decompression bomb.
    Limit,
    /// The data is damaged or incomplete.
    Damaged,
}

/// An unpacked body, as far as it could be unpacked. It comes from the target.
#[derive(Clone, PartialEq, Eq)]
pub struct Decoded {
    /// Unpacked bytes.
    pub bytes: Vec<u8>,
    /// How it ended.
    pub end: DecodeEnd,
}

impl std::fmt::Debug for Decoded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Decoded({} bytes, {:?})", self.bytes.len(), self.end)
    }
}

/// Unpacks the body of a response according to its `Content-Encoding`, up to `limit` bytes.
///
/// # Errors
///
/// Returns an error if a coding is unknown. Damaged data is not an error: what could be read is
/// returned.
pub fn decode(response: &Response, body: &[u8], limit: usize) -> Result<Decoded, DecodeError> {
    unpack(&codings(response.values("content-encoding")), body, limit)
}

/// The compression layers that these header values name, in the order in which they were applied.
pub(crate) fn codings<'a>(values: impl Iterator<Item = &'a [u8]>) -> Vec<Vec<u8>> {
    let mut codings = Vec::new();
    for value in values {
        for coding in value.split(|&byte| byte == b',') {
            let coding = coding.trim_ascii().to_ascii_lowercase();
            if !coding.is_empty() && coding != b"identity" {
                codings.push(coding);
            }
        }
    }
    codings
}

/// Removes the layers, up to `limit` bytes of output.
pub(crate) fn unpack(
    codings: &[Vec<u8>],
    body: &[u8],
    limit: usize,
) -> Result<Decoded, DecodeError> {
    if codings.len() > MOST_LAYERS {
        return Err(DecodeError::TooManyLayers);
    }
    if body.is_empty() || codings.is_empty() {
        let bytes = body.get(..limit.min(body.len())).unwrap_or_default();
        let end = if bytes.len() < body.len() {
            DecodeEnd::Limit
        } else {
            DecodeEnd::Complete
        };
        return Ok(Decoded {
            bytes: bytes.to_vec(),
            end,
        });
    }
    let is_over = Rc::new(Cell::new(false));
    let mut reader: Box<dyn Read + '_> = Box::new(body);
    for coding in codings.iter().rev() {
        // SECURITY: each layer may produce only this much, not just the last one, because a small
        // result can come from a huge middle layer.
        let input = Limited {
            reader,
            left: limit.saturating_mul(2).max(64 * 1024),
            is_over: Rc::clone(&is_over),
        };
        reader = match coding.as_slice() {
            b"gzip" | b"x-gzip" => Box::new(flate2::read::MultiGzDecoder::new(input)),
            b"deflate" => Box::new(Deflate {
                input: BufReader::new(input),
                state: None,
            }),
            b"br" => Box::new(brotli_decompressor::Decompressor::new(input, 4096)),
            b"zstd" => Box::new(Zstd::Between(Some(Box::new(BufReader::new(input))))),
            _ => return Err(DecodeError::Unknown),
        };
    }
    let mut bytes = Vec::new();
    let mut part = [0; 8192];
    let end = loop {
        match reader.read(&mut part) {
            // Some decoders turn an error of the layer below into one of their own.
            _ if is_over.get() => break DecodeEnd::Limit,
            Ok(0) => break DecodeEnd::Complete,
            Ok(count) => {
                let room = limit.saturating_sub(bytes.len());
                bytes.extend_from_slice(part.get(..count.min(room)).unwrap_or_default());
                if count > room {
                    break DecodeEnd::Limit;
                }
            }
            Err(_) => break DecodeEnd::Damaged,
        }
    };
    Ok(Decoded { bytes, end })
}

/// Fails once a layer has read more than its share.
struct Limited<R> {
    reader: R,
    left: usize,
    is_over: Rc<Cell<bool>>,
}

impl<R: Read> Read for Limited<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(buffer)?;
        let Some(left) = self.left.checked_sub(count) else {
            self.is_over.set(true);
            return Err(ErrorKind::FileTooLarge.into());
        };
        self.left = left;
        Ok(count)
    }
}

/// The coding `deflate`, which servers send with and without the zlib header.
///
/// The readers of `flate2` report a cut stream as complete, so this drives the decoder itself.
struct Deflate<R> {
    input: BufReader<R>,
    state: Option<Decompress>,
}

impl<R: Read> Read for Deflate<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            let input = self.input.fill_buf()?;
            let state = self.state.get_or_insert_with(|| {
                // The low half of the first byte is always 8 with a zlib header. Raw data would
                // have to start with a stored block whose padding is not zero.
                Decompress::new(input.first().is_some_and(|byte| byte & 0x0f == 8))
            });
            let is_end = input.is_empty();
            let (taken, given) = (state.total_in(), state.total_out());
            let status = state
                .decompress(input, buffer, FlushDecompress::None)
                .map_err(|_| ErrorKind::InvalidData)?;
            let taken = usize::try_from(state.total_in().saturating_sub(taken)).unwrap_or(0);
            let given = usize::try_from(state.total_out().saturating_sub(given)).unwrap_or(0);
            self.input.consume(taken);
            if given > 0 || status == Status::StreamEnd {
                return Ok(given);
            }
            if is_end || taken == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
        }
    }
}

/// The coding `zstd`, which may consist of several frames.
enum Zstd<'a> {
    Between(Option<Box<dyn BufRead + 'a>>),
    Inside(Box<StreamingDecoder<Box<dyn BufRead + 'a>, FrameDecoder>>),
}

impl Read for Zstd<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            match std::mem::replace(self, Self::Between(None)) {
                Self::Between(None) => return Err(ErrorKind::InvalidData.into()),
                Self::Between(Some(mut input)) => {
                    if input.fill_buf()?.is_empty() {
                        *self = Self::Between(Some(input));
                        return Ok(0);
                    }
                    let decoder = StreamingDecoder::new_with_max_window_size(input, MOST_WINDOW)
                        .map_err(|_| ErrorKind::InvalidData)?;
                    *self = Self::Inside(Box::new(decoder));
                }
                Self::Inside(mut decoder) => {
                    let count = decoder.read(buffer)?;
                    if count > 0 {
                        *self = Self::Inside(decoder);
                        return Ok(count);
                    }
                    *self = Self::Between(Some(decoder.into_inner()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write};
    use proptest::prelude::*;

    use super::{DecodeEnd, DecodeError, decode};
    use crate::{Field, Response};

    /// "rawbyte rawbyte rawbyte" from the reference encoder of Brotli.
    const BROTLI: &[u8] = &[
        27, 22, 0, 248, 141, 84, 181, 191, 6, 9, 147, 187, 211, 98, 101, 116, 121, 66, 159, 112,
        64, 57, 39,
    ];

    fn response(coding: &str) -> Response {
        let mut response = Response::new();
        response.headers = vec![Field::new("Content-Encoding", coding)];
        response
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = write::GzEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn zstd(bytes: &[u8]) -> Vec<u8> {
        ruzstd::encoding::compress_to_vec(bytes, ruzstd::encoding::CompressionLevel::Fastest)
    }

    fn samples(text: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
        let mut zlib = write::ZlibEncoder::new(Vec::new(), Compression::fast());
        zlib.write_all(text).unwrap();
        let mut raw = write::DeflateEncoder::new(Vec::new(), Compression::fast());
        raw.write_all(text).unwrap();
        vec![
            ("GZIP", gzip(text)),
            ("deflate", zlib.finish().unwrap()),
            ("deflate", raw.finish().unwrap()),
            ("zstd", zstd(text)),
            ("gzip, identity, zstd", zstd(&gzip(text))),
        ]
    }

    #[test]
    fn every_coding_is_unpacked_and_a_cut_one_is_noticed() {
        let text = b"rawbyte rawbyte rawbyte";
        let mut all = samples(text);
        all.push(("br", BROTLI.to_vec()));
        for (coding, packed) in all {
            let whole = decode(&response(coding), &packed, 1000).unwrap();
            assert_eq!(whole.bytes, text, "{coding}");
            assert_eq!(whole.end, DecodeEnd::Complete, "{coding}");
            let cut = &packed[..packed.len() - 5];
            let cut = decode(&response(coding), cut, 1000).unwrap();
            assert_eq!(cut.end, DecodeEnd::Damaged, "{coding}");
        }
        let two = [zstd(b"a"), zstd(b"b")].concat();
        assert_eq!(decode(&response("zstd"), &two, 9).unwrap().bytes, b"ab");
        let plain = decode(&Response::new(), b"plain", 3).unwrap();
        assert_eq!(
            (plain.bytes, plain.end),
            (b"pla".to_vec(), DecodeEnd::Limit)
        );
        assert_eq!(
            decode(&response("gzip"), b"", 3).unwrap().end,
            DecodeEnd::Complete
        );
    }

    #[test]
    fn a_bomb_stops_at_the_limit() {
        let zeros = vec![0; 20_000_000];
        for (coding, packed) in samples(&zeros) {
            let part = decode(&response(coding), &packed, 1000).unwrap();
            assert_eq!(
                (part.bytes.len(), part.end),
                (1000, DecodeEnd::Limit),
                "{coding}"
            );
        }
        // The outer layer is a bomb whose content is not even valid.
        let hidden = decode(&response("gzip, gzip"), &gzip(&gzip(&zeros)), 1000).unwrap();
        assert_eq!(hidden.end, DecodeEnd::Limit);
        let empty_members = gzip(&gzip(b"").repeat(1_000_000));
        let hidden = decode(&response("gzip, gzip"), &empty_members, 1000).unwrap();
        assert_eq!((hidden.bytes.len(), hidden.end), (0, DecodeEnd::Limit));
    }

    #[test]
    fn a_large_zstd_window_is_refused_before_it_is_allocated() {
        // One raw block with an `a`, in a frame that asks for a window of 2 to this power.
        let frame = |power: u8| {
            let window = (power - 10) << 3;
            [&[0x28, 0xb5, 0x2f, 0xfd, 0, window][..], &[9, 0, 0, b'a']].concat()
        };
        let fine = decode(&response("zstd"), &frame(23), 9).unwrap();
        assert_eq!((fine.bytes, fine.end), (b"a".to_vec(), DecodeEnd::Complete));
        let large = decode(&response("zstd"), &frame(24), 9).unwrap();
        assert_eq!(large.end, DecodeEnd::Damaged);
    }

    #[test]
    fn unknown_and_endless_codings_are_refused() {
        let error = |coding: &str| decode(&response(coding), b"x", 9).unwrap_err();
        assert_eq!(error("compress"), DecodeError::Unknown);
        assert_eq!(
            error("gzip,gzip,gzip,gzip,gzip"),
            DecodeError::TooManyLayers
        );
    }

    proptest! {
        #[test]
        fn damaged_data_never_panics(
            coding in "gzip|deflate|br|zstd|br, zstd",
            mut bytes in proptest::collection::vec(any::<u8>(), 0..400),
            has_magic in any::<bool>(),
        ) {
            if has_magic {
                bytes.splice(..0, [0x28, 0xb5, 0x2f, 0xfd]);
            }
            let decoded = decode(&response(&coding), &bytes, 5000).unwrap();
            prop_assert!(decoded.bytes.len() <= 5000);
        }
    }
}
