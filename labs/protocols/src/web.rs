//! WebSocket and server-sent events.

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt, stream};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        handshake::derive_accept_key,
        protocol::{Role, WebSocketConfig},
    },
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::answers::Answers;

/// Path that returns every WebSocket message.
const ECHO: &str = "/ws/echo";
/// The one subprotocol that the server accepts.
const PROTOCOL: &str = "rawbyte.echo";
const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
/// Pause between the parts of an event stream, so that a reader sees them apart.
const PAUSE: Duration = Duration::from_millis(20);
/// More than any client sends in reply to a script of frames.
const MAX_REPLY_BYTES: usize = 4 * 1024;
/// How long the server waits for the client's half of a closing handshake.
const CLOSING: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct Web {
    answers: Arc<Answers>,
    stop: CancellationToken,
    tasks: TaskTracker,
}

pub(crate) fn app(answers: Arc<Answers>, stop: CancellationToken, tasks: TaskTracker) -> Router {
    Router::new().fallback(answer).with_state(Web {
        answers,
        stop,
        tasks,
    })
}

async fn answer(State(web): State<Web>, request: Request) -> Response {
    let path = request.uri().path();
    if let Some(events) = web.answers.events.iter().find(|e| e.path == path) {
        return event_stream(events.parts.clone());
    }
    let frames = web.answers.websocket.iter().find(|w| w.path == path);
    let frames = frames.map(|socket| socket.frames.0.clone());
    if frames.is_none() && path != ECHO {
        return StatusCode::NOT_FOUND.into_response();
    }
    upgrade(&web, request, frames)
}

fn event_stream(parts: Vec<String>) -> Response {
    let parts = stream::iter(parts).then(|part| async {
        tokio::time::sleep(PAUSE).await;
        Ok::<_, Infallible>(Bytes::from(part))
    });
    let headers = [
        (header::CONTENT_TYPE, "text/event-stream"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    (headers, Body::from_stream(parts)).into_response()
}

fn upgrade(web: &Web, mut request: Request, frames: Option<Vec<u8>>) -> Response {
    let headers = request.headers();
    let Some(key) = websocket_key(headers) else {
        return (
            StatusCode::UPGRADE_REQUIRED,
            [
                (header::UPGRADE, "websocket"),
                (header::CONNECTION, "Upgrade"),
            ],
        )
            .into_response();
    };
    let accept = derive_accept_key(key.as_bytes());
    let has_protocol = lists(headers, header::SEC_WEBSOCKET_PROTOCOL, PROTOCOL);
    let upgraded = hyper::upgrade::on(&mut request);
    let stop = web.stop.clone();
    web.tasks.spawn(async move {
        let conversation = async {
            let Ok(stream) = upgraded.await else { return };
            let stream = TokioIo::new(stream);
            match frames {
                Some(frames) => send_frames(stream, &frames).await,
                None => echo(stream).await,
            }
        };
        tokio::select! {
            () = stop.cancelled() => {}
            () = conversation => {}
        }
    });
    let mut response = (
        StatusCode::SWITCHING_PROTOCOLS,
        [
            (header::UPGRADE, "websocket".to_owned()),
            (header::CONNECTION, "Upgrade".to_owned()),
            (header::SEC_WEBSOCKET_ACCEPT, accept),
        ],
    )
        .into_response();
    if has_protocol {
        response.headers_mut().insert(
            header::SEC_WEBSOCKET_PROTOCOL,
            header::HeaderValue::from_static(PROTOCOL),
        );
    }
    response
}

/// The client's key, if these headers ask for a WebSocket that this server understands.
fn websocket_key(headers: &HeaderMap) -> Option<&str> {
    let is_upgrade = lists(headers, header::UPGRADE, "websocket")
        && lists(headers, header::CONNECTION, "upgrade")
        && lists(headers, header::SEC_WEBSOCKET_VERSION, "13");
    let key = headers.get(header::SEC_WEBSOCKET_KEY)?.to_str().ok()?;
    is_upgrade.then_some(key)
}

/// Whether a header with a comma-separated list contains a word.
fn lists(headers: &HeaderMap, name: header::HeaderName, word: &str) -> bool {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|part| part.trim().eq_ignore_ascii_case(word))
}

async fn echo(stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin) {
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_MESSAGE_BYTES));
    let mut socket = WebSocketStream::from_raw_socket(stream, Role::Server, Some(config)).await;
    while let Some(Ok(message)) = socket.next().await {
        let is_data = message.is_text() || message.is_binary();
        if is_data && socket.send(message).await.is_err() {
            return;
        }
    }
}

/// Sends raw frames, then waits for the client's close frame, so that no byte is lost to a reset.
async fn send_frames(
    mut stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    frames: &[u8],
) {
    if stream.write_all(frames).await.is_err() || stream.flush().await.is_err() {
        return;
    }
    let mut received = Vec::new();
    let closing = async {
        while !has_close_frame(&received) && received.len() < MAX_REPLY_BYTES {
            if !matches!(stream.read_buf(&mut received).await, Ok(count) if count > 0) {
                return;
            }
        }
    };
    // A client that never closes is cut off, which is what the time limit is for.
    let _ = tokio::time::timeout(CLOSING, closing).await;
}

/// Walks over short masked frames, which is all that a client sends in reply to a script.
fn has_close_frame(mut bytes: &[u8]) -> bool {
    const CLOSE: u8 = 0x88;
    const MASK_BYTES: usize = 4;
    while let [first, length, rest @ ..] = bytes {
        if *first == CLOSE {
            return true;
        }
        let payload = usize::from(length & 0x7F).saturating_add(MASK_BYTES);
        bytes = rest.get(payload..).unwrap_or_default();
    }
    false
}
