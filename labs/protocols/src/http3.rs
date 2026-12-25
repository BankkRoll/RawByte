//! HTTP/3 in front of the same app as HTTP/2.

use std::sync::Arc;

use axum::{Router, body::Body, http::Request, response::Response};
use bytes::{Buf, Bytes, BytesMut};
use h3::server::RequestResolver;
use http_body_util::BodyExt;
use hyper_util::service::TowerToHyperService;
use quinn::{Endpoint, crypto::rustls::QuicServerConfig};
use rawbyte_lab_support::{LabError, Options};
use rustls::ServerConfig;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

const MAX_BODY_BYTES: usize = 1024 * 1024;

type Failure = Box<dyn std::error::Error + Send + Sync>;

pub(crate) fn bind(options: &Options, tls: Arc<ServerConfig>) -> Result<Endpoint, LabError> {
    let address = options.checked_address()?;
    let tls = QuicServerConfig::try_from(tls).map_err(LabError::setup)?;
    let config = quinn::ServerConfig::with_crypto(Arc::new(tls));
    Endpoint::server(config, address).map_err(|source| LabError::Listen { address, source })
}

pub(crate) async fn serve(endpoint: Endpoint, stop: CancellationToken, app: Router) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            Some(_) = connections.join_next() => {}
            incoming = endpoint.accept() => match incoming {
                Some(incoming) => {
                    connections.spawn(speak_http3(incoming, app.clone()));
                }
                None => break,
            },
        }
    }
    endpoint.close(0_u32.into(), b"the lab stopped");
}

async fn speak_http3(incoming: quinn::Incoming, app: Router) -> Result<(), Failure> {
    let connection = h3_quinn::Connection::new(incoming.await?);
    let mut connection = h3::server::Connection::<_, Bytes>::new(connection).await?;
    let mut requests = JoinSet::new();
    loop {
        tokio::select! {
            Some(_) = requests.join_next() => {}
            accepted = connection.accept() => match accepted? {
                Some(resolver) => {
                    requests.spawn(answer(resolver, app.clone()));
                }
                None => break,
            },
        }
    }
    while requests.join_next().await.is_some() {}
    Ok(())
}

async fn answer(
    resolver: RequestResolver<h3_quinn::Connection, Bytes>,
    app: Router,
) -> Result<(), Failure> {
    let (request, mut stream) = resolver.resolve_request().await?;
    let mut body = BytesMut::new();
    while let Some(mut part) = stream.recv_data().await? {
        if body.len().saturating_add(part.remaining()) > MAX_BODY_BYTES {
            return Err("the request body is too large".into());
        }
        let length = part.remaining();
        body.extend_from_slice(&part.copy_to_bytes(length));
    }
    let request: Request<Body> = request.map(|()| Body::from(body.freeze()));
    let response: Response =
        hyper::service::Service::call(&TowerToHyperService::new(app), request).await?;
    let (parts, mut body) = response.into_parts();
    stream
        .send_response(Response::from_parts(parts, ()))
        .await?;
    while let Some(frame) = body.frame().await {
        match frame?.into_data() {
            Ok(data) => stream.send_data(data).await?,
            Err(frame) => {
                if let Ok(trailers) = frame.into_trailers() {
                    stream.send_trailers(trailers).await?;
                }
            }
        }
    }
    stream.finish().await?;
    Ok(())
}
