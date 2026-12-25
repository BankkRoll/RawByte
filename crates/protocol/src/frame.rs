//! Messages on a byte stream: four bytes of length, lowest first, then JSON.
//!
//! The length is checked before anything is reserved, and memory grows only as bytes arrive. A
//! frame that announces a lot and sends little therefore costs little.

use std::io;

use serde::{Serialize, de::DeserializeOwned};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Largest message before both sides have proved who they are.
pub const MAX_HANDSHAKE: usize = 4 * 1024;

/// Largest message afterwards, in both directions.
pub const MAX_MESSAGE: usize = 4 * 1024 * 1024;

/// Memory reserved before the first byte of a message arrived.
const FIRST_RESERVE: usize = 8 * 1024;

/// Why a message could not be read or written. Every kind ends the connection.
#[derive(Debug, Error)]
pub enum FrameError {
    /// The other side is gone.
    #[error("the connection was closed")]
    Closed,
    /// The connection ended in the middle of a message.
    #[error("the connection ended in the middle of a message")]
    Truncated,
    /// The message is larger than allowed.
    #[error("the message has {size} bytes, but at most {limit} are allowed")]
    TooLarge {
        /// Announced size.
        size: usize,
        /// Largest allowed size.
        limit: usize,
    },
    /// The content is not a known message.
    #[error("the message cannot be read")]
    Malformed(#[source] serde_json::Error),
    /// The system reported an error.
    #[error("the connection failed")]
    Io(#[source] io::Error),
}

impl From<io::Error> for FrameError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::NotConnected
            | io::ErrorKind::UnexpectedEof => Self::Closed,
            _ => Self::Io(error),
        }
    }
}

/// Turns a message into a frame.
pub fn encode<T: Serialize>(message: &T, limit: usize) -> Result<Vec<u8>, FrameError> {
    let mut frame = vec![0; 4];
    serde_json::to_writer(&mut frame, message).map_err(FrameError::Malformed)?;
    let size = frame.len().saturating_sub(4);
    let length = u32::try_from(size)
        .ok()
        .filter(|_| size <= limit)
        .ok_or(FrameError::TooLarge { size, limit })?;
    if let Some(start) = frame.first_chunk_mut() {
        *start = length.to_le_bytes();
    }
    Ok(frame)
}

/// Reads a message from the content of a frame. Anything unknown is an error.
pub fn decode<T: DeserializeOwned>(content: &[u8]) -> Result<T, FrameError> {
    serde_json::from_slice(content).map_err(FrameError::Malformed)
}

/// Reads the content of one frame.
///
/// Dropping the future in the middle of a frame leaves the stream unusable.
pub async fn read(
    stream: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> Result<Vec<u8>, FrameError> {
    let mut start = [0; 4];
    let first = stream.read(&mut start).await?;
    if first == 0 {
        return Err(FrameError::Closed);
    }
    let rest = start.get_mut(first..).unwrap_or_default();
    truncated(stream.read_exact(rest).await)?;
    let size = usize::try_from(u32::from_le_bytes(start)).unwrap_or(usize::MAX);
    if size > limit {
        return Err(FrameError::TooLarge { size, limit });
    }
    let mut content = Vec::with_capacity(size.min(FIRST_RESERVE));
    let expected = u64::try_from(size).unwrap_or(u64::MAX);
    stream.take(expected).read_to_end(&mut content).await?;
    if content.len() < size {
        return Err(FrameError::Truncated);
    }
    Ok(content)
}

fn truncated<T>(result: io::Result<T>) -> Result<T, FrameError> {
    result.map_err(|error| match error.kind() {
        io::ErrorKind::UnexpectedEof => FrameError::Truncated,
        _ => error.into(),
    })
}

/// Reads one message.
pub async fn receive<T: DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> Result<T, FrameError> {
    decode(&read(stream, limit).await?)
}

/// Writes one message.
pub async fn send<T: Serialize>(
    stream: &mut (impl AsyncWrite + Unpin),
    message: &T,
    limit: usize,
) -> Result<(), FrameError> {
    let frame = encode(message, limit)?;
    stream.write_all(&frame).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use tokio::io::AsyncWriteExt;

    use super::{FrameError, MAX_HANDSHAKE, MAX_MESSAGE, encode, read, receive};
    use crate::{
        handshake::{Answer, Opening, Proof},
        message::{ClientMessage, EngineMessage},
        start::{Report, Start},
    };

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    /// Reads messages of one type until the input ends or is refused.
    fn read_all<T: serde::de::DeserializeOwned>(mut input: &[u8]) -> (usize, FrameError) {
        block_on(async {
            let mut count = 0_usize;
            loop {
                match receive::<T>(&mut input, MAX_MESSAGE).await {
                    Ok(_) => count = count.saturating_add(1),
                    Err(error) => return (count, error),
                }
            }
        })
    }

    #[test]
    fn a_large_length_is_refused_before_any_content_arrives() {
        let result = block_on(read(&mut &[0xff; 4][..], MAX_MESSAGE));
        assert!(matches!(result, Err(FrameError::TooLarge { .. })));
        let over = u32::try_from(MAX_HANDSHAKE + 1).unwrap().to_le_bytes();
        let result = block_on(read(&mut &over[..], MAX_HANDSHAKE));
        assert!(matches!(result, Err(FrameError::TooLarge { .. })));
        let text = "x".repeat(MAX_HANDSHAKE);
        assert!(matches!(
            encode(&text, MAX_HANDSHAKE),
            Err(FrameError::TooLarge { .. })
        ));
    }

    #[test]
    fn a_frame_that_ends_early_is_noticed() {
        let mut input = u32::try_from(MAX_MESSAGE).unwrap().to_le_bytes().to_vec();
        input.push(b'"');
        let result = block_on(read(&mut input.as_slice(), MAX_MESSAGE));
        assert!(matches!(result, Err(FrameError::Truncated)));
    }

    #[test]
    fn every_cut_is_noticed() {
        let frame = encode(&"hello", 64).unwrap();
        for end in 1..frame.len() {
            let result = block_on(read(&mut &frame[..end], 64));
            assert!(matches!(result, Err(FrameError::Truncated)), "{end}");
        }
        let result = block_on(read(&mut &[][..], 64));
        assert!(matches!(result, Err(FrameError::Closed)));
    }

    #[tokio::test]
    async fn slow_pieces_form_one_message() {
        let (mut near, mut far) = tokio::io::duplex(3);
        let frame = encode(&"in small pieces", 64).unwrap();
        let writer = tokio::spawn(async move {
            for byte in frame {
                near.write_all(&[byte]).await.unwrap();
                tokio::task::yield_now().await;
            }
        });
        let text: String = receive(&mut far, 64).await.unwrap();
        assert_eq!(text, "in small pieces");
        writer.await.unwrap();
    }

    fn framed(content: &[u8]) -> Vec<u8> {
        let mut frame = u32::try_from(content.len()).unwrap().to_le_bytes().to_vec();
        frame.extend_from_slice(content);
        frame
    }

    /// JSON that is close to a real message, so that random input gets past the first bytes.
    fn near_message() -> impl Strategy<Value = String> {
        let word = prop::sample::select(vec![
            "call",
            "cancel",
            "forecast",
            "id",
            "command",
            "input",
            "project",
            "operation",
            "reply",
            "failed",
            "event",
            "changed",
            "actor",
            "challenge",
            "welcome",
            "nonce",
            "proof",
            "protocol",
            "client",
            "attach",
            "ready",
            "credential",
            "-1",
            "1e999",
            "0",
        ]);
        let leaf = prop_oneof![
            word.clone().prop_map(|word| format!("\"{word}\"")),
            any::<i64>().prop_map(|number| number.to_string()),
            Just("null".to_owned()),
            Just("[]".to_owned()),
            ".{0,12}",
        ];
        leaf.prop_recursive(5, 40, 6, move |inner| {
            prop::collection::vec((word.clone(), inner), 0..6).prop_map(|fields| {
                let fields: Vec<_> = fields
                    .into_iter()
                    .map(|(name, value)| format!("\"{name}\":{value}"))
                    .collect();
                format!("{{{}}}", fields.join(","))
            })
        })
    }

    fn try_every_type(input: &[u8]) {
        read_all::<ClientMessage>(input);
        read_all::<EngineMessage>(input);
        read_all::<Opening>(input);
        read_all::<Answer>(input);
        read_all::<Proof>(input);
        read_all::<Start>(input);
        read_all::<Report>(input);
    }

    proptest! {
        #[test]
        fn random_bytes_never_panic(input in prop::collection::vec(any::<u8>(), 0..400)) {
            try_every_type(&input);
            try_every_type(&framed(&input));
        }

        #[test]
        fn almost_correct_messages_never_panic(text in near_message()) {
            try_every_type(&framed(text.as_bytes()));
        }

        #[test]
        fn messages_round_trip_in_any_number(texts in prop::collection::vec(".{0,40}", 0..8)) {
            let input: Vec<u8> = texts
                .iter()
                .flat_map(|text| encode(text, MAX_MESSAGE).unwrap())
                .collect();
            let (count, end) = read_all::<String>(&input);
            prop_assert_eq!(count, texts.len());
            prop_assert!(matches!(end, FrameError::Closed));
        }
    }

    #[test]
    fn deep_nesting_is_refused() {
        let deep = "[".repeat(100_000);
        try_every_type(&framed(deep.as_bytes()));
        let call = format!(r#"{{"call":{{"id":1,"command":"a.b","input":{deep}}}}}"#);
        let (count, _) = read_all::<ClientMessage>(&framed(call.as_bytes()));
        assert_eq!(count, 0);
    }
}
