//! One connection of a browser that speaks HTTP/2.
//!
//! The `h2` crate reads the frames. Two things are lost by that: the order of the pseudo-headers,
//! and the position of a repeated header among others. Its limits against floods of resets, empty
//! frames, settings and continuation frames apply, and header blocks are limited here.

use std::{sync::Arc, time::Duration};

use bytes::Bytes;
use h2::{Reason, RecvStream, server::SendResponse};
use http::Request;
use rawbyte_client::{Field, Http2Request, Message};
use rawbyte_gate::Target;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};
use tokio_util::sync::CancellationToken;

use crate::{
    Problem,
    browser::{After, Browser, Http2},
    connection::RESTING,
    exchange::{Incoming, run},
    shared::{Lanes, Shared},
    wire::Stream,
};

/// Bytes in flight per stream and per connection.
const WINDOWS: (u32, u32) = (256 * 1024, 1024 * 1024);

/// Streams that a client may open. Several clients assume this many before they know the limit, and
/// treat a refused stream as a failure, so further requests wait here instead.
const OPEN: u32 = 100;

/// Time between two parts of a request body.
const BODY_TIME: Duration = Duration::from_secs(60);

/// Serves the connection until it ends.
pub(crate) async fn serve(shared: &Arc<Shared>, number: u64, target: Target, stream: impl Stream) {
    let limits = &shared.settings.limits;
    let handshake = h2::server::Builder::new()
        .max_concurrent_streams(limits.streams.max(OPEN))
        .max_header_list_size(u32::try_from(limits.head_bytes).unwrap_or(u32::MAX))
        .initial_window_size(WINDOWS.0)
        .initial_connection_window_size(WINDOWS.1)
        .max_send_buffer_size(256 * 1024)
        .max_concurrent_reset_streams(32)
        .max_pending_accept_reset_streams(20)
        .max_local_error_reset_streams(Some(64))
        .handshake::<_, Bytes>(stream);
    let Ok(Ok(mut connection)) = timeout(Duration::from_secs(10), handshake).await else {
        return;
    };
    let lanes = Arc::new(Lanes::new(shared));
    let leave = CancellationToken::new();
    let turns = Arc::new(Semaphore::new(
        usize::try_from(limits.streams).unwrap_or(usize::MAX),
    ));
    // Dropping the set ends every request of this connection.
    let mut running = JoinSet::new();
    let mut is_leaving = false;
    let mut last = Instant::now();
    loop {
        let is_idle = running.is_empty();
        tokio::select! {
            accepted = connection.accept() => {
                let Some(Ok((request, respond))) = accepted else {
                    return;
                };
                let (shared, target) = (Arc::clone(shared), target.clone());
                let (lanes, leave) = (Arc::clone(&lanes), leave.clone());
                let turns = Arc::clone(&turns);
                running.spawn(async move {
                    let _turn = turns.acquire().await;
                    let after = one(&shared, &lanes, number, target, request, respond).await;
                    if after == After::Leave {
                        leave.cancel();
                    }
                });
            }
            Some(_) = running.join_next() => last = Instant::now(),
            () = leave.cancelled(), if !is_leaving => {
                is_leaving = true;
                connection.graceful_shutdown();
            }
            () = sleep(RESTING), if is_idle => {
                lanes.close_idle();
                if last.elapsed() >= limits.idle {
                    connection.graceful_shutdown();
                    last = Instant::now();
                }
            }
        }
    }
}

/// Handles one stream.
async fn one(
    shared: &Arc<Shared>,
    lanes: &Lanes,
    number: u64,
    target: Target,
    request: Request<RecvStream>,
    respond: SendResponse<Bytes>,
) -> After {
    let mut browser = Browser::Http2(Http2::new(respond));
    let (head, input) = request.into_parts();
    let (Some(path), Some(authority), Some(scheme)) = (
        head.uri.path_and_query().map(ToString::to_string),
        head.uri.authority().map(ToString::to_string),
        head.uri.scheme_str(),
    ) else {
        shared.failed(number, Some(&target.host), &Problem::Unclear.into());
        return browser.fail(&Problem::Unclear.into()).await;
    };
    let mut fields = vec![
        Field::new(":method", head.method.as_str()),
        Field::new(":authority", authority),
        Field::new(":scheme", scheme),
        Field::new(":path", path.as_str()),
    ];
    fields.extend(
        head.headers
            .iter()
            .map(|(name, value)| Field::new(name.as_str(), value.as_bytes())),
    );
    let length = head
        .headers
        .get(http::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse().ok());
    let body = match read_body(shared, input, length).await {
        Ok(body) => body,
        Err(Some(problem)) => {
            shared.failed(number, Some(&target.host), &problem.into());
            return browser.fail(&problem.into()).await;
        }
        Err(None) => return After::Vanish,
    };
    let message = Http2Request {
        fields,
        body: body.bytes.into(),
        trailers: body.trailers,
    };
    let incoming = Incoming {
        connection: number,
        is_first: false,
        target,
        method: head.method.to_string(),
        path,
        message: Message::Http2(message),
        _memory: body.memory,
    };
    let after = run(shared, lanes, incoming, &mut browser).await;
    if after == After::Leave
        && let Browser::Http2(stream) = &mut browser
    {
        // The browser may send it again, and does so on a new connection.
        stream.reset(Reason::REFUSED_STREAM);
    }
    after
}

#[derive(Default)]
struct Body {
    bytes: Vec<u8>,
    trailers: Vec<Field>,
    memory: Option<OwnedSemaphorePermit>,
}

/// Reads a whole body. An error without a problem means that the client is gone.
async fn read_body(
    shared: &Shared,
    mut input: RecvStream,
    length: Option<usize>,
) -> Result<Body, Option<Problem>> {
    if input.is_end_stream() {
        return Ok(Body::default());
    }
    let limit = shared.settings.limits.request_bytes;
    let length = length.unwrap_or(limit);
    if length > limit {
        return Err(Some(Problem::TooLarge));
    }
    let mut body = Body {
        memory: shared.memory.take(length).await,
        ..Body::default()
    };
    while let Some(part) = timeout(BODY_TIME, input.data()).await.map_err(|_| None)? {
        let part = part.map_err(|_| None)?;
        if body.bytes.len().saturating_add(part.len()) > length {
            return Err(Some(Problem::TooLarge));
        }
        body.bytes.extend_from_slice(&part);
        // An error means that the stream is over, which the next read says.
        let _ = input.flow_control().release_capacity(part.len());
    }
    if let Some(trailers) = input.trailers().await.map_err(|_| None)? {
        body.trailers = trailers
            .iter()
            .map(|(name, value)| Field::new(name.as_str(), value.as_bytes()))
            .collect();
    }
    Ok(body)
}
