//! One connection of a browser that speaks HTTP/2.
//!
//! The `h2` crate reads the frames. Two things are lost by that: the order of the pseudo-headers,
//! and the position of a repeated header among others. Its limits against floods of resets, empty
//! frames, settings and continuation frames apply, and header blocks are limited here.

use std::{sync::Arc, time::Duration};

use bytes::Bytes;
use h2::{Reason, RecvStream};
use http::Request;
use rawbyte_client::{Field, Http2Request, Message};
use rawbyte_gate::Target;
use tokio::{
    sync::Semaphore,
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
    shares::Account,
    wire::{BodyClock, Stream},
};

/// Bytes in flight per stream. The window of the connection has room for all open streams, or those
/// that wait for their turn would block the ones that have it.
const WINDOW: u32 = 64 * 1024;

/// Largest window that HTTP/2 allows.
const MOST_WINDOW: u32 = 0x7fff_ffff;

/// Streams that a client may open. Several clients assume this many before they know the limit, and
/// treat a refused stream as a failure, so further requests wait here instead.
const OPEN: u32 = 100;

/// Serves the connection until it ends.
pub(crate) async fn serve(shared: &Arc<Shared>, number: u64, target: Target, stream: impl Stream) {
    let limits = &shared.settings.limits;
    let open = limits.streams.max(OPEN);
    let handshake = h2::server::Builder::new()
        .max_concurrent_streams(open)
        .max_header_list_size(u32::try_from(limits.head_bytes).unwrap_or(u32::MAX))
        .initial_window_size(WINDOW)
        .initial_connection_window_size(open.saturating_mul(WINDOW).min(MOST_WINDOW))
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
                    let mut browser = Browser::Http2(Http2::new(respond));
                    let _turn = tokio::select! {
                        biased;
                        // Without this, cancelled streams would wait here in any number.
                        () = browser.gone() => return,
                        turn = turns.acquire() => turn,
                    };
                    let after = one(&shared, &lanes, number, target, request, browser).await;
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
    mut browser: Browser<'_>,
) -> After {
    let (head, input) = request.into_parts();
    let (Some(path), Some(authority), Some(scheme)) = (
        head.uri.path_and_query().map(ToString::to_string),
        head.uri.authority().map(ToString::to_string),
        head.uri.scheme_str(),
    ) else {
        let failure = Problem::Unclear.into();
        shared.failed(number, Some(&target), &failure).await;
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
    let mut account = shared.shares.upload(&target.host, &lanes.share);
    let body = tokio::select! {
        biased;
        () = browser.gone() => return After::Vanish,
        body = read_body(shared, input, length, &mut account) => body,
    };
    let body = match body {
        Ok(body) => body,
        Err(Some(problem)) => {
            shared.failed(number, Some(&target), &problem.into()).await;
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
        upload: 0,
        _memory: account,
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
}

/// Reads a whole body. An error without a problem means that the client is gone.
async fn read_body(
    shared: &Shared,
    mut input: RecvStream,
    length: Option<usize>,
    account: &mut Account,
) -> Result<Body, Option<Problem>> {
    if input.is_end_stream() {
        return Ok(Body::default());
    }
    let limit = shared.settings.limits.request_bytes;
    let length = length.unwrap_or(limit);
    if length > limit {
        return Err(Some(Problem::TooLarge));
    }
    let mut body = Body::default();
    let mut clock = BodyClock::new();
    while let Some(part) = clock.next(input.data()).await.ok_or(None)? {
        let part = part.map_err(|_| None)?;
        let size = body.bytes.len().saturating_add(part.len());
        if size > length {
            return Err(Some(Problem::TooLarge));
        }
        // The window opens after this, so a client that sends faster has to wait.
        account.reach(size).await.map_err(Some)?;
        body.bytes.extend_from_slice(&part);
        // An error means that the stream is over, which the next read says.
        let _ = input.flow_control().release_capacity(part.len());
    }
    let trailers = clock.next(input.trailers()).await.ok_or(None)?;
    if let Some(trailers) = trailers.map_err(|_| None)? {
        body.trailers = trailers
            .iter()
            .map(|(name, value)| Field::new(name.as_str(), value.as_bytes()))
            .collect();
    }
    account.complete();
    Ok(body)
}
