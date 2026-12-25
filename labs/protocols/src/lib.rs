//! Servers with exact answers, for tests of the proxy and the request client.
//!
//! What each server sends is written in `answers.toml`, which tests read too. This lab has no
//! planted weakness, so both modes behave the same.
//!
//! - [`answers`]: the table of expected bytes and messages
//! - `http1`: a hand-written HTTP/1.1 server, because a framework would tidy up the odd bytes
//! - `messages`: the shared app behind HTTP/2, HTTP/2 over TLS and HTTP/3
//! - `web`: WebSocket and server-sent events
//! - `grpc`: a gRPC service
//! - `webtransport`: echo over streams and datagrams
//! - `certificate`: a throwaway certificate for each start

pub mod answers;
mod certificate;
mod grpc;
mod http1;
mod http3;
mod messages;
mod web;
mod webtransport;

use std::sync::Arc;

use rawbyte_lab_support::{
    LabError, Manifest, Options, Running, guard::HostGuard, listen, manifest::ManifestError,
};

use crate::{answers::Answers, certificate::Certificate};

/// The text of `lab.toml`.
pub const MANIFEST: &str = include_str!("../lab.toml");

/// Reads how to start and reset the lab.
pub fn manifest() -> Result<Manifest, ManifestError> {
    Manifest::parse(MANIFEST)
}

/// Starts every server. The port from the options goes to HTTP/1.1; the others pick a free one.
pub async fn start(options: &Options) -> Result<Running, LabError> {
    let answers = Arc::new(Answers::load().map_err(LabError::setup)?);
    let certificate = Certificate::generate()?;
    let any_port = Options {
        port: 0,
        ..*options
    };

    let bound = listen::bind(options).await?;
    let mut running = Running::new(bound.address);
    let stop = running.stopping();

    let url = format!("http://{}", bound.address);
    running.add(
        "http1",
        url,
        http1::serve(bound, stop.clone(), Arc::clone(&answers)),
    );

    let bound = listen::bind(&any_port).await?;
    let app = web::app(Arc::clone(&answers), stop.clone(), running.tasks());
    running.add_web("web", bound, app);

    let bound = listen::bind(&any_port).await?;
    let app = HostGuard::new(bound.address).protect(messages::app(Arc::clone(&answers)));
    let url = format!("http://{}", bound.address);
    running.add(
        "http2",
        url,
        messages::serve_plain(bound, stop.clone(), app),
    );

    let bound = listen::bind(&any_port).await?;
    let app = HostGuard::new(bound.address).protect(messages::app(Arc::clone(&answers)));
    let url = format!("https://{}", bound.address);
    let tls = certificate.server_config(b"h2")?;
    running.add(
        "http2_tls",
        url,
        messages::serve_tls(bound, stop.clone(), app, tls),
    );

    let bound = listen::bind(&any_port).await?;
    let app = HostGuard::new(bound.address).protect(grpc::app());
    let url = format!("http://{}", bound.address);
    running.add("grpc", url, messages::serve_plain(bound, stop.clone(), app));

    let endpoint = http3::bind(&any_port, certificate.server_config(b"h3")?)?;
    let address = endpoint.local_addr().map_err(LabError::setup)?;
    let app = HostGuard::new(address).protect(messages::app(answers));
    let url = format!("https://{address}");
    running.add("http3", url, http3::serve(endpoint, stop.clone(), app));

    let endpoint = webtransport::bind(&any_port, &certificate)?;
    let address = endpoint.local_addr().map_err(LabError::setup)?;
    let url = format!("https://{address}{}", webtransport::PATH);
    running.add(
        "webtransport",
        url,
        webtransport::serve(endpoint, address, stop),
    );

    running.add_detail("certificate_pem", certificate.pem.clone());
    running.add_detail("certificate_sha256", certificate.sha256()?);
    Ok(running)
}
