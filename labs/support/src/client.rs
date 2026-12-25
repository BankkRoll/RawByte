//! A small HTTP client for lab tests.
//!
//! It connects to loopback only, opens one connection per request, never follows redirects and
//! keeps cookies the way a test account needs them. A failed request panics, because in a test
//! that is the most useful result. [`Client::try_get`] and [`connect`] return errors instead.
#![allow(
    clippy::disallowed_types,
    clippy::expect_used,
    clippy::missing_panics_doc,
    reason = "a test client; it refuses every address that is not loopback"
)]

use std::{collections::BTreeMap, io, net::SocketAddr};

use axum::http::{HeaderMap, HeaderName, HeaderValue, Request, header};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
};

/// Opens a plain connection to a lab.
///
/// # Errors
///
/// Fails when the address is not loopback or nothing listens there.
pub async fn connect(
    address: SocketAddr,
) -> io::Result<impl AsyncRead + AsyncWrite + Send + Unpin + 'static> {
    if !address.ip().to_canonical().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "lab tests connect to loopback only",
        ));
    }
    TcpStream::connect(address).await
}

/// One test account's view of a lab: an address and its cookies.
#[derive(Clone, Debug)]
pub struct Client {
    address: SocketAddr,
    /// Cookies by name. Public so that a test can plant or replay one.
    pub cookies: BTreeMap<String, String>,
}

/// A complete response.
#[derive(Clone, Debug)]
pub struct Answer {
    /// Status code.
    pub status: u16,
    /// Headers in the order they arrived.
    pub headers: HeaderMap,
    /// Raw body.
    pub body: Bytes,
}

impl Answer {
    /// The body as text, with invalid bytes replaced.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The body as JSON, or null when it is something else.
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }

    /// A header as text, or an empty string.
    pub fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    /// Whether the body contains this text.
    pub fn contains(&self, text: &str) -> bool {
        self.text().contains(text)
    }
}

/// A request under construction.
#[derive(Debug)]
pub struct Draft<'a> {
    client: &'a mut Client,
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Client {
    /// Creates a client without cookies.
    pub const fn new(address: SocketAddr) -> Self {
        Self {
            address,
            cookies: BTreeMap::new(),
        }
    }

    /// Starts a request. The path may include a query, already encoded.
    pub fn request(&mut self, method: &str, path: &str) -> Draft<'_> {
        Draft {
            method: method.to_owned(),
            path: path.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
            client: self,
        }
    }

    /// Sends a GET request.
    pub async fn get(&mut self, path: &str) -> Answer {
        self.request("GET", path).send().await
    }

    /// Sends a GET request and returns a connection failure as an error.
    pub async fn try_get(&mut self, path: &str) -> io::Result<Answer> {
        self.request("GET", path).try_send().await
    }
}

impl Draft<'_> {
    /// Adds a header. `host` replaces the usual value.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Sets a JSON body.
    #[must_use]
    pub fn json(mut self, body: &serde_json::Value) -> Self {
        self.body = body.to_string().into_bytes();
        self.header("content-type", "application/json")
    }

    /// Sets a form body from names and plain values.
    #[must_use]
    pub fn form(mut self, fields: &[(&str, &str)]) -> Self {
        self.body = fields
            .iter()
            .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
            .collect::<Vec<_>>()
            .join("&")
            .into_bytes();
        self.header("content-type", "application/x-www-form-urlencoded")
    }

    /// Sends the request.
    pub async fn send(self) -> Answer {
        self.try_send().await.expect("the lab did not answer")
    }

    async fn try_send(self) -> io::Result<Answer> {
        let mut request = Request::builder()
            .method(self.method.as_str())
            .uri(self.path)
            .body(Full::new(Bytes::from(self.body)))
            .map_err(io::Error::other)?;
        let headers = request.headers_mut();
        for (name, value) in &self.headers {
            headers.append(
                HeaderName::try_from(name).map_err(io::Error::other)?,
                HeaderValue::from_str(value).map_err(io::Error::other)?,
            );
        }
        if !headers.contains_key(header::HOST) {
            let host = self.client.address.to_string();
            headers.insert(
                header::HOST,
                HeaderValue::from_str(&host).map_err(io::Error::other)?,
            );
        }
        if !self.client.cookies.is_empty() && !headers.contains_key(header::COOKIE) {
            let line = self
                .client
                .cookies
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join("; ");
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(&line).map_err(io::Error::other)?,
            );
        }

        let stream = connect(self.client.address).await?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(io::Error::other)?;
        let exchange = async {
            let (parts, body) = sender
                .send_request(request)
                .await
                .map_err(io::Error::other)?
                .into_parts();
            let body = body.collect().await.map_err(io::Error::other)?.to_bytes();
            drop(sender);
            io::Result::Ok((parts, body))
        };
        let (answer, _) = tokio::join!(exchange, connection);
        let (parts, body) = answer?;
        self.client.keep_cookies(&parts.headers);
        Ok(Answer {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body,
        })
    }
}

impl Client {
    fn keep_cookies(&mut self, headers: &HeaderMap) {
        for value in headers.get_all(header::SET_COOKIE) {
            let line = value.to_str().unwrap_or_default();
            let mut parts = line.split(';').map(str::trim);
            let Some((name, value)) = parts.next().and_then(|pair| pair.split_once('=')) else {
                continue;
            };
            if parts.any(|part| part.eq_ignore_ascii_case("max-age=0")) {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name.to_owned(), value.to_owned());
            }
        }
    }
}

/// Percent-encodes everything except letters, digits and `-._~`.
pub fn encode(text: &str) -> String {
    use std::fmt::Write as _;
    text.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::{connect, encode};

    #[tokio::test]
    async fn refuses_every_address_that_is_not_loopback() {
        for address in ["192.0.2.1:80", "[2001:db8::1]:80", "0.0.0.0:80"] {
            let error = connect(address.parse().unwrap()).await.err().unwrap();
            assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        }
    }

    #[test]
    fn encodes_reserved_characters() {
        assert_eq!(encode("a b&c='é"), "a%20b%26c%3D%27%C3%A9");
    }
}
