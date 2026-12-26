//! The messages of an exchange that became a conversation, such as a WebSocket.

use rawbyte_core::{Timestamp, Untrusted, id::ExchangeId};
use rawbyte_store::{Direction, Reader, StoreError, StreamContent, StreamMessage};

use super::{prelude::*, shapes::Bytes, traffic::Stored};

const MAX_MESSAGES: u32 = 200;

/// Bytes of one message in a list. Together with the limit above an answer stays below 4 MiB.
const MAX_CONTENT: usize = 4 * 1024;

/// Input of reading messages.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MessagesInput {
    /// The exchange that opened the conversation.
    id: ExchangeId,
    /// Only messages after this position.
    #[serde(default)]
    after: u64,
    /// Messages to return, at most 200.
    #[serde(default)]
    limit: Option<u32>,
}

/// Messages of one exchange.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct MessagesOutput {
    /// Whether the exchange has a conversation at all.
    has_stream: bool,
    /// Whether it is closed. It also stays open in the record when the engine stopped before.
    is_closed: bool,
    /// Messages in order.
    messages: Vec<StreamedMessage>,
    /// Whether more follow.
    more: bool,
}

/// Which way a message went.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Way {
    /// From the client.
    Sent,
    /// From the target.
    Received,
}

/// One message.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct StreamedMessage {
    /// Place in the conversation, starting at 1.
    position: u64,
    /// When it was seen.
    time: Timestamp,
    /// Which way it went.
    direction: Way,
    /// Size as it was seen.
    size: u64,
    /// Whether every byte was stored.
    completeness: Stored,
    /// Whether `content` is only its start.
    is_cut: bool,
    /// What the traffic wrote.
    traffic: Untrusted<MessageText>,
}

/// The part of a message that the traffic controls.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct MessageText {
    /// Kind, such as `text` or `binary`. A changed message is there twice, `text replaced` and
    /// then `text edited`.
    kind: String,
    /// Its first 4 KiB.
    content: Bytes,
}

pub(crate) struct Messages(pub(crate) Arc<Engine>);

impl Command for Messages {
    type Input = MessagesInput;
    type Work = MessagesInput;
    type Output = MessagesOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "traffic.messages",
            "Read the messages of a WebSocket.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("traffic_messages")
    }

    async fn prepare(
        &self,
        input: &MessagesInput,
        _: &Caller,
    ) -> Result<(Action, MessagesInput), CommandError> {
        let action = reading("Read the messages of one exchange.").body(input.id.to_string());
        Ok((action, *input))
    }

    async fn run(
        &self,
        input: MessagesInput,
        context: Context,
    ) -> Result<Outcome<MessagesOutput>, CommandError> {
        let project = self.0.project(context.caller())?;
        let output = project
            .storage
            .read(move |reader| read(reader, input))
            .await
            .map_err(|error| self.0.failed("the messages cannot be read", &error))?;
        Ok(Outcome::new(output, "Read the messages.").object(input.id))
    }
}

fn read(reader: &Reader, input: MessagesInput) -> Result<MessagesOutput, StoreError> {
    let Some(id) = reader.streams(input.id)?.first().copied() else {
        return Ok(MessagesOutput {
            has_stream: false,
            is_closed: false,
            messages: Vec::new(),
            more: false,
        });
    };
    let limit = input.limit.unwrap_or(MAX_MESSAGES).clamp(1, MAX_MESSAGES);
    let mut found = reader.stream_messages(id, input.after, limit.saturating_add(1))?;
    let most = usize::try_from(limit).unwrap_or(usize::MAX);
    let more = found.len() > most;
    found.truncate(most);
    Ok(MessagesOutput {
        has_stream: true,
        is_closed: reader.stream(id)?.closed.is_some(),
        messages: found
            .into_iter()
            .map(|message| shown(reader, message))
            .collect::<Result<_, _>>()?,
        more,
    })
}

fn shown(reader: &Reader, message: StreamMessage) -> Result<StreamedMessage, StoreError> {
    let (bytes, is_cut) = match message.content {
        StreamContent::Inline(mut bytes) => {
            let is_cut = bytes.len() > MAX_CONTENT;
            bytes.truncate(MAX_CONTENT);
            (bytes, is_cut)
        }
        StreamContent::Body(body) => (
            reader.bodies().read_part(body, 0, MAX_CONTENT)?,
            body.size > count(MAX_CONTENT),
        ),
    };
    Ok(StreamedMessage {
        position: message.position,
        time: message.time,
        direction: match message.direction {
            Direction::Sent => Way::Sent,
            Direction::Received => Way::Received,
        },
        size: message.wire_size,
        completeness: message.completeness.into(),
        is_cut,
        traffic: Untrusted::new(MessageText {
            kind: message.kind,
            content: bytes.as_slice().into(),
        }),
    })
}
