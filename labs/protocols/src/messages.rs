//! The app behind HTTP/2, HTTP/2 over TLS and HTTP/3.

use std::{convert::Infallible, sync::Arc};

use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::server::conn::http2;
use hyper_util::{
    rt::{TokioExecutor, TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use rawbyte_lab_support::listen::{Bound, Stream};
use rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use crate::answers::{Answers, Message, header_map};

const MAX_BODY_BYTES: usize = 1024 * 1024;

pub(crate) fn app(answers: Arc<Answers>) -> Router {
    Router::new()
        .route("/echo", post(|body: Bytes| async { body }))
        .fallback(answer)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(answers)
}

async fn answer(State(answers): State<Arc<Answers>>, request: Request) -> Response {
    answers
        .message
        .iter()
        .find(|m| request.method() == m.method.as_str() && request.uri().path() == m.path)
        .map_or_else(|| StatusCode::NOT_FOUND.into_response(), respond)
}

fn respond(message: &Message) -> Response {
    let body = Full::new(Bytes::from(message.full_body()));
    let body = if message.trailers.is_empty() {
        Body::new(body)
    } else {
        let trailers = header_map(&message.trailers);
        Body::new(body.with_trailers(async { Some(Ok::<_, Infallible>(trailers)) }))
    };
    let mut response = Response::new(body);
    *response.status_mut() = StatusCode::from_u16(message.status).unwrap_or_default();
    *response.headers_mut() = header_map(&message.headers);
    response
}

/// Serves HTTP/2 without TLS, for clients that know in advance that the server speaks it.
pub(crate) async fn serve_plain(bound: Bound, stop: CancellationToken, app: Router) {
    bound
        .serve(stop, move |stream| speak_http2(stream, app.clone()))
        .await;
}

pub(crate) async fn serve_tls(
    bound: Bound,
    stop: CancellationToken,
    app: Router,
    config: Arc<ServerConfig>,
) {
    let acceptor = TlsAcceptor::from(config);
    bound
        .serve(stop, move |stream| {
            let (acceptor, app) = (acceptor.clone(), app.clone());
            async move {
                if let Ok(stream) = acceptor.accept(stream).await {
                    speak_http2(stream, app).await;
                }
            }
        })
        .await;
}

async fn speak_http2(stream: impl Stream, app: Router) {
    // A failed connection is the client's to report. The server only moves on.
    let _ = http2::Builder::new(TokioExecutor::new())
        .timer(TokioTimer::new())
        .serve_connection(TokioIo::new(stream), TowerToHyperService::new(app))
        .await;
}
