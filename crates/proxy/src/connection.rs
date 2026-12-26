//! One connection of a browser that speaks HTTP/1.1.
//!
//! SECURITY: the listener accepts two forms of a request, `CONNECT host:port` and a full
//! `http://` URL. A browser sends neither to a website. So a page that finds this port, by its
//! address or by a name that leads here, gets an error and can neither use the proxy nor read
//! anything. After any such request the connection ends, so a body cannot hide a second one.

use std::{sync::Arc, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rawbyte_client::{Message, upload_length};
use rawbyte_gate::{Scheme, Target};
use tokio::{sync::OwnedSemaphorePermit, time::timeout};

use crate::{
    Failure, Malformed, Mode, Problem,
    browser::{After, Browser, page},
    exchange::{Incoming, run},
    http1::{Framing, RequestHead, lists},
    reverse,
    secure::{self, Greeting},
    shared::{Lanes, Shared},
    shares::Account,
    socks,
    wire::{ReadProblem, Stream, Wire},
};

/// When unused connections to servers are closed.
pub(crate) const RESTING: Duration = Duration::from_secs(30);

/// What may be asked for on a connection.
pub(crate) enum Where {
    /// Any site, with a full URL.
    Anywhere,
    /// Only the server that the client named for its connection.
    Only(Target),
    /// Only the site that the listener stands for.
    Reverse(Target),
}

/// Time for a client to sign in. A browser that opens a connection early opens another one later.
const SIGN_IN: Duration = Duration::from_secs(5);

/// Serves a new connection of the listener until it ends. `place` counts it until then.
pub(crate) async fn serve(
    shared: Arc<Shared>,
    stream: Box<dyn Stream>,
    mut place: OwnedSemaphorePermit,
) {
    let number = shared.number();
    let mut wire = Wire::new(stream);
    if shared.settings.mode == Mode::Socks5 {
        return socks5(&shared, number, wire, place).await;
    }
    if let Mode::Transparent { tls_port } = shared.settings.mode {
        return transparent(&shared, number, tls_port, wire).await;
    }
    if shared.settings.credential.is_some() {
        let head = wire.has_head(shared.settings.limits.head_bytes);
        if timeout(SIGN_IN, head).await != Ok(true) {
            return;
        }
        let head = read_head(&shared, &mut Wire::with(wire.pending())).await;
        if head.is_ok_and(|head| is_signed_in(&shared, &head)) {
            let Ok(lasting) = Arc::clone(&shared.connections).acquire_owned().await else {
                return;
            };
            place = lasting;
        }
        // Any other request is refused below, which ends the connection.
    }
    if let Mode::Reverse(target) = &shared.settings.mode {
        secure::reverse(&shared, number, target.clone(), wire).await;
    } else {
        requests(&shared, number, wire, Where::Anywhere).await;
    }
    drop(place);
}

async fn socks5(
    shared: &Arc<Shared>,
    number: u64,
    mut wire: Wire,
    mut place: OwnedSemaphorePermit,
) {
    let credential = shared.settings.credential.as_ref();
    let target = match timeout(SIGN_IN, socks::greet(&mut wire, credential)).await {
        Err(_) => return,
        Ok(Err(failure)) => {
            shared.failed(number, None, &failure).await;
            return wire.close().await;
        }
        Ok(Ok(target)) => target,
    };
    if credential.is_some() {
        let Ok(lasting) = Arc::clone(&shared.connections).acquire_owned().await else {
            return;
        };
        place = lasting;
    }
    secure::connect(shared, number, target, Greeting::Socks5, wire).await;
    drop(place);
}

async fn transparent(shared: &Arc<Shared>, number: u64, tls_port: u16, mut wire: Wire) {
    if !matches!(
        timeout(shared.settings.limits.idle, wire.ready()).await,
        Ok(Ok(()))
    ) {
        return;
    }
    let Some(target) = secure::named_by_client(shared, tls_port, &mut wire).await else {
        // SECURITY: the only other source would be the address that the system redirected, and a
        // guess could send the connection to a server that nobody asked for.
        let failure = Failure {
            problem: Problem::ClientProtocol,
            evidence: "the connection names no host, so nobody knows where it should go".into(),
        };
        return shared.failed(number, None, &failure).await;
    };
    secure::connect(shared, number, target, Greeting::Unaware, wire).await;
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
        if !matches!(place, Where::Only(_)) && !is_signed_in(shared, &head) {
            return refuse(shared, number, wire, &place, Problem::SignIn).await;
        }
        if matches!(place, Where::Anywhere) && head.method() == b"CONNECT" {
            let Some(target) = secure::target_of(head.target()) else {
                let problem = Problem::Malformed(Malformed::RequestLine);
                return refuse(shared, number, wire, &place, problem).await;
            };
            // Boxed, because a captured connection comes back here with its requests.
            let connection = secure::connect(shared, number, target, Greeting::Http, wire);
            return Box::pin(connection).await;
        }
        if let Where::Reverse(target) = &place
            && !reverse::is_meant(&head, shared.address, target)
        {
            return refuse(shared, number, wire, &place, Problem::ForeignPage).await;
        }
        let (target, path) = match destination(&head, &place) {
            Ok(found) => found,
            Err(problem) => return refuse(shared, number, wire, &place, problem).await,
        };
        // A connection for one server was counted when it was opened.
        let line = match place {
            Where::Anywhere | Where::Reverse(_) => shared.shares.line(&target.host).map(Some),
            Where::Only(_) => Ok(None),
        };
        let _line = match line {
            Ok(line) => line,
            Err(problem) => return refuse(shared, number, wire, &place, problem).await,
        };
        let mut account = shared.shares.upload(&target.host, &lanes.share);
        let mut message = match &place {
            Where::Reverse(target) => head.for_server_as(&path, &reverse::host_header(target)),
            _ => head.for_server(&path),
        };
        let upload = upload_of(shared, &message);
        let body = if upload > 0 {
            invite(&head, &mut wire).await.map(|()| Vec::new())
        } else {
            read_body(shared, &head, &mut wire, &mut account).await
        };
        match body {
            Ok(body) => message.extend_from_slice(&body),
            Err(ReadProblem::Gone) => return,
            Err(problem) => return refuse(shared, number, wire, &place, problem_of(problem)).await,
        }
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
            upload,
            _memory: account,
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

pub(crate) async fn read_head(
    shared: &Shared,
    wire: &mut Wire,
) -> Result<RequestHead, ReadProblem> {
    let raw = wire.head(shared.settings.limits.head_bytes).await?;
    RequestHead::parse(raw).map_err(ReadProblem::Malformed)
}

async fn read_body(
    shared: &Shared,
    head: &RequestHead,
    wire: &mut Wire,
    account: &mut Account,
) -> Result<Vec<u8>, ReadProblem> {
    let limit = shared.settings.limits.request_bytes;
    if let Framing::Length(length) = head.framing {
        if length == 0 {
            return Ok(Vec::new());
        }
        if !usize::try_from(length).is_ok_and(|length| length <= limit) {
            return Err(ReadProblem::TooLarge);
        }
    }
    invite(head, wire).await?;
    wire.body(head.framing, limit, account).await
}

/// Asks for the body if the client waits for that.
async fn invite(head: &RequestHead, wire: &mut Wire) -> Result<(), ReadProblem> {
    if head
        .values("expect")
        .any(|value| lists(value, "100-continue"))
    {
        wire.send(b"HTTP/1.1 100 Continue\r\n\r\n").await?;
    }
    Ok(())
}

/// The length of the body that follows this head, if it is too large for the memory but can be
/// sent while it arrives. Otherwise zero.
fn upload_of(shared: &Shared, head: &[u8]) -> u64 {
    let limits = &shared.settings.limits;
    let kept = u64::try_from(limits.request_bytes).unwrap_or(u64::MAX);
    upload_length(head)
        .filter(|length| *length > kept && *length <= limits.upload_bytes)
        .unwrap_or(0)
}

const fn problem_of(problem: ReadProblem) -> Problem {
    match problem {
        ReadProblem::Gone => Problem::Closed,
        ReadProblem::Malformed(malformed) => Problem::Malformed(malformed),
        ReadProblem::TooLarge => Problem::TooLarge,
        ReadProblem::Busy => Problem::Busy,
    }
}

async fn refuse(shared: &Shared, number: u64, mut wire: Wire, place: &Where, problem: Problem) {
    let target = match place {
        Where::Anywhere => None,
        Where::Only(target) | Where::Reverse(target) => Some(target),
    };
    let failure = Failure::from(problem);
    shared.failed(number, target, &failure).await;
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
        Where::Only(target) | Where::Reverse(target) => {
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
