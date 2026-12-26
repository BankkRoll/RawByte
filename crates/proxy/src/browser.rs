//! The way back to the browser, over HTTP/1.1 or one HTTP/2 stream.

use std::{future::poll_fn, io, time::Duration};

use bytes::Bytes;
use h2::{Reason, SendStream, server::SendResponse};
use http::{HeaderMap, HeaderName, HeaderValue, Response, StatusCode};
use rawbyte_client::Field;
use tokio::time::timeout;

use crate::{
    Failure, Piece, Problem, Reply,
    split::{Part, Splitter},
    wire::Wire,
};

/// Time without progress while a client reads nothing.
const WRITE_TIME: Duration = Duration::from_secs(300);

/// Whether the browser's connection can carry another request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    KeepOpen,
    Close,
    /// The connection ends without an answer, so that the browser repeats the request itself.
    Vanish,
    /// The same, because the host left the scope and needs a tunnel now.
    Leave,
}

/// One request's way back.
pub(crate) enum Browser<'a> {
    Http1 {
        wire: &'a mut Wire,
        is_head_request: bool,
        /// Whether the client wants to go on afterwards.
        keeps_open: bool,
    },
    Http2(Http2),
}

/// An HTTP/2 stream.
pub(crate) struct Http2 {
    respond: SendResponse<Bytes>,
    stream: Option<SendStream<Bytes>>,
    is_over: bool,
}

impl Http2 {
    pub(crate) const fn new(respond: SendResponse<Bytes>) -> Self {
        Self {
            respond,
            stream: None,
            is_over: false,
        }
    }

    pub(crate) fn reset(&mut self, reason: Reason) {
        match &mut self.stream {
            Some(stream) => stream.send_reset(reason),
            None => self.respond.send_reset(reason),
        }
        self.is_over = true;
    }

    async fn send(&mut self, piece: Piece) -> Result<(), h2::Error> {
        match piece {
            Piece::Fields(fields) => {
                let response = response(fields).ok_or(Reason::INTERNAL_ERROR)?;
                if response.status().is_informational() {
                    return self.respond.send_informational(response);
                }
                self.stream = Some(self.respond.send_response(response, false)?);
            }
            Piece::Trailers(fields) => {
                let mut trailers = HeaderMap::new();
                for field in fields {
                    let (name, value) = field_of(&field).ok_or(Reason::INTERNAL_ERROR)?;
                    trailers.append(name, value);
                }
                if let Some(stream) = &mut self.stream {
                    stream.send_trailers(trailers)?;
                    self.is_over = true;
                }
            }
            Piece::Head(mut bytes) | Piece::Body(mut bytes) => {
                let Some(stream) = &mut self.stream else {
                    return Ok(());
                };
                while !bytes.is_empty() {
                    stream.reserve_capacity(bytes.len());
                    // SECURITY: a client that opens no window must not make this grow, so wait.
                    let ready = match stream.capacity() {
                        0 => poll_fn(|cx| stream.poll_capacity(cx)).await,
                        ready => Some(Ok(ready)),
                    };
                    let ready = ready.ok_or(Reason::CANCEL)??;
                    let part = bytes.split_to(ready.min(bytes.len()));
                    stream.send_data(part, false)?;
                }
            }
        }
        Ok(())
    }
}

fn field_of(field: &Field) -> Option<(HeaderName, HeaderValue)> {
    let name = HeaderName::from_bytes(&field.name).ok()?;
    Some((name, HeaderValue::from_bytes(&field.value).ok()?))
}

fn response(fields: Vec<Field>) -> Option<Response<()>> {
    let mut response = Response::new(());
    for field in fields {
        if field.is(":status") {
            *response.status_mut() = StatusCode::from_bytes(&field.value).ok()?;
        } else {
            let (name, value) = field_of(&field)?;
            response.headers_mut().append(name, value);
        }
    }
    Some(response)
}

impl Browser<'_> {
    pub(crate) const fn is_http2(&self) -> bool {
        matches!(self, Self::Http2(_))
    }

    /// Returns when the client no longer wants the answer.
    pub(crate) async fn gone(&mut self) {
        match self {
            Self::Http1 { wire, .. } => wire.gone().await,
            Self::Http2(Http2 {
                stream: Some(stream),
                ..
            }) => {
                let _ = poll_fn(|cx| stream.poll_reset(cx)).await;
            }
            Self::Http2(http2) => {
                let _ = poll_fn(|cx| http2.respond.poll_reset(cx)).await;
            }
        }
    }

    /// Waits for the next part of a body that is still arriving. False if the client is gone.
    pub(crate) async fn has_more(&mut self) -> bool {
        match self {
            Self::Http1 { wire, .. } => wire.ready().await.is_ok(),
            Self::Http2(_) => false,
        }
    }

    /// The next part of that body.
    pub(crate) fn part(&mut self, most: u64) -> Vec<u8> {
        match self {
            Self::Http1 { wire, .. } => wire.part(most),
            Self::Http2(_) => Vec::new(),
        }
    }

    /// Says how the request was sent. If someone changed `HEAD` into another method or the other way
    /// round, the browser finds the end of the answer elsewhere.
    pub(crate) fn answers(&mut self, is_head: bool) {
        if let Self::Http1 {
            is_head_request,
            keeps_open,
            ..
        } = self
        {
            *keeps_open &= *is_head_request == is_head;
        }
    }

    /// Passes a piece on. It returns after the client's connection took it.
    pub(crate) async fn send(&mut self, piece: Piece) -> io::Result<()> {
        match self {
            // SECURITY: a browser reads no body after `HEAD`, so these bytes would become the
            // answer to its next request, which can be for another site.
            Self::Http1 {
                is_head_request: true,
                ..
            } if matches!(piece, Piece::Body(_)) => Ok(()),
            Self::Http1 { wire, .. } => match piece {
                Piece::Head(bytes) | Piece::Body(bytes) => wire.send(&bytes).await,
                Piece::Fields(_) | Piece::Trailers(_) => Err(io::ErrorKind::InvalidData.into()),
            },
            Self::Http2(http2) => match timeout(WRITE_TIME, http2.send(piece)).await {
                Ok(result) => result.map_err(io::Error::other),
                Err(_) => Err(io::ErrorKind::TimedOut.into()),
            },
        }
    }

    /// Marks the end of a complete answer. `is_clear` says that an HTTP/1.1 client finds its end
    /// without the end of the connection.
    pub(crate) fn finish(&mut self, is_clear: bool) -> After {
        match self {
            Self::Http1 { keeps_open, .. } if *keeps_open && is_clear => After::KeepOpen,
            Self::Http1 { .. } => After::Close,
            Self::Http2(http2) => {
                if let Some(stream) = http2.stream.as_mut().filter(|_| !http2.is_over) {
                    // An error means that the client is gone.
                    let _ = stream.send_data(Bytes::new(), true);
                }
                http2.is_over = true;
                After::KeepOpen
            }
        }
    }

    /// Ends an answer that is not complete, so that the client notices it.
    pub(crate) fn abort(&mut self) -> After {
        if let Self::Http2(http2) = self {
            http2.reset(Reason::INTERNAL_ERROR);
            return After::KeepOpen;
        }
        After::Vanish
    }

    /// Sends a complete answer that a person wrote or approved.
    pub(crate) async fn reply(&mut self, reply: Reply) -> io::Result<After> {
        match (reply, &mut *self) {
            (
                Reply::Http1(bytes),
                Self::Http1 {
                    is_head_request, ..
                },
            ) => {
                let mut splitter = Splitter::new(*is_head_request, usize::MAX);
                let mut rest = Bytes::from(bytes.clone());
                let is_read = splitter.feed(&mut rest).is_ok();
                // SECURITY: bytes behind the end would look like the answer to the next request,
                // which the browser may already have sent.
                let end = if is_read {
                    bytes.len().saturating_sub(rest.len())
                } else {
                    bytes.len()
                };
                let is_clear = is_read && rest.is_empty() && splitter.keeps_open();
                let mut bytes = Bytes::from(bytes);
                bytes.truncate(end);
                self.send(Piece::Head(bytes)).await?;
                Ok(self.finish(is_clear))
            }
            (
                Reply::Http2 {
                    fields,
                    body,
                    trailers,
                },
                Self::Http2(_),
            ) => {
                self.send(Piece::Fields(fields)).await?;
                self.send(Piece::Body(body.into())).await?;
                if !trailers.is_empty() {
                    self.send(Piece::Trailers(trailers)).await?;
                }
                Ok(self.finish(true))
            }
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    /// Answers with an error page.
    pub(crate) async fn fail(&mut self, failure: &Failure) -> After {
        let result = match self {
            Self::Http1 {
                wire,
                is_head_request,
                ..
            } => wire.send(&page(failure.problem, *is_head_request)).await,
            Self::Http2(_) => {
                let (text, fields) = (text(failure.problem), headers(failure.problem));
                let status = failure.problem.status().to_string();
                let mut all = vec![Field::new(":status", status)];
                all.extend(
                    fields.map(|(name, value)| Field::new(name.to_ascii_lowercase(), value)),
                );
                let reply = Reply::Http2 {
                    fields: all,
                    body: text.into(),
                    trailers: Vec::new(),
                };
                return self.reply(reply).await.unwrap_or(After::Close);
            }
        };
        // Either way this connection ends.
        let _ = result;
        After::Close
    }
}

/// SECURITY: a website can read this page if it asked for its own address. So it contains no
/// script, nothing from the request, no scope rule and no detail. Those are shown in Rawbyte.
/// Without a header that shares it, no other website can read it.
fn headers(problem: Problem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let fixed = [
        ("Content-Type", "text/html; charset=utf-8"),
        ("Cache-Control", "no-store"),
        (
            "Content-Security-Policy",
            "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
    ];
    let sign_in = (problem == Problem::SignIn).then_some((
        "Proxy-Authenticate",
        "Basic realm=\"Rawbyte\", charset=\"UTF-8\"",
    ));
    fixed.into_iter().chain(sign_in)
}

fn text(problem: Problem) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Rawbyte</title><h1>Rawbyte could not load this</h1><p>Cause: {problem}.</p><p>What to do: {}</p><p>Rawbyte shows the details.</p></html>\n",
        problem.next_step()
    )
}

/// A complete HTTP/1.1 answer that ends the connection.
pub(crate) fn page(problem: Problem, is_head_request: bool) -> Vec<u8> {
    let text = text(problem);
    let status = problem.status();
    let mut page = format!(
        "HTTP/1.1 {status} Rawbyte\r\nContent-Length: {}\r\n",
        text.len()
    );
    for (name, value) in headers(problem) {
        page.extend([name, ": ", value, "\r\n"]);
    }
    page.push_str("Connection: close\r\n\r\n");
    if !is_head_request {
        page.push_str(&text);
    }
    page.into()
}

/// The pieces of an answer from an HTTP/1.1 server, with interim ones apart.
pub(crate) fn pieces(parts: Vec<Part>) -> impl Iterator<Item = (Option<u16>, Piece)> {
    parts.into_iter().map(|part| match part {
        Part::Interim(status, piece) => (Some(status), piece),
        Part::Head(piece) | Part::Body(piece) => (None, piece),
    })
}

#[cfg(test)]
mod tests {
    use super::page;
    use crate::Problem;

    #[test]
    fn pages_cannot_be_used_by_a_website() {
        for problem in [Problem::Outside, Problem::NotAWebsite, Problem::SignIn] {
            let page = String::from_utf8(page(problem, false)).unwrap();
            let lower = page.to_ascii_lowercase();
            assert!(!lower.contains("access-control"), "{page}");
            assert!(!lower.contains("<script"), "{page}");
            assert!(page.contains("default-src 'none'"), "{page}");
            assert!(page.contains("nosniff"), "{page}");
            assert!(page.contains("no-store"), "{page}");
            assert!(page.contains(problem.next_step()), "{page}");
            assert_eq!(
                page.contains("Proxy-Authenticate"),
                problem == Problem::SignIn
            );
        }
    }
}
