//! Reads gRPC and gRPC-Web bodies, and Protocol Buffers without their description.
//!
//! Every result points back into the bytes that it came from, so a wrong guess hides nothing.

use std::ops::Range;

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::{
    DecodeEnd, DecodeError, Field,
    decode::{codings, unpack},
};

/// Most messages of one body, because an empty one takes only five bytes.
const MOST_PARTS: usize = 50_000;

/// Most fields of one message with everything inside it.
const MOST_FIELDS: usize = 200_000;

/// Deepest nesting that is read.
const MOST_DEPTH: usize = 32;

/// How a gRPC body is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrpcForm {
    /// gRPC over HTTP/2, with the status in the trailers.
    Http2,
    /// gRPC-Web, with the status in the last part of the body.
    Web,
    /// gRPC-Web in Base64.
    WebText,
}

/// How the reading of a gRPC body ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrpcEnd {
    /// After the last whole part.
    Complete,
    /// The body ends inside a part, as it does while a call is still running.
    Cut,
    /// The unpacked messages reached the limit.
    Limit,
    /// The rest does not follow the format.
    Damaged,
}

/// One message of a call. It comes from the target.
#[derive(Clone, PartialEq, Eq)]
pub struct GrpcMessage {
    /// Where it is in [`GrpcBody::bytes`], with its five leading bytes.
    pub range: Range<usize>,
    /// The message, unpacked as far as `packing` says.
    pub bytes: Vec<u8>,
    /// How unpacking ended, or `None` for a message that was not compressed.
    ///
    /// With an error, `bytes` is still packed.
    pub packing: Option<Result<DecodeEnd, DecodeError>>,
}

impl std::fmt::Debug for GrpcMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (range, count) = (&self.range, self.bytes.len());
        write!(
            f,
            "GrpcMessage({range:?}, {count} bytes, {:?})",
            self.packing
        )
    }
}

/// The body of a unary or streaming call in one direction.
#[derive(Clone, PartialEq, Eq)]
pub struct GrpcBody {
    /// How it was written.
    pub form: GrpcForm,
    /// Whether the messages are Protocol Buffers according to the content type.
    pub is_protobuf: bool,
    /// The body without Base64.
    pub bytes: Vec<u8>,
    /// Every message, in order.
    pub messages: Vec<GrpcMessage>,
    /// The trailers inside a gRPC-Web body, such as `grpc-status`.
    pub trailers: Option<Vec<Field>>,
    /// How many of `bytes` were read. The rest is part of no message.
    pub read: usize,
    /// How it ended.
    pub end: GrpcEnd,
}

impl std::fmt::Debug for GrpcBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrpcBody")
            .field("form", &self.form)
            .field("messages", &self.messages)
            .field("trailers", &self.trailers)
            .field("read", &self.read)
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

/// Reads the body of a request or response with these headers. All unpacked messages together
/// have at most `limit` bytes.
///
/// Returns `None` if the content type is not one of gRPC.
///
/// # Examples
///
/// ```
/// use rawbyte_client::{Field, decode_grpc, read_protobuf, ProtobufValue};
///
/// let headers = [Field::new("content-type", "application/grpc")];
/// let body = decode_grpc(&headers, b"\0\0\0\0\x02\x08\x05", 1000).unwrap();
/// let fields = read_protobuf(&body.messages[0].bytes).unwrap();
/// assert_eq!((fields[0].number, &fields[0].value), (1, &ProtobufValue::Varint(5)));
/// ```
pub fn decode_grpc(headers: &[Field], body: &[u8], limit: usize) -> Option<GrpcBody> {
    let content_type = headers.iter().find(|field| field.is("content-type"))?;
    let (form, is_protobuf) = form_of(&content_type.value)?;
    let encoding = headers.iter().filter(|field| field.is("grpc-encoding"));
    let codings = codings(encoding.map(|field| field.value.as_slice()));
    let (bytes, is_text_whole) = match form {
        GrpcForm::WebText => from_base64(body),
        GrpcForm::Http2 | GrpcForm::Web => (body.to_vec(), true),
    };
    let mut read = Reader {
        body: GrpcBody {
            form,
            is_protobuf,
            bytes: Vec::new(),
            messages: Vec::new(),
            trailers: None,
            read: 0,
            end: GrpcEnd::Complete,
        },
        codings: &codings,
        left: limit,
    };
    read.body.end = read.parts(&bytes);
    let mut body = read.body;
    if !is_text_whole && matches!(body.end, GrpcEnd::Complete | GrpcEnd::Cut) {
        body.end = GrpcEnd::Damaged;
    }
    body.bytes = bytes;
    Some(body)
}

fn form_of(content_type: &[u8]) -> Option<(GrpcForm, bool)> {
    let essence = content_type.split(|&byte| byte == b';').next()?;
    let essence = essence.trim_ascii().to_ascii_lowercase();
    let mut halves = essence.splitn(2, |&byte| byte == b'+');
    let form = match halves.next()? {
        b"application/grpc" => GrpcForm::Http2,
        b"application/grpc-web" => GrpcForm::Web,
        b"application/grpc-web-text" => GrpcForm::WebText,
        _ => return None,
    };
    Some((form, halves.next().is_none_or(|format| format == b"proto")))
}

/// Also says whether all of it could be read. A server may encode each piece on its own, so
/// padding can be anywhere.
fn from_base64(text: &[u8]) -> (Vec<u8>, bool) {
    let mut bytes = Vec::with_capacity(text.len());
    let text = text.trim_ascii_end();
    for group in text.chunks(4) {
        let mut out = [0; 3];
        let Ok(count) = STANDARD.decode_slice(group, &mut out) else {
            return (bytes, false);
        };
        bytes.extend_from_slice(out.get(..count).unwrap_or_default());
    }
    (bytes, true)
}

struct Reader<'a> {
    body: GrpcBody,
    codings: &'a [Vec<u8>],
    left: usize,
}

impl Reader<'_> {
    fn parts(&mut self, bytes: &[u8]) -> GrpcEnd {
        loop {
            let rest = bytes.get(self.body.read..).unwrap_or_default();
            if rest.is_empty() {
                return GrpcEnd::Complete;
            }
            let Some((&[flags, a, b, c, d], rest)) = rest.split_first_chunk() else {
                return GrpcEnd::Cut;
            };
            let is_trailer = flags & 0x80 != 0;
            // The trailers are the last part, and only gRPC-Web has them in the body.
            if flags & 0x7e != 0
                || (is_trailer && self.body.form == GrpcForm::Http2)
                || self.body.trailers.is_some()
            {
                return GrpcEnd::Damaged;
            }
            let length = usize::try_from(u32::from_be_bytes([a, b, c, d])).unwrap_or(usize::MAX);
            let Some(packed) = rest.get(..length) else {
                return GrpcEnd::Cut;
            };
            if self.body.messages.len() >= MOST_PARTS {
                return GrpcEnd::Limit;
            }
            let start = self.body.read;
            let end = start.saturating_add(5).saturating_add(length);
            let (bytes, packing) = self.unpack(packed, flags & 1 != 0);
            if bytes.len() > self.left {
                return GrpcEnd::Limit;
            }
            let is_over = packing == Some(Ok(DecodeEnd::Limit));
            self.left = self.left.saturating_sub(bytes.len());
            self.body.read = end;
            if is_trailer {
                self.body.trailers = Some(trailers(&bytes));
            } else {
                self.body.messages.push(GrpcMessage {
                    range: start..end,
                    bytes,
                    packing,
                });
            }
            if is_over {
                return GrpcEnd::Limit;
            }
        }
    }

    fn unpack(
        &self,
        packed: &[u8],
        is_packed: bool,
    ) -> (Vec<u8>, Option<Result<DecodeEnd, DecodeError>>) {
        if !is_packed {
            return (packed.to_vec(), None);
        }
        // The flag without a coding contradicts itself, and only the packed bytes are certain.
        if self.codings.is_empty() {
            return (packed.to_vec(), Some(Err(DecodeError::Unknown)));
        }
        match unpack(self.codings, packed, self.left) {
            Ok(decoded) => (decoded.bytes, Some(Ok(decoded.end))),
            Err(error) => (packed.to_vec(), Some(Err(error))),
        }
    }
}

/// A line without a colon becomes a field without a value, so that nothing is lost.
fn trailers(bytes: &[u8]) -> Vec<Field> {
    let lines = bytes.split(|&byte| byte == b'\n').map(<[u8]>::trim_ascii);
    lines
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut halves = line.splitn(2, |&byte| byte == b':');
            let name = halves.next().unwrap_or_default();
            let value = halves.next().unwrap_or_default();
            Field::new(name, value.trim_ascii())
        })
        .collect()
}

/// A field of a Protocol Buffers message whose description is unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtobufField<'a> {
    /// The number that stands for its name.
    pub number: u32,
    /// The value.
    pub value: ProtobufValue<'a>,
}

/// A value, as exactly as the bytes tell it. Signed numbers, floating point and packed lists
/// cannot be told apart without the description.
#[derive(Clone, PartialEq, Eq)]
pub enum ProtobufValue<'a> {
    /// A number, truth value or member of an enumeration.
    Varint(u64),
    /// Eight bytes: a number or a `double`.
    Fixed64(u64),
    /// Four bytes: a number or a `float`.
    Fixed32(u32),
    /// Text, bytes, a packed list or another message.
    Bytes {
        /// The value.
        bytes: &'a [u8],
        /// What it holds if it is a message. That is a guess: short texts can look like one.
        message: Option<Vec<ProtobufField<'a>>>,
    },
    /// The old form of a message inside another one.
    Group(Vec<ProtobufField<'a>>),
}

/// Leaves out the bytes, which may hold secrets.
impl std::fmt::Debug for ProtobufValue<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Varint(_) => f.write_str("Varint(..)"),
            Self::Fixed64(_) => f.write_str("Fixed64(..)"),
            Self::Fixed32(_) => f.write_str("Fixed32(..)"),
            Self::Bytes { bytes, message } => {
                write!(f, "Bytes({} bytes, {message:?})", bytes.len())
            }
            Self::Group(fields) => write!(f, "Group({fields:?})"),
        }
    }
}

/// Why bytes are not a Protocol Buffers message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProtobufError {
    /// They break the format.
    #[error("the bytes are not a Protocol Buffers message")]
    Invalid,
    /// More fields or a deeper nesting than is read.
    #[error("the message has too many fields")]
    TooLarge,
}

/// Reads a message without its description.
///
/// # Errors
///
/// Returns an error if any byte does not fit the format, or if the message is too large.
pub fn read_protobuf(bytes: &[u8]) -> Result<Vec<ProtobufField<'_>>, ProtobufError> {
    let mut left = MOST_FIELDS;
    let mut input = bytes;
    fields(&mut input, None, 0, &mut left)
}

/// Reads up to the end of the input, or up to the end of the group with this number.
fn fields<'a>(
    input: &mut &'a [u8],
    group: Option<u32>,
    depth: usize,
    left: &mut usize,
) -> Result<Vec<ProtobufField<'a>>, ProtobufError> {
    if depth > MOST_DEPTH {
        return Err(ProtobufError::TooLarge);
    }
    let mut all = Vec::new();
    while !input.is_empty() {
        let key = u32::try_from(varint(input)?).map_err(|_| ProtobufError::Invalid)?;
        let number = key >> 3;
        if number == 0 {
            return Err(ProtobufError::Invalid);
        }
        let inside = depth.saturating_add(1);
        let value = match key & 7 {
            0 => ProtobufValue::Varint(varint(input)?),
            1 => ProtobufValue::Fixed64(u64::from_le_bytes(array(input)?)),
            2 => {
                let length = usize::try_from(varint(input)?).map_err(|_| ProtobufError::Invalid)?;
                let (bytes, rest) = input
                    .split_at_checked(length)
                    .ok_or(ProtobufError::Invalid)?;
                *input = rest;
                // A wrong guess keeps no fields, so it must not use up the count either.
                let (mut nested, mut nested_left) = (bytes, *left);
                let message = (!bytes.is_empty())
                    .then(|| fields(&mut nested, None, inside, &mut nested_left).ok())
                    .flatten();
                if message.is_some() {
                    *left = nested_left;
                }
                ProtobufValue::Bytes { bytes, message }
            }
            3 => ProtobufValue::Group(fields(input, Some(number), inside, left)?),
            4 if group == Some(number) => return Ok(all),
            5 => ProtobufValue::Fixed32(u32::from_le_bytes(array(input)?)),
            _ => return Err(ProtobufError::Invalid),
        };
        *left = left.checked_sub(1).ok_or(ProtobufError::TooLarge)?;
        all.push(ProtobufField { number, value });
    }
    if group.is_some() {
        return Err(ProtobufError::Invalid);
    }
    Ok(all)
}

fn array<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], ProtobufError> {
    let (value, rest) = input.split_first_chunk().ok_or(ProtobufError::Invalid)?;
    *input = rest;
    Ok(*value)
}

fn varint(input: &mut &[u8]) -> Result<u64, ProtobufError> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let [byte] = array(input)?;
        // Only one bit of the tenth byte fits.
        if shift == 63 && byte > 1 {
            break;
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(value);
        }
    }
    Err(ProtobufError::Invalid)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use proptest::prelude::*;

    use super::{
        GrpcEnd, GrpcForm, MOST_DEPTH, MOST_FIELDS, MOST_PARTS, ProtobufError, ProtobufField,
        ProtobufValue, decode_grpc, read_protobuf,
    };
    use crate::{DecodeEnd, DecodeError, Field};

    fn headers(content_type: &str, coding: &str) -> [Field; 2] {
        [
            Field::new("Content-Type", content_type),
            Field::new("grpc-encoding", coding),
        ]
    }

    fn part(flags: u8, bytes: &[u8]) -> Vec<u8> {
        let length = u32::try_from(bytes.len()).unwrap().to_be_bytes();
        [&[flags][..], &length, bytes].concat()
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn a_stream_of_messages_is_read_with_the_trailers_of_the_web_form() {
        let packed = gzip(b"two");
        let bytes = [
            part(0, b"one"),
            part(1, &packed),
            part(0, b""),
            part(0x80, b"grpc-status: 5\r\ngrpc-message:no:such\r\nodd\r\n"),
        ]
        .concat();
        let body = decode_grpc(&headers("application/grpc-web+proto", "gzip"), &bytes, 99).unwrap();
        assert_eq!((body.form, body.end), (GrpcForm::Web, GrpcEnd::Complete));
        let messages: Vec<_> = body.messages.iter().map(|one| &one.bytes[..]).collect();
        assert_eq!(messages, [&b"one"[..], b"two", b""]);
        assert_eq!(body.messages[0].packing, None);
        assert_eq!(body.messages[1].packing, Some(Ok(DecodeEnd::Complete)));
        assert_eq!(body.messages[1].range, 8..13 + packed.len());
        let trailers = [
            Field::new("grpc-status", "5"),
            Field::new("grpc-message", "no:such"),
            Field::new("odd", ""),
        ];
        assert_eq!(body.trailers.as_deref(), Some(&trailers[..]));
        assert_eq!(body.read, bytes.len());

        // Each piece has padding of its own.
        let text: String = [&bytes[..4], &bytes[4..5], &bytes[5..]]
            .map(|piece| STANDARD.encode(piece))
            .concat();
        let headers = headers("application/grpc-web-text; charset=utf-8", "gzip");
        let read = decode_grpc(&headers, text.as_bytes(), 99).unwrap();
        assert_eq!((read.messages, read.end), (body.messages, body.end));
        let broken = decode_grpc(&headers, &text.as_bytes()[..text.len() - 1], 99).unwrap();
        assert_eq!(broken.end, GrpcEnd::Damaged);
        assert_eq!(broken.messages.len(), 3);
    }

    #[test]
    fn only_grpc_is_read_and_its_format_is_named() {
        let form = |text: &str| {
            decode_grpc(&headers(text, ""), b"", 9).map(|body| (body.form, body.is_protobuf))
        };
        assert_eq!(form("application/grpc"), Some((GrpcForm::Http2, true)));
        assert_eq!(
            form("Application/gRPC+json"),
            Some((GrpcForm::Http2, false))
        );
        assert_eq!(form("application/grpc-other"), None);
        assert_eq!(form("application/json"), None);
        assert_eq!(decode_grpc(&[], b"", 9), None);
    }

    #[test]
    fn damaged_and_unfinished_bodies_keep_what_was_whole() {
        let end = |bytes: &[u8]| {
            let body = decode_grpc(&headers("application/grpc", "snappy"), bytes, 99).unwrap();
            (body.messages.len(), body.read, body.end)
        };
        let one = part(0, b"one");
        assert_eq!(end(&[&one[..], b"\0\0"].concat()), (1, 8, GrpcEnd::Cut));
        assert_eq!(end(&[&one[..], &one[..7]].concat()), (1, 8, GrpcEnd::Cut));
        assert_eq!(end(b"\0\xff\xff\xff\xffa"), (0, 0, GrpcEnd::Cut));
        for flags in [2, 0x40, 0x80] {
            let bytes = [one.clone(), part(flags, b"")].concat();
            assert_eq!(end(&bytes), (1, 8, GrpcEnd::Damaged));
        }
        let after_the_end = [part(0x80, b""), one].concat();
        let web = decode_grpc(&headers("application/grpc-web", ""), &after_the_end, 99).unwrap();
        assert_eq!((web.messages.len(), web.end), (0, GrpcEnd::Damaged));

        for coding in ["snappy", "", "identity"] {
            let headers = headers("application/grpc", coding);
            let unknown = decode_grpc(&headers, &part(1, b"x"), 99).unwrap();
            assert_eq!(unknown.messages[0].bytes, b"x");
            let expected = Some(Err(DecodeError::Unknown));
            assert_eq!(unknown.messages[0].packing, expected, "{coding}");
        }
    }

    #[test]
    fn a_body_cannot_use_more_memory_than_the_limit() {
        let headers = headers("application/grpc", "gzip");
        let bomb = part(1, &gzip(&vec![0; 10_000_000])).repeat(3);
        let body = decode_grpc(&headers, &bomb, 1000).unwrap();
        assert_eq!((body.messages.len(), body.end), (1, GrpcEnd::Limit));
        assert_eq!(body.messages[0].bytes.len(), 1000);
        assert_eq!(body.messages[0].packing, Some(Ok(DecodeEnd::Limit)));
        let body = decode_grpc(&headers, &part(0, b"abc").repeat(3), 7).unwrap();
        assert_eq!((body.messages.len(), body.read), (2, 16));
        assert_eq!(body.end, GrpcEnd::Limit);
        let empty = part(0, b"").repeat(MOST_PARTS + 1);
        let body = decode_grpc(&headers, &empty, 1000).unwrap();
        assert_eq!(
            (body.messages.len(), body.end),
            (MOST_PARTS, GrpcEnd::Limit)
        );
    }

    #[test]
    fn a_message_is_read_without_its_description() {
        // The values that the documentation of the format uses.
        let bytes = b"\x08\x96\x01\x12\x07testing\x1a\x03\x08\x96\x01\x25\0\0\x80\x3f\x2b\x08\x01\x2c\x31\x01\0\0\0\0\0\0\0";
        let field = |number, value| ProtobufField { number, value };
        let varint = |value| field(1, ProtobufValue::Varint(value));
        let expected = [
            varint(150),
            field(
                2,
                ProtobufValue::Bytes {
                    bytes: b"testing",
                    message: None,
                },
            ),
            field(
                3,
                ProtobufValue::Bytes {
                    bytes: b"\x08\x96\x01",
                    message: Some(vec![varint(150)]),
                },
            ),
            field(4, ProtobufValue::Fixed32(1.0_f32.to_bits())),
            field(5, ProtobufValue::Group(vec![varint(1)])),
            field(6, ProtobufValue::Fixed64(1)),
        ];
        let read = read_protobuf(bytes).unwrap();
        assert_eq!(read, expected);
        assert!(!format!("{read:?}").contains("150"));
        let most = [&[8][..], &[0xff; 9], &[1]].concat();
        assert_eq!(read_protobuf(&most).unwrap(), [varint(u64::MAX)]);
    }

    #[test]
    fn what_breaks_the_format_is_no_message() {
        let too_long = [&[8][..], &[0x80; 10], &[0]].concat();
        let too_large = [&[8][..], &[0xff; 9], &[2]].concat();
        for bytes in [
            &b"\x00\x01"[..],
            b"\x08",
            b"\x08\x80",
            b"\x12\x05abc",
            b"\x09\0\0",
            b"\x0b\x08\x01",
            b"\x0b\x14",
            b"\x0c",
            b"\x0e",
            b"\x80\x80\x80\x80\x10\x00",
            b"\x12\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01",
            &too_long,
            &too_large,
        ] {
            let read = read_protobuf(bytes);
            assert_eq!(read, Err(ProtobufError::Invalid), "{bytes:x?}");
        }
    }

    #[test]
    fn hostile_nesting_and_huge_messages_end() {
        let groups = vec![0x0b; 1_000_000];
        assert_eq!(read_protobuf(&groups), Err(ProtobufError::TooLarge));
        let groups = |count| [vec![0x0b; count], vec![0x0c; count]].concat();
        assert!(read_protobuf(&groups(MOST_DEPTH)).is_ok());
        let deeper = groups(MOST_DEPTH + 1);
        assert_eq!(read_protobuf(&deeper), Err(ProtobufError::TooLarge));
        let mut nested = vec![8, 1];
        for _ in 0..100 {
            let mut outer = vec![0x0a];
            let mut length = nested.len();
            while length > 0x7f {
                outer.push(u8::try_from(length & 0x7f).unwrap() | 0x80);
                length >>= 7;
            }
            outer.push(u8::try_from(length).unwrap());
            outer.extend(&nested);
            nested = outer;
        }
        assert_eq!(read_protobuf(&nested).unwrap().len(), 1);
        let many = [8, 1].repeat(MOST_FIELDS + 1);
        assert_eq!(read_protobuf(&many), Err(ProtobufError::TooLarge));
        assert!(read_protobuf(&many[2..]).is_ok());
    }

    proptest! {
        #[test]
        fn messages_come_back_whole(
            messages in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..40), 0..9),
            cut in 0_usize..500,
        ) {
            let all: Vec<u8> = messages.iter().flat_map(|one| part(0, one)).collect();
            let cut = cut.min(all.len());
            let text = STANDARD.encode(&all[..cut]);
            for (kind, bytes) in [("", &all[..cut]), ("-web-text", text.as_bytes())] {
                let headers = headers(&format!("application/grpc{kind}"), "");
                let body = decode_grpc(&headers, bytes, 1000).unwrap();
                prop_assert_eq!(body.end == GrpcEnd::Complete, body.read == cut);
                prop_assert!(body.messages.len() <= messages.len());
                for (read, sent) in body.messages.iter().zip(&messages) {
                    prop_assert_eq!(&read.bytes, sent);
                    prop_assert_eq!(&all[read.range.clone()], &part(0, sent)[..]);
                }
            }
        }

        #[test]
        fn any_bytes_are_read_without_panic(
            bytes in prop::collection::vec(any::<u8>(), 0..300),
            kind in prop::sample::select(vec!["", "-web", "-web-text"]),
            limit in 0_usize..200,
        ) {
            let headers = headers(&format!("application/grpc{kind}"), "gzip");
            let body = decode_grpc(&headers, &bytes, limit).unwrap();
            let total: usize = body.messages.iter().map(|one| one.bytes.len()).sum();
            prop_assert!(total <= limit);
            prop_assert!(body.read <= body.bytes.len());
            let _ = read_protobuf(&bytes);
        }
    }
}
