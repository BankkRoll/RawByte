//! HTTP/2 on both sides.

use std::{future::poll_fn, sync::Arc, time::Duration};

use bytes::Bytes;
use h2::{Reason, client::SendRequest};
use http::{HeaderMap, Method, Request, Response};
use rawbyte_client::{Field, Message};
use rawbyte_proxy::{
    Action, Content, Outcome, OutsideReason, Part, Piece, Problem, Reply, Switches,
};
use tokio::{io::AsyncReadExt, sync::Mutex};

use crate::support::{Certificate, Plan, Server, World, eventually, soon};

/// What a server saw of each request: method, path, headers, body and trailers.
type Seen = Arc<Mutex<Vec<(Request<()>, Vec<u8>, Option<HeaderMap>)>>>;

/// Answers every request with its path, and with trailers. `/slow` never ends, and `/reset` fails
/// after a part.
async fn server(certificate: &Certificate) -> (Server, Seen) {
    let seen = Seen::default();
    let all = Arc::clone(&seen);
    let config = certificate.server(&[b"h2"]);
    let server = Server::run(Some(config), move |peer| {
        let all = Arc::clone(&all);
        async move {
            let Ok(mut connection) = h2::server::handshake(peer.stream).await else {
                return;
            };
            while let Some(Ok((request, mut respond))) = connection.accept().await {
                let all = Arc::clone(&all);
                tokio::spawn(async move {
                    let (head, mut input) = request.into_parts();
                    let path = head.uri.path().to_owned();
                    let mut body = Vec::new();
                    while let Some(Ok(part)) = input.data().await {
                        body.extend_from_slice(&part);
                        let _ = input.flow_control().release_capacity(part.len());
                    }
                    let trailers = input.trailers().await.unwrap_or(None);
                    let request = Request::from_parts(head, ());
                    all.lock().await.push((request, body, trailers));
                    let answer = Response::builder()
                        .header("x-one", "1")
                        .header("x-one", "2")
                        .body(())
                        .unwrap();
                    let mut output = respond.send_response(answer, false).unwrap();
                    output.send_data(path.clone().into(), false).unwrap();
                    match path.as_str() {
                        "/slow" => {
                            let _ = poll_fn(|cx| output.poll_reset(cx)).await;
                        }
                        "/reset" => {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            output.send_reset(Reason::INTERNAL_ERROR);
                        }
                        _ => {
                            let mut trailers = HeaderMap::new();
                            trailers.insert("x-sum", "9".parse().unwrap());
                            let _ = output.send_trailers(trailers);
                        }
                    }
                });
            }
        }
    })
    .await;
    (server, seen)
}

async fn open(world: &World, port: u16) -> SendRequest<Bytes> {
    let browser = world
        .secure("a.localhost", port, &[b"h2", b"http/1.1"])
        .await;
    assert_eq!(browser.protocol.as_deref(), Some(&b"h2"[..]));
    let (client, connection) = h2::client::handshake(browser.tab.stream).await.unwrap();
    tokio::spawn(connection);
    client
}

fn get(port: u16, path: &str) -> Request<()> {
    Request::get(format!("https://a.localhost:{port}{path}"))
        .body(())
        .unwrap()
}

pub(crate) async fn answer(
    client: &SendRequest<Bytes>,
    request: Request<()>,
) -> Result<(Response<()>, Vec<u8>, Option<HeaderMap>), h2::Error> {
    let mut client = client.clone().ready().await?;
    let (response, _) = client.send_request(request, true)?;
    let (head, mut input) = response.await?.into_parts();
    let mut body = Vec::new();
    while let Some(part) = input.data().await {
        let part = part?;
        body.extend_from_slice(&part);
        input.flow_control().release_capacity(part.len())?;
    }
    let trailers = input.trailers().await?;
    Ok((Response::from_parts(head, ()), body, trailers))
}

async fn world(certificate: &Certificate) -> World {
    Plan::new(&["a.localhost"], &["a.localhost/admin"])
        .trusting(certificate)
        .start()
        .await
}

#[tokio::test]
async fn requests_run_at_the_same_time_with_headers_and_trailers() {
    let certificate = Certificate::new("a.localhost");
    let (server, seen) = server(&certificate).await;
    let world = world(&certificate).await;
    let client = open(&world, server.port).await;
    let mut slow = client.clone().ready().await.unwrap();
    let (slow, _) = slow.send_request(get(server.port, "/slow"), true).unwrap();
    let mut slow = soon(slow).await.unwrap().into_body();
    assert_eq!(soon(slow.data()).await.unwrap().unwrap(), "/slow");

    let all = (0..20).map(|n| {
        let request = get(server.port, &format!("/{n}"));
        let client = client.clone();
        tokio::spawn(async move { answer(&client, request).await })
    });
    for (n, task) in all.collect::<Vec<_>>().into_iter().enumerate() {
        let (head, body, trailers) = soon(task).await.unwrap().unwrap();
        assert_eq!(body, format!("/{n}").into_bytes());
        let values: Vec<_> = head.headers().get_all("x-one").iter().collect();
        assert_eq!(values, ["1", "2"]);
        assert_eq!(trailers.unwrap()["x-sum"], "9");
    }
    assert_eq!(seen.lock().await.len(), 21);

    // The browser gives up one stream. The server notices, and the others go on.
    drop(slow);
    let records = eventually(|| {
        let records = world.notes.records();
        records
            .iter()
            .all(|record| record.ending.is_some())
            .then_some(records)
    })
    .await;
    assert_eq!(records[0].ending().outcome, Outcome::Interrupted);
    let pieces = &records[1].pieces;
    assert!(
        matches!(&pieces[0], (Part::Received, Piece::Fields(fields)) if fields[0].is(":method"))
    );
    assert!(matches!(
        pieces.last(),
        Some((Part::Response, Piece::Trailers(_)))
    ));
    answer(&client, get(server.port, "/after")).await.unwrap();
}

#[tokio::test]
async fn a_body_and_its_trailers_arrive_at_the_server() {
    let certificate = Certificate::new("a.localhost");
    let (server, seen) = server(&certificate).await;
    let world = world(&certificate).await;
    let mut client = open(&world, server.port).await.ready().await.unwrap();
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("https://a.localhost:{}/up?q=%zz", server.port))
        .header("cookie", "a=1")
        .header("cookie", "b=2")
        .body(())
        .unwrap();
    let (response, mut output) = client.send_request(request, false).unwrap();
    // More than any window, so flow control has to work in both parts of the way.
    let body = vec![b'u'; 3_000_000];
    let mut left = Bytes::from(body.clone());
    while !left.is_empty() {
        output.reserve_capacity(left.len());
        let ready = poll_fn(|cx| output.poll_capacity(cx)).await.unwrap();
        output
            .send_data(left.split_to(ready.unwrap()), false)
            .unwrap();
    }
    let mut trailers = HeaderMap::new();
    trailers.insert("x-check", "7".parse().unwrap());
    output.send_trailers(trailers).unwrap();
    assert_eq!(soon(response).await.unwrap().status(), 200);
    let seen = seen.lock().await;
    let (head, received, trailers) = &seen[0];
    assert_eq!(head.uri().path_and_query().unwrap(), "/up?q=%zz");
    let cookies: Vec<_> = head.headers().get_all("cookie").iter().collect();
    assert_eq!(cookies, ["a=1", "b=2"]);
    assert!(*received == body);
    assert_eq!(trailers.as_ref().unwrap()["x-check"], "7");
}

#[tokio::test]
async fn a_reset_of_the_server_reaches_the_browser() {
    let certificate = Certificate::new("a.localhost");
    let (server, _) = server(&certificate).await;
    let world = world(&certificate).await;
    let client = open(&world, server.port).await;
    let error = soon(answer(&client, get(server.port, "/reset")))
        .await
        .unwrap_err();
    assert!(error.is_reset(), "{error}");
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].ending().outcome, Outcome::Interrupted);
    answer(&client, get(server.port, "/after")).await.unwrap();
}

#[tokio::test]
async fn an_excluded_path_passes_with_facts_only() {
    let certificate = Certificate::new("a.localhost");
    let (server, seen) = server(&certificate).await;
    let world = world(&certificate).await;
    let client = open(&world, server.port).await;
    let mut request = get(server.port, "/admin/classified");
    request
        .headers_mut()
        .insert("cookie", "classified".parse().unwrap());
    let (_, body, trailers) = answer(&client, request).await.unwrap();
    assert_eq!(body, b"/admin/classified");
    assert!(trailers.is_some());
    assert_eq!(seen.lock().await.len(), 1);
    let facts = world.notes.all_facts(1).await;
    assert_eq!(
        facts[0].reason,
        OutsideReason::Excluded("a.localhost/admin".into())
    );
    assert_eq!(facts[0].method.as_deref(), Some("GET"));
    assert_eq!(facts[0].status, Some(200));
    assert!(world.notes.records().is_empty());
    assert!(!format!("{facts:?}{:?}", world.notes.events()).contains("classified"));

    // Another host in the request makes it unclear who receives it.
    let request = Request::get("https://b.localhost/admin").body(()).unwrap();
    let (head, ..) = answer(&client, request).await.unwrap();
    assert_eq!(head.status(), 400);
    let request = Request::get("https://b.localhost/open").body(()).unwrap();
    let (head, ..) = answer(&client, request).await.unwrap();
    assert_eq!(head.status(), 403);
    assert_eq!(seen.lock().await.len(), 1);
}

#[tokio::test]
async fn requests_and_answers_wait_for_a_decision() {
    let certificate = Certificate::new("a.localhost");
    let (server, seen) = server(&certificate).await;
    let world = world(&certificate).await;
    let client = open(&world, server.port).await;
    world.hold(Switches {
        requests: true,
        responses: true,
        ..Switches::default()
    });
    let request = get(server.port, "/1");
    let task = tokio::spawn(async move { answer(&client, request).await });
    let item = world.held().await;
    let Content::Request(Message::Http2(message)) = &*item.content else {
        panic!("{item:?}");
    };
    let mut message = message.clone();
    for field in &mut message.fields {
        if field.is(":path") {
            *field = Field::new(":path", "/2");
        }
    }
    world.decide(&item, Action::EditRequest(Message::Http2(message)));
    let item = eventually(|| {
        let waiting = world.proxy.intercept().waiting();
        waiting
            .into_iter()
            .find(|item| matches!(*item.content, Content::Response(_)))
    })
    .await;
    let Content::Response(Reply::Http2 { body, trailers, .. }) = &*item.content else {
        panic!("{item:?}");
    };
    assert_eq!((body.as_slice(), trailers.len()), (&b"/2"[..], 1));
    let reply = Reply::Http2 {
        fields: vec![Field::new(":status", "201")],
        body: b"edited".to_vec(),
        trailers: Vec::new(),
    };
    world.decide(&item, Action::Answer(reply));
    let (head, body, _) = soon(task).await.unwrap().unwrap();
    assert_eq!((head.status().as_u16(), &body[..]), (201, &b"edited"[..]));
    assert_eq!(seen.lock().await[0].0.uri().path(), "/2");
}

#[tokio::test]
async fn a_host_that_leaves_the_scope_ends_the_connection() {
    let certificate = Certificate::new("a.localhost");
    let (server, _) = server(&certificate).await;
    let world = world(&certificate).await;
    let client = open(&world, server.port).await;
    answer(&client, get(server.port, "/1")).await.unwrap();
    world.set_scope(&["b.localhost"], &[]);
    let error = answer(&client, get(server.port, "/2")).await.unwrap_err();
    assert_eq!(error.reason(), Some(Reason::REFUSED_STREAM));
    eventually(|| world.notes.problems().is_empty().then_some(())).await;
    soon(async { while answer(&client, get(server.port, "/3")).await.is_ok() {} }).await;
    assert_eq!(world.notes.records().len(), 1);
}

/// An HTTP/2 frame.
fn frame(kind: u8, flags: u8, stream: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = u32::try_from(payload.len()).unwrap().to_be_bytes()[1..].to_vec();
    bytes.extend([kind, flags]);
    bytes.extend(stream.to_be_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

const START: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";

/// A header block for `GET https://a.localhost/`, with entries of the static table only.
const BLOCK: &[u8] = &[
    0x82, 0x87, 0x84, 0x41, 6, b'a', b'.', b't', b'e', b's', b't',
];

#[tokio::test]
async fn floods_end_the_connection() {
    let certificate = Certificate::new("a.localhost");
    let (server, seen) = server(&certificate).await;
    let world = world(&certificate).await;
    let resets: Vec<u8> = (0..5000_u32)
        .flat_map(|n| {
            let stream = 2 * n + 1;
            [
                frame(1, 5, stream, BLOCK),
                frame(3, 0, stream, &8_u32.to_be_bytes()),
            ]
            .concat()
        })
        .collect();
    let continuations: Vec<u8> = [frame(1, 1, 1, BLOCK)]
        .into_iter()
        .chain((0..5000).map(|_| frame(9, 0, 1, &[0; 100])))
        .flatten()
        .collect();
    // One entry of 4,000 bytes in the table, used a thousand times.
    let mut expanding = BLOCK.to_vec();
    expanding.extend([0x40, 1, b'x', 0x7f, 0xa1, 0x1e]);
    expanding.extend([b'v'; 4000]);
    expanding.extend([0xbe; 1000]);
    let expansion = frame(1, 5, 1, &expanding);
    for (name, flood) in [
        ("resets", resets),
        ("continuations", continuations),
        ("expansion", expansion),
    ] {
        let browser = world.secure("a.localhost", server.port, &[b"h2"]).await;
        let (mut reader, mut writer) = tokio::io::split(browser.tab.stream);
        let writing = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let start = [START, &frame(4, 0, 0, &[])].concat();
            let _ = writer.write_all(&start).await;
            let _ = writer.write_all(&flood).await;
            let _ = writer.flush().await;
            writer
        });
        let mut received = Vec::new();
        if name == "expansion" {
            // The header block is refused, with status 431 or a reset.
            let mut buffer = [0; 4096];
            let is_refused = soon(async {
                loop {
                    let count = reader.read(&mut buffer).await.unwrap_or(0);
                    received.extend_from_slice(&buffer[..count]);
                    let has_answer = received
                        .windows(9)
                        .any(|part| matches!(part[3], 1 | 3 | 7) && part[5..9] == [0, 0, 0, 1]);
                    if count == 0 || has_answer {
                        return true;
                    }
                }
            });
            assert!(is_refused.await);
        } else {
            let _ = soon(reader.read_to_end(&mut received)).await;
        }
        drop(writing);
    }
    assert!(
        seen.lock().await.len() < 100,
        "a flood reaches the server at most in small numbers"
    );
    let client = open(&world, server.port).await;
    answer(&client, get(server.port, "/after")).await.unwrap();
}

#[tokio::test]
async fn more_requests_than_run_at_once_wait_instead_of_failing() {
    let certificate = Certificate::new("a.localhost");
    let (server, seen) = server(&certificate).await;
    let world = Plan::new(&["a.localhost"], &[])
        .trusting(&certificate)
        .change(|settings| settings.limits.streams = 3)
        .start()
        .await;
    let client = open(&world, server.port).await;
    let mut answers = Vec::new();
    // Sent before the client has read any limit of the proxy.
    for n in 0..100 {
        let mut client = client.clone().ready().await.unwrap();
        let request = get(server.port, &format!("/{n}"));
        answers.push(client.send_request(request, true).unwrap().0);
    }
    for answer in answers {
        assert_eq!(soon(answer).await.unwrap().status(), 200);
    }
    assert_eq!(seen.lock().await.len(), 100);
    // One more connection asks the server whether it speaks HTTP/2.
    assert!(server.log.connections() <= 4);
}

#[tokio::test]
async fn a_body_without_a_length_has_the_same_limit() {
    let certificate = Certificate::new("a.localhost");
    let (server, seen) = server(&certificate).await;
    let world = Plan::new(&["a.localhost"], &[])
        .trusting(&certificate)
        .change(|settings| settings.limits.request_bytes = 1000)
        .start()
        .await;
    let client = open(&world, server.port).await;
    for (size, status) in [(1000, 200), (1001, 413)] {
        let mut client = client.clone().ready().await.unwrap();
        let (answer, mut output) = client.send_request(get(server.port, "/"), false).unwrap();
        output.send_data(vec![b'x'; size].into(), true).unwrap();
        assert_eq!(soon(answer).await.unwrap().status(), status);
    }
    assert_eq!(seen.lock().await.len(), 1);
}

#[tokio::test]
async fn a_failure_is_an_answer_on_its_stream() {
    let certificate = Certificate::new("a.localhost");
    let (server, _) = server(&certificate).await;
    let world = world(&certificate).await;
    let client = open(&world, server.port).await;
    let _ = world.gate.stop();
    let (head, body, _) = answer(&client, get(server.port, "/")).await.unwrap();
    assert_eq!(head.status(), 503);
    assert!(
        String::from_utf8(body)
            .unwrap()
            .contains(Problem::Stopped.next_step())
    );
}

/// Those that wait for their turn once blocked the ones that had it.
#[tokio::test]
async fn many_uploads_at_once_all_arrive() {
    let certificate = Certificate::new("a.localhost");
    let (server, _) = server(&certificate).await;
    let world = world(&certificate).await;
    let client = open(&world, server.port).await;
    let size = 512 * 1024;
    let mut answers = Vec::new();
    for _ in 0..60 {
        let mut client = soon(client.clone().ready()).await.unwrap();
        let mut request = get(server.port, "/up");
        *request.method_mut() = Method::POST;
        let (answer, mut output) = client.send_request(request, false).unwrap();
        output.send_data(vec![b'x'; size].into(), true).unwrap();
        answers.push(answer);
    }
    for answer in answers {
        assert_eq!(soon(answer).await.unwrap().status(), 200);
    }
}

#[tokio::test]
async fn cancelled_requests_leave_nothing_behind() {
    let certificate = Certificate::new("a.localhost");
    let (server, _) = server(&certificate).await;
    let world = world(&certificate).await;
    let client = open(&world, server.port).await;
    let mut hanging = Vec::new();
    for _ in 0..32 {
        let mut client = soon(client.clone().ready()).await.unwrap();
        hanging.push(
            client
                .send_request(get(server.port, "/slow"), true)
                .unwrap(),
        );
    }
    eventually(|| (world.notes.records().len() == 32).then_some(())).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let tasks = || {
        tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks()
    };
    let before = tasks();
    // The proxy closes a connection with more than 20 cancelled requests that it has not looked at
    // yet, and a busy computer can leave a whole round waiting.
    for _ in 0..50 {
        let mut some = Vec::new();
        for _ in 0..16 {
            let mut client = soon(client.clone().ready()).await.unwrap();
            some.push(
                client
                    .send_request(get(server.port, "/slow"), true)
                    .unwrap()
                    .1,
            );
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
        for mut stream in some {
            stream.send_reset(Reason::CANCEL);
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    eventually(|| (tasks() < before + 50).then_some(())).await;
    assert_eq!(world.notes.records().len(), 32);
}
