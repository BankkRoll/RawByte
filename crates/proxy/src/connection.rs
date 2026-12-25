//! One connection of a browser that speaks HTTP/1.1.
//!
//! SECURITY: the listener accepts two forms of a request, `CONNECT host:port` and a full
//! `http://` URL. A browser sends neither to a website. So a page that finds this port, by its
//! address or by a name that leads here, gets an error and can neither use the proxy nor read
//! anything. After any such request the connection ends, so a body cannot hide a second one.

use std::{sync::Arc, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rawbyte_client::Message;
use rawbyte_gate::{Scheme, Target};
use tokio::time::timeout;

use crate::{
    Failure, Malformed, Problem,
    browser::{After, Browser, page},
    exchange::{Incoming, run},
    http1::{Framing, RequestHead, lists},
    secure,
    shared::{Lanes, Shared},
    wire::{ReadProblem, Stream, Wire},
};

/// The answer to `CONNECT`.
pub(crate) const CONNECTED: &[u8] = b"HTTP/1.1 200 Connected\r\n\r\n";

/// When unused connections to servers are closed.
pub(crate) const RESTING: Duration = Duration::from_secs(30);

/// What may be asked for on a connection.
pub(crate) enum Where {
    /// Any site, with a full URL.
    Anywhere,
    /// Only the server that the client named in `CONNECT`.
    Only(Target),
}

/// Serves a new connection of the listener until it ends.
pub(crate) async fn serve(shared: Arc<Shared>, stream: Box<dyn Stream>) {
    let number = shared.number();
    requests(&shared, number, Wire::new(stream), Where::Anywhere).await;
}

/// Reads requests one after the other. The next one is read after the answer to the current one is
/// complete, so pipelined requests keep their order.
pub(crate) async fn requests(shared: &Arc<Shared>, number: u64, mut wire: Wire, place: Where) {
    let lanes = Lanes::new(shared);
    let mut is_first = true;
    loop {
        if !wait(shared, &lanes, &mut wire).await {
            return;
        }
        let head = match read_head(shared, &mut wire).await {
            Ok(head) => head,
            Err(ReadProblem::Gone) => return,
            Err(problem) => return refuse(shared, number, wire, &place, problem_of(problem)).await,
        };
        if matches!(place, Where::Anywhere) {
            if !is_signed_in(shared, &head) {
                return refuse(shared, number, wire, &place, Problem::SignIn).await;
            }
            if head.method() == b"CONNECT" {
                // Boxed, because a captured connection comes back here with its requests.
                return Box::pin(secure::connect(shared, number, &head, wire)).await;
            }
        }
        let (target, path) = match destination(&head, &place) {
            Ok(found) => found,
            Err(problem) => return refuse(shared, number, wire, &place, problem).await,
        };
        let body = read_body(shared, &head, &mut wire).await;
        let (body, memory) = match body {
            Ok(body) => body,
            Err(ReadProblem::Gone) => return,
            Err(problem) => return refuse(shared, number, wire, &place, problem_of(problem)).await,
        };
        let mut message = head.for_server(&path);
        message.extend_from_slice(&body);
        drop(body);
        let mut browser = Browser::Http1 {
            wire: &mut wire,
            is_head_request: head.method() == b"HEAD",
            keeps_open: head.keeps_open(),
        };
        let incoming = Incoming {
            connection: number,
            is_first,
            target,
            method: String::from_utf8_lossy(head.method()).into_owned(),
            path,
            message: Message::Http1(message.into()),
            _memory: memory,
        };
        match run(shared, &lanes, incoming, &mut browser).await {
            After::KeepOpen => is_first = false,
            After::Close => return wire.close().await,
            After::Vanish | After::Leave => return,
        }
    }
}

/// Waits for a request, and closes unused connections to servers meanwhile.
async fn wait(shared: &Shared, lanes: &Lanes, wire: &mut Wire) -> bool {
    if let Ok(result) = timeout(RESTING, wire.ready()).await {
        return result.is_ok();
    }
    lanes.close_idle();
    let rest = shared.settings.limits.idle.saturating_sub(RESTING);
    matches!(timeout(rest, wire.ready()).await, Ok(Ok(())))
}

async fn read_head(shared: &Shared, wire: &mut Wire) -> Result<RequestHead, ReadProblem> {
    let raw = wire.head(shared.settings.limits.head_bytes).await?;
    RequestHead::parse(raw).map_err(ReadProblem::Malformed)
}

type Body = (Vec<u8>, Option<tokio::sync::OwnedSemaphorePermit>);

async fn read_body(
    shared: &Shared,
    head: &RequestHead,
    wire: &mut Wire,
) -> Result<Body, ReadProblem> {
    let limit = shared.settings.limits.request_bytes;
    let length = match head.framing {
        Framing::Length(0) => return Ok((Vec::new(), None)),
        Framing::Length(length) => usize::try_from(length)
            .ok()
            .filter(|length| *length <= limit)
            .ok_or(ReadProblem::TooLarge)?,
        Framing::Chunked | Framing::UntilClose => limit,
    };
    let memory = shared.memory.take(length).await;
    if head
        .values("expect")
        .any(|value| lists(value, "100-continue"))
    {
        wire.send(b"HTTP/1.1 100 Continue\r\n\r\n").await?;
    }
    Ok((wire.body(head.framing, limit).await?, memory))
}

const fn problem_of(problem: ReadProblem) -> Problem {
    match problem {
        ReadProblem::Gone => Problem::Closed,
        ReadProblem::Malformed(malformed) => Problem::Malformed(malformed),
        ReadProblem::TooLarge => Problem::TooLarge,
    }
}

async fn refuse(shared: &Shared, number: u64, mut wire: Wire, place: &Where, problem: Problem) {
    let host = match place {
        Where::Anywhere => None,
        Where::Only(target) => Some(&target.host),
    };
    shared.failed(number, host, &Failure::from(problem));
    if wire.send(&page(problem, false)).await.is_ok() {
        wire.close().await;
    }
}

fn is_signed_in(shared: &Shared, head: &RequestHead) -> bool {
    let Some(credential) = &shared.settings.credential else {
        return true;
    };
    let mut values = head.values("proxy-authorization");
    let (Some(value), None) = (values.next(), values.next()) else {
        return false;
    };
    let Some((scheme, encoded)) = value.split_at_checked(6) else {
        return false;
    };
    scheme.eq_ignore_ascii_case(b"basic ")
        && STANDARD
            .decode(encoded.trim_ascii())
            .is_ok_and(|decoded| credential.matches(&decoded))
}

/// Where a request goes, and the target for its server.
fn destination(head: &RequestHead, place: &Where) -> Result<(Target, String), Problem> {
    let unclear = Problem::Malformed(Malformed::RequestLine);
    let text = head.target();
    // A fragment never leaves a browser, and servers disagree on what it would mean.
    if text.contains('#') || head.method() == b"CONNECT" {
        return Err(unclear);
    }
    let is_options = head.method() == b"OPTIONS";
    match place {
        Where::Only(target) => {
            let is_fine = text.starts_with('/') || (is_options && text == "*");
            is_fine
                .then(|| (target.clone(), text.to_owned()))
                .ok_or(unclear)
        }
        Where::Anywhere => {
            if text.starts_with('/') || text == "*" {
                return Err(Problem::NotAWebsite);
            }
            let (target, path) = Target::from_url(text).map_err(|_| unclear)?;
            let is_http = text
                .get(..7)
                .is_some_and(|start| start.eq_ignore_ascii_case("http://"));
            if target.scheme != Scheme::Http || !is_http {
                return Err(unclear);
            }
            let has_path = text.get(7..).is_some_and(|rest| rest.contains(['/', '?']));
            if is_options && !has_path {
                return Ok((target, "*".to_owned()));
            }
            Ok((target, path))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Where, destination};
    use crate::{Problem, http1::RequestHead};

    fn head(line: &str) -> RequestHead {
        RequestHead::parse(format!("{line} HTTP/1.1\r\nHost: a.test\r\n\r\n").into()).unwrap()
    }

    #[test]
    fn only_a_full_url_names_a_site() {
        for (line, expected) in [
            ("GET http://a.test/x?y", Some(("http://a.test:80", "/x?y"))),
            ("GET HTTP://A.test:81", Some(("http://a.test:81", "/"))),
            ("GET http://a.test?y", Some(("http://a.test:80", "/?y"))),
            ("OPTIONS http://a.test", Some(("http://a.test:80", "*"))),
            ("OPTIONS http://a.test/", Some(("http://a.test:80", "/"))),
            ("GET /x", None),
            ("GET *", None),
            ("GET https://a.test/", None),
            ("GET ws://a.test/", None),
            ("GET a.test:80", None),
            ("GET http://user@a.test/", None),
            ("GET http://a.test/#x", None),
        ] {
            let found = destination(&head(line), &Where::Anywhere).ok();
            let found = found.map(|(target, path)| (target.to_string(), path));
            let expected = expected.map(|(target, path)| (target.to_owned(), path.to_owned()));
            assert_eq!(found, expected, "{line}");
        }
        assert_eq!(
            destination(&head("POST /"), &Where::Anywhere),
            Err(Problem::NotAWebsite)
        );
    }

    #[test]
    fn a_connection_stays_with_its_server() {
        let (target, _) = rawbyte_gate::Target::from_url("https://a.test").unwrap();
        let place = Where::Only(target);
        for (line, is_fine) in [
            ("GET /x", true),
            ("OPTIONS *", true),
            ("GET *", false),
            ("GET http://b.test/", false),
            ("CONNECT b.test:443", false),
        ] {
            assert_eq!(destination(&head(line), &place).is_ok(), is_fine, "{line}");
        }
    }
}
