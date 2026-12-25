//! Removes transfer and content encodings, so that search sees what the application sent.
//!
//! The result is only a view. It is rebuilt from the exact bytes and never stored in their place.

use std::io::{self, BufRead, BufReader, Read};

use brotli_decompressor::{BrotliDecompressStream, BrotliResult, BrotliState, StandardAlloc};

use crate::message::Head;

/// Most encodings accepted on one body. Real servers use one.
const MAX_LAYERS: usize = 4;

/// Longest line in chunked framing, which only holds a size and rarely an extension.
const MAX_CHUNK_LINE: usize = 4096;

/// Bytes a browser would work with, as far as they could be decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// The decoded bytes, up to the limit.
    pub bytes: Vec<u8>,
    /// Whether the end was reached without an error.
    pub is_whole: bool,
}

/// Decodes a body as its head describes.
///
/// Only `limit` bytes are produced, so a compression bomb costs no more than a normal body. When
/// the encoding is unknown, or nothing can be decoded, the raw bytes are returned.
pub(crate) fn decode<'a>(
    head: Head<'_>,
    open: &dyn Fn() -> crate::error::Result<Box<dyn Read + 'a>>,
    limit: u64,
) -> crate::error::Result<Decoded> {
    let layers = layers(head);
    if let Some(layers) = layers.filter(|layers| !layers.is_empty()) {
        let mut reader = open()?;
        for layer in layers {
            reader = match layer {
                Layer::Chunked => Box::new(Chunked::new(reader)),
                Layer::Gzip => Box::new(flate2::read::MultiGzDecoder::new(reader)),
                Layer::Deflate => Box::new(Deflate::Unknown(Some(reader))),
                Layer::Brotli => Box::new(Brotli::new(reader)),
                Layer::Zstd => {
                    let mut decoder = zstd::stream::read::Decoder::new(reader)
                        .map_err(crate::error::StoreError::io("decode", "body"))?;
                    // The web allows windows up to 8 MiB.
                    decoder
                        .window_log_max(23)
                        .map_err(crate::error::StoreError::io("decode", "body"))?;
                    Box::new(decoder)
                }
            };
        }
        let decoded = read_up_to(reader, limit);
        if decoded.is_whole || !decoded.bytes.is_empty() {
            return Ok(decoded);
        }
    }
    Ok(read_up_to(open()?, limit))
}

fn read_up_to(mut reader: impl Read, limit: u64) -> Decoded {
    let mut bytes = Vec::new();
    let read = (&mut reader).take(limit).read_to_end(&mut bytes);
    // `read_to_end` keeps what arrived before an error, which is what a browser shows too.
    let is_whole = read.is_ok() && matches!(reader.read(&mut [0]), Ok(0));
    Decoded { bytes, is_whole }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    Chunked,
    Gzip,
    Deflate,
    Brotli,
    Zstd,
}

/// Encodings to remove, outermost first, or `None` when one is unknown.
fn layers(head: Head<'_>) -> Option<Vec<Layer>> {
    let mut layers = Vec::new();
    for name in ["content-encoding", "transfer-encoding"] {
        for header in head.headers() {
            if !header
                .name
                .trim_ascii()
                .eq_ignore_ascii_case(name.as_bytes())
            {
                continue;
            }
            for coding in header.value.split(|&byte| byte == b',') {
                layers.push(match coding.trim_ascii().to_ascii_lowercase().as_slice() {
                    b"" | b"identity" => continue,
                    b"chunked" => Layer::Chunked,
                    b"gzip" | b"x-gzip" => Layer::Gzip,
                    b"deflate" => Layer::Deflate,
                    b"br" => Layer::Brotli,
                    b"zstd" => Layer::Zstd,
                    _ => return None,
                });
            }
        }
    }
    layers.reverse();
    (layers.len() <= MAX_LAYERS).then_some(layers)
}

/// `deflate` means zlib, but some servers send the bare format. The first byte tells them apart.
enum Deflate<R: Read> {
    Unknown(Option<R>),
    Zlib(flate2::read::ZlibDecoder<Prefixed<R>>),
    Bare(flate2::read::DeflateDecoder<Prefixed<R>>),
}

type Prefixed<R> = io::Chain<io::Cursor<Vec<u8>>, R>;

impl<R: Read> Read for Deflate<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Self::Unknown(reader) = self {
            let mut reader = reader.take().ok_or(io::ErrorKind::UnexpectedEof)?;
            let mut first = Vec::new();
            (&mut reader).take(1).read_to_end(&mut first)?;
            let is_zlib = first.first().is_some_and(|byte| byte & 0x0f == 8);
            let whole = io::Cursor::new(first).chain(reader);
            *self = if is_zlib {
                Self::Zlib(flate2::read::ZlibDecoder::new(whole))
            } else {
                Self::Bare(flate2::read::DeflateDecoder::new(whole))
            };
        }
        match self {
            Self::Zlib(decoder) => decoder.read(buffer),
            Self::Bare(decoder) => decoder.read(buffer),
            Self::Unknown(_) => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

/// Input and output buffer of the brotli decoder.
const BROTLI_BUFFER: usize = 16 * 1024;

/// Decodes brotli with the window limit of the web, which is 16 MiB.
///
/// SECURITY: the reader that the library offers also accepts its "large window" form, where a few
/// bytes can ask for a gigabyte of memory. No browser accepts that form.
struct Brotli<R> {
    reader: R,
    state: Box<BrotliState<StandardAlloc, StandardAlloc, StandardAlloc>>,
    input: Vec<u8>,
    used: usize,
    is_done: bool,
}

impl<R: Read> Brotli<R> {
    fn new(reader: R) -> Self {
        Self {
            reader,
            state: Box::new(BrotliState::new_strict(
                StandardAlloc::default(),
                StandardAlloc::default(),
                StandardAlloc::default(),
            )),
            input: Vec::new(),
            used: 0,
            is_done: false,
        }
    }

    fn refill(&mut self) -> io::Result<()> {
        let size = u64::try_from(BROTLI_BUFFER).unwrap_or(u64::MAX);
        self.input.clear();
        self.used = 0;
        (&mut self.reader).take(size).read_to_end(&mut self.input)?;
        if self.input.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }
}

impl<R: Read> Read for Brotli<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut written = 0;
        while !self.is_done && written == 0 && !buffer.is_empty() {
            let mut waiting = self.input.len().saturating_sub(self.used);
            let mut room = buffer.len();
            let mut total = 0;
            match BrotliDecompressStream(
                &mut waiting,
                &mut self.used,
                &self.input,
                &mut room,
                &mut written,
                buffer,
                &mut total,
                &mut self.state,
            ) {
                BrotliResult::ResultSuccess => self.is_done = true,
                BrotliResult::NeedsMoreInput if written == 0 => self.refill()?,
                BrotliResult::NeedsMoreInput | BrotliResult::NeedsMoreOutput => {}
                BrotliResult::ResultFailure => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
        Ok(written)
    }
}

/// Removes chunked framing. Trailers are not part of the body and are ignored.
struct Chunked<R> {
    reader: BufReader<R>,
    left: u64,
    state: ChunkState,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChunkState {
    Size,
    Content,
    End,
}

impl<R: Read> Chunked<R> {
    fn new(reader: R) -> Self {
        Self {
            reader: BufReader::new(reader),
            left: 0,
            state: ChunkState::Size,
        }
    }

    fn line(&mut self) -> io::Result<Vec<u8>> {
        let mut line = Vec::new();
        let limit = u64::try_from(MAX_CHUNK_LINE).unwrap_or(u64::MAX);
        (&mut self.reader)
            .take(limit)
            .read_until(b'\n', &mut line)?;
        if line.last() == Some(&b'\n') {
            Ok(line)
        } else {
            Err(io::ErrorKind::InvalidData.into())
        }
    }

    fn next_size(&mut self) -> io::Result<u64> {
        let line = self.line()?;
        let digits = line
            .split(|&byte| byte == b';')
            .next()
            .unwrap_or_default()
            .trim_ascii();
        let is_hex = !digits.is_empty() && digits.iter().all(u8::is_ascii_hexdigit);
        std::str::from_utf8(digits)
            .ok()
            .filter(|_| is_hex)
            .and_then(|digits| u64::from_str_radix(digits, 16).ok())
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }
}

impl<R: Read> Read for Chunked<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() || self.state == ChunkState::End {
            return Ok(0);
        }
        if self.state == ChunkState::Size {
            self.left = self.next_size()?;
            self.state = if self.left == 0 {
                ChunkState::End
            } else {
                ChunkState::Content
            };
            if self.left == 0 {
                return Ok(0);
            }
        }
        let count = (&mut self.reader).take(self.left).read(buffer)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left = self
            .left
            .saturating_sub(u64::try_from(count).unwrap_or(u64::MAX));
        if self.left == 0 {
            self.line()?;
            self.state = ChunkState::Size;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use proptest::prelude::*;

    use super::{Decoded, decode};
    use crate::message::Head;

    const TEXT: &[u8] = b"hello hello hello hello, this is the body";

    fn run(head: &str, body: &[u8], limit: u64) -> Decoded {
        decode(
            Head::new(head.as_bytes()),
            &|| Ok(Box::new(std::io::Cursor::new(body.to_vec()))),
            limit,
        )
        .unwrap()
    }

    fn gzip(content: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(content).unwrap();
        encoder.finish().unwrap()
    }

    fn chunked(content: &[u8]) -> Vec<u8> {
        let mut framed = Vec::new();
        for part in content.chunks(7) {
            write!(framed, "{:X};ext=1\r\n", part.len()).unwrap();
            framed.extend(part);
            framed.extend(b"\r\n");
        }
        framed.extend(b"0\r\nTrailer: x\r\n\r\n");
        framed
    }

    #[test]
    fn removes_known_encodings() {
        let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        zlib.write_all(TEXT).unwrap();
        let zlib = zlib.finish().unwrap();
        let mut bare = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        bare.write_all(TEXT).unwrap();
        let bare = bare.finish().unwrap();
        let zstd = zstd::encode_all(TEXT, 1).unwrap();
        // An uncompressed brotli block: window bits, then a stored length, then the content.
        let brotli = [&[0x0b, 0x02, 0x80][..], b"hello", &[0x03]].concat();
        for (encoding, body, expected) in [
            ("Content-Encoding: gzip", gzip(TEXT), TEXT),
            ("content-encoding: X-GZIP", gzip(TEXT), TEXT),
            ("Content-Encoding: deflate", zlib, TEXT),
            ("Content-Encoding: deflate", bare, TEXT),
            ("Content-Encoding: zstd", zstd, TEXT),
            ("Content-Encoding: br", brotli, b"hello"),
            ("Transfer-Encoding: chunked", chunked(TEXT), TEXT),
            (
                "Transfer-Encoding: chunked\r\nContent-Encoding: gzip, gzip",
                chunked(&gzip(&gzip(TEXT))),
                TEXT,
            ),
            ("Content-Encoding: identity", TEXT.to_vec(), TEXT),
        ] {
            let head = format!("HTTP/1.1 200 OK\r\n{encoding}\r\n\r\n");
            let decoded = run(&head, &body, 1000);
            assert!(decoded.is_whole, "{encoding}");
            assert_eq!(decoded.bytes, expected, "{encoding}");
        }
    }

    #[test]
    fn wrong_labels_fall_back_to_the_raw_bytes() {
        for encoding in ["gzip", "br", "zstd", "deflate", "unknown", "gzip, unknown"] {
            let head = format!("HTTP/1.1 200 OK\r\nContent-Encoding: {encoding}\r\n\r\n");
            assert_eq!(run(&head, TEXT, 1000).bytes, TEXT, "{encoding}");
        }
        let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        for body in [&b"zz\r\nabc"[..], b"", b"5", b"+5\r\nhello\r\n0\r\n\r\n"] {
            assert_eq!(run(head, body, 1000).bytes, body);
        }
    }

    #[test]
    fn a_broken_end_keeps_what_was_decoded() {
        let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        let decoded = run(head, b"5\r\nhello\r\n5\r\nwo", 1000);
        assert_eq!(decoded.bytes, b"hellowo");
        assert!(!decoded.is_whole);
    }

    #[test]
    fn brotli_with_a_huge_window_is_not_decoded() {
        // A complete, empty stream that asks for a window of 2^30 bytes.
        let body = [0x11, 0xde];
        let head = "HTTP/1.1 200 OK\r\nContent-Encoding: br\r\n\r\n";
        assert_eq!(run(head, &body, 1000).bytes, body);
    }

    #[test]
    fn a_bomb_stops_at_the_limit() {
        let bomb = gzip(&gzip(&vec![0; 100_000_000]));
        let head = "HTTP/1.1 200 OK\r\nContent-Encoding: gzip, gzip\r\n\r\n";
        let decoded = run(head, &bomb, 1000);
        assert_eq!(decoded.bytes.len(), 1000);
        assert!(!decoded.is_whole);
    }

    proptest! {
        #[test]
        fn any_bytes_stay_within_the_limit(
            body in prop::collection::vec(any::<u8>(), 0..300),
            encodings in prop::collection::vec(
                prop::sample::select(vec!["gzip", "br", "zstd", "deflate", "chunked"]), 0..6),
        ) {
            let head = format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: {}\r\n\r\n",
                encodings.join(",")
            );
            prop_assert!(run(&head, &body, 100).bytes.len() <= 100);
        }

        #[test]
        fn chunked_content_round_trips(content in prop::collection::vec(any::<u8>(), 0..300)) {
            let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
            let decoded = run(head, &chunked(&content), 1000);
            prop_assert!(decoded.is_whole);
            prop_assert_eq!(decoded.bytes, content);
        }
    }
}
