//! Header compression for HTTP/2 (RFC 7541).
//!
//! Requests are written without compression: every field is a literal that no one may index. That
//! keeps the exact bytes, needs no shared state, and tells proxies not to store secrets.

use std::collections::VecDeque;

use super::huffman;
use crate::{ClientError, Field, Http2Error, ResponseLimit, ResponseLimits};

/// The size that both sides start with.
pub(super) const DEFAULT_TABLE_SIZE: usize = 4096;

/// Size that the specification adds for each entry.
const ENTRY_OVERHEAD: usize = 32;

const DAMAGED: ClientError = ClientError::Http2(Http2Error::Compression);

/// Entries that every connection knows, starting with index 1.
const STATIC: [(&str, &str); 61] = [
    (":authority", ""),
    (":method", "GET"),
    (":method", "POST"),
    (":path", "/"),
    (":path", "/index.html"),
    (":scheme", "http"),
    (":scheme", "https"),
    (":status", "200"),
    (":status", "204"),
    (":status", "206"),
    (":status", "304"),
    (":status", "400"),
    (":status", "404"),
    (":status", "500"),
    ("accept-charset", ""),
    ("accept-encoding", "gzip, deflate"),
    ("accept-language", ""),
    ("accept-ranges", ""),
    ("accept", ""),
    ("access-control-allow-origin", ""),
    ("age", ""),
    ("allow", ""),
    ("authorization", ""),
    ("cache-control", ""),
    ("content-disposition", ""),
    ("content-encoding", ""),
    ("content-language", ""),
    ("content-length", ""),
    ("content-location", ""),
    ("content-range", ""),
    ("content-type", ""),
    ("cookie", ""),
    ("date", ""),
    ("etag", ""),
    ("expect", ""),
    ("expires", ""),
    ("from", ""),
    ("host", ""),
    ("if-match", ""),
    ("if-modified-since", ""),
    ("if-none-match", ""),
    ("if-range", ""),
    ("if-unmodified-since", ""),
    ("last-modified", ""),
    ("link", ""),
    ("location", ""),
    ("max-forwards", ""),
    ("proxy-authenticate", ""),
    ("proxy-authorization", ""),
    ("range", ""),
    ("referer", ""),
    ("refresh", ""),
    ("retry-after", ""),
    ("server", ""),
    ("set-cookie", ""),
    ("strict-transport-security", ""),
    ("transfer-encoding", ""),
    ("user-agent", ""),
    ("vary", ""),
    ("via", ""),
    ("www-authenticate", ""),
];

/// Writes fields exactly as given, in order.
pub(super) fn encode(fields: &[Field]) -> Vec<u8> {
    const NEVER_INDEXED: u8 = 0x10;
    let mut block = Vec::new();
    for field in fields {
        block.push(NEVER_INDEXED);
        for text in [&field.name, &field.value] {
            write_length(&mut block, text.len());
            block.extend_from_slice(text);
        }
    }
    block
}

/// Writes a string length with a prefix of seven bits. The missing eighth bit says that the string
/// is not Huffman-coded.
fn write_length(block: &mut Vec<u8>, length: usize) {
    if let Some(short) = u8::try_from(length).ok().filter(|&length| length < 127) {
        block.push(short);
        return;
    }
    block.push(127);
    let mut rest = length.saturating_sub(127);
    while rest >= 128 {
        block.push(u8::try_from(rest & 127).unwrap_or(0) | 128);
        rest >>= 7;
    }
    block.push(u8::try_from(rest).unwrap_or(0));
}

/// Reads header blocks and keeps the table that the server fills.
pub(super) struct Decoder {
    entries: VecDeque<Field>,
    size: usize,
    /// Current limit, chosen by the server up to `most`.
    limit: usize,
    most: usize,
}

impl Decoder {
    /// Creates a decoder whose table may grow to `most` bytes.
    pub(super) const fn new(most: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            size: 0,
            limit: DEFAULT_TABLE_SIZE,
            most,
        }
    }

    /// Reads one complete block. After an error the connection cannot be used any more, because
    /// the tables of both sides may differ.
    pub(super) fn decode(
        &mut self,
        block: &[u8],
        limits: &ResponseLimits,
    ) -> Result<Vec<Field>, ClientError> {
        let mut input = Input(block);
        let mut fields = Vec::new();
        let mut total = 0_usize;
        while let Some(&first) = input.0.first() {
            if first & 0xe0 == 0x20 {
                let size = input.integer(5)?;
                if size > self.most || !fields.is_empty() {
                    return Err(DAMAGED);
                }
                self.limit = size;
                self.evict(0);
                continue;
            }
            let field = if first & 0x80 != 0 {
                self.entry(input.integer(7)?)?
            } else {
                let is_stored = first & 0x40 != 0;
                let index = input.integer(if is_stored { 6 } else { 4 })?;
                let name = if index == 0 {
                    input.string()?
                } else {
                    self.entry(index)?.name
                };
                let field = Field::new(name, input.string()?);
                if is_stored {
                    self.store(field.clone());
                }
                field
            };
            // A few stored bytes can stand for gigabytes, so the unpacked size is what counts.
            total = total.saturating_add(size_of(&field));
            if total > limits.head_bytes {
                return Err(ResponseLimit::HeadBytes.into());
            }
            if fields.len() >= limits.headers {
                return Err(ResponseLimit::HeaderCount.into());
            }
            fields.push(field);
        }
        Ok(fields)
    }

    fn entry(&self, index: usize) -> Result<Field, ClientError> {
        let index = index.checked_sub(1).ok_or(DAMAGED)?;
        if let Some((name, value)) = STATIC.get(index) {
            return Ok(Field::new(*name, *value));
        }
        let index = index.saturating_sub(STATIC.len());
        self.entries.get(index).cloned().ok_or(DAMAGED)
    }

    fn store(&mut self, field: Field) {
        let size = size_of(&field);
        self.evict(size);
        // An entry larger than the table only empties it.
        if size <= self.limit {
            self.size = self.size.saturating_add(size);
            self.entries.push_front(field);
        }
    }

    fn evict(&mut self, needed: usize) {
        while self.size.saturating_add(needed) > self.limit {
            let Some(old) = self.entries.pop_back() else {
                return;
            };
            self.size = self.size.saturating_sub(size_of(&old));
        }
    }
}

fn size_of(field: &Field) -> usize {
    field
        .name
        .len()
        .saturating_add(field.value.len())
        .saturating_add(ENTRY_OVERHEAD)
}

struct Input<'a>(&'a [u8]);

impl Input<'_> {
    fn byte(&mut self) -> Result<u8, ClientError> {
        let (&first, rest) = self.0.split_first().ok_or(DAMAGED)?;
        self.0 = rest;
        Ok(first)
    }

    /// Reads a number whose first bits share a byte with flags.
    fn integer(&mut self, prefix_bits: u8) -> Result<usize, ClientError> {
        let mask = 0xff_u8.checked_shr(u32::from(8_u8.saturating_sub(prefix_bits)));
        let mask = mask.unwrap_or(0);
        let first = self.byte()? & mask;
        let mut value = usize::from(first);
        if first < mask {
            return Ok(value);
        }
        // Four further bytes are enough for every size within our limits.
        for shift in [0_u32, 7, 14, 21] {
            let byte = self.byte()?;
            let part = usize::from(byte & 127).checked_shl(shift).ok_or(DAMAGED)?;
            value = value.checked_add(part).ok_or(DAMAGED)?;
            if byte & 128 == 0 {
                return Ok(value);
            }
        }
        Err(DAMAGED)
    }

    fn string(&mut self) -> Result<Vec<u8>, ClientError> {
        let is_packed = self.0.first().is_some_and(|first| first & 128 != 0);
        let length = self.integer(7)?;
        let (text, rest) = self.0.split_at_checked(length).ok_or(DAMAGED)?;
        self.0 = rest;
        if is_packed {
            huffman::decode(text).ok_or(DAMAGED)
        } else {
            Ok(text.to_vec())
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{DEFAULT_TABLE_SIZE, Decoder, encode};
    use crate::{ClientError, Field, ResponseLimit, ResponseLimits};

    fn limits() -> ResponseLimits {
        ResponseLimits::default()
    }

    fn field(name: &str, value: &str) -> Field {
        Field::new(name, value)
    }

    fn hex(text: &str) -> Vec<u8> {
        let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let byte = |pair: &[u8]| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap();
        digits.chunks(2).map(byte).collect()
    }

    /// The response examples with Huffman coding and a table of 256 bytes (RFC 7541, C.6).
    #[test]
    fn decodes_the_examples_of_the_specification() {
        let mut decoder = Decoder::new(DEFAULT_TABLE_SIZE);
        decoder.limit = 256;
        let first = hex(
            "4882 6402 5885 aec3 771a 4b61 96d0 7abe 9410 54d4 44a8 2005 9504 0b81 66e0 82a6 2d1b \
             ff6e 919d 29ad 1718 63c7 8f0b 97c8 e9ae 82ae 43d3",
        );
        let date = "Mon, 21 Oct 2013 20:13:21 GMT";
        let expected = |status| {
            vec![
                field(":status", status),
                field("cache-control", "private"),
                field("date", date),
                field("location", "https://www.example.com"),
            ]
        };
        assert_eq!(decoder.decode(&first, &limits()).unwrap(), expected("302"));
        assert_eq!(decoder.size, 222);
        let second = hex("4883 640e ffc1 c0bf");
        assert_eq!(decoder.decode(&second, &limits()).unwrap(), expected("307"));
        assert_eq!(decoder.size, 222);
    }

    #[test]
    fn damaged_blocks_are_refused() {
        for block in [
            "80",
            "be",
            "ff ff ff ff ff ff",
            "00",
            "0a",
            "00 05 61",
            "7f ff ff ff ff 0f",
            "3f e2 1f",
            "82 20",
            "00 81 ff 00",
        ] {
            let result = Decoder::new(DEFAULT_TABLE_SIZE).decode(&hex(block), &limits());
            assert!(matches!(result, Err(ClientError::Http2(_))), "{block}");
        }
    }

    #[test]
    fn a_small_block_cannot_unpack_without_end() {
        let mut decoder = Decoder::new(DEFAULT_TABLE_SIZE);
        let mut block = vec![0x40, 1, b'a'];
        super::write_length(&mut block, 4000);
        block.extend([b'x'; 4000]);
        block.extend([0xbe; 10_000]);
        let result = decoder.decode(&block, &limits());
        assert!(matches!(
            result,
            Err(ClientError::Limit(ResponseLimit::HeadBytes))
        ));
        let many = vec![0x82; 5000];
        let result = Decoder::new(DEFAULT_TABLE_SIZE).decode(&many, &limits());
        assert!(matches!(result, Err(ClientError::Limit(_))));
    }

    proptest! {
        #[test]
        fn requests_keep_every_byte(fields in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 0..200), prop::collection::vec(any::<u8>(), 0..300)), 0..20
        )) {
            let fields: Vec<Field> = fields.into_iter().map(|(n, v)| Field::new(n, v)).collect();
            let mut decoder = Decoder::new(DEFAULT_TABLE_SIZE);
            prop_assert_eq!(decoder.decode(&encode(&fields), &limits()).unwrap(), fields);
            prop_assert!(decoder.entries.is_empty());
        }

        #[test]
        fn never_panics_and_keeps_the_table_small(blocks in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..100), 0..10)) {
            let mut decoder = Decoder::new(DEFAULT_TABLE_SIZE);
            for block in blocks {
                let _ = decoder.decode(&block, &limits());
                prop_assert!(decoder.size <= DEFAULT_TABLE_SIZE);
                let real: usize = decoder.entries.iter().map(super::size_of).sum();
                prop_assert_eq!(real, decoder.size);
            }
        }
    }
}
