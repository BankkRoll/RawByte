//! Bodies that are sent while they arrive.

use rawbyte_client::{ClientError, Memory, Message, Request, Unclear, UploadSource, upload};

use crate::support::{OK, Server, World, answer_each, get, raw};

async fn fill(source: UploadSource, parts: &[&[u8]]) {
    for part in parts {
        if let Some(place) = source.place().await {
            place.fill(part.to_vec());
        }
    }
}

fn head(server: &Server, extra: &str) -> Request {
    let text = format!("POST /x HTTP/1.1\r\nHost: a.test\r\n{extra}\r\n");
    raw(&server.url("http", "a.test", "/x"), text)
}

#[tokio::test]
async fn an_upload_has_a_connection_that_nothing_follows() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]);
    let request = head(&server, "Content-Length: 6\r\n");
    world
        .send(&get(&server.url("http", "a.test", "/")))
        .await
        .unwrap();
    for _ in 0..2 {
        let (source, body) = upload();
        let mut memory = Memory::new(1000);
        let sending = world
            .client
            .send_upload(&request, body, &world.sender, &mut memory);
        let (sent, ()) = tokio::join!(sending, fill(source, &[b"abc", b"", b"def"]));
        let exchange = sent.unwrap();
        assert!(exchange.sent.is_all());
        assert_eq!(exchange.sent.total, 59);
        assert_eq!(exchange.message.as_ref(), Some(&request.message));
        assert_eq!(memory.body(), b"ok");
    }
    let all = server.log.all();
    assert_eq!(all.len(), 3);
    let mut uploads = all.iter().skip(1);
    assert!(uploads.all(|bytes| bytes.ends_with(b"\r\n\r\nabcdef")));
}

#[tokio::test]
async fn an_upload_of_another_length_fails() {
    let server = Server::run(None, answer_each(OK.into())).await;
    let world = World::new(&["a.test"], &[]);
    for parts in [&[&b"abc"[..]][..], &[b"abc", b"defg"]] {
        let (source, body) = upload();
        let request = head(&server, "Content-Length: 6\r\n");
        let mut memory = Memory::new(1000);
        let sending = world
            .client
            .send_upload(&request, body, &world.sender, &mut memory);
        let (sent, ()) = tokio::join!(sending, fill(source, parts));
        let failed = sent.unwrap_err();
        assert!(matches!(failed.error, ClientError::Settings(_)));
        assert!(!failed.exchange.sent.is_all());
    }
    assert!(!server.log.contains("defg"));
}

#[tokio::test]
async fn an_unclear_head_contacts_nobody() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]);
    let length = "Content-Length: 6\r\n";
    for extra in [
        "Transfer-Encoding: chunked\r\n".to_owned(),
        format!("{length}{length}"),
        format!("{length}Transfer-Encoding: chunked\r\n"),
        format!("{length}X: a\nb\r\n"),
        String::new(),
    ] {
        let (_source, body) = upload();
        let mut memory = Memory::new(1000);
        let request = head(&server, &extra);
        let sent = world
            .client
            .send_upload(&request, body, &world.sender, &mut memory)
            .await;
        let error = sent.unwrap_err().error;
        assert!(
            matches!(error, ClientError::Unclear(Unclear::Upload)),
            "{extra:?}: {error}"
        );
    }
    // The hosts of a clear head are checked like those of any other message.
    let (_source, body) = upload();
    let mut memory = Memory::new(1000);
    let request = head(&server, &format!("{length}X-Forwarded-Host: b.test\r\n"));
    let sent = world
        .client
        .send_upload(&request, body, &world.sender, &mut memory)
        .await;
    assert!(matches!(
        sent.unwrap_err().error,
        ClientError::NotAllowed { .. }
    ));
    let (_source, body) = upload();
    let mut request = request;
    request.message = Message::Http2(rawbyte_client::Http2Request::default());
    let sent = world
        .client
        .send_upload(&request, body, &world.sender, &mut memory)
        .await;
    assert!(sent.is_err());
    assert_eq!(server.log.connections(), 0);
}
