//! The odd but valid answers of the protocols lab pass unchanged.

use rawbyte_lab_protocols::answers::Answers;
use rawbyte_lab_support::{Mode, Options, Running};
use rawbyte_proxy::{Direction, Outcome, Part};
use rustls::pki_types::{CertificateDer, pem::PemObject};

use crate::support::{Plan, SAMPLE_NONCE, World};

async fn lab() -> (Running, Answers) {
    let options = Options::new(Mode::Fixed);
    let lab = rawbyte_lab_protocols::start(&options).await.unwrap();
    (lab, Answers::load().unwrap())
}

fn host<'a>(lab: &'a Running, name: &str) -> &'a str {
    lab.url(name).unwrap().split_once("://").unwrap().1
}

#[tokio::test]
async fn every_http1_answer_passes_byte_for_byte() {
    let (lab, answers) = lab().await;
    let host = host(&lab, "http1");
    let world = World::new(&[], &[]).await;
    for (index, page) in answers.page.iter().enumerate() {
        let mut tab = world.browser().await;
        tab.write(format!(
            "{} http://{host}{} HTTP/1.1\r\nHost: {host}\r\n\r\n",
            page.method, page.path
        ))
        .await;
        let answer = &page.answer.0;
        assert_eq!(&tab.exactly(answer.len()).await, answer, "{}", page.path);
        if page.close {
            assert_eq!(tab.rest().await, b"", "{}", page.path);
        } else {
            assert!(tab.is_quiet().await, "{}", page.path);
        }
        let record = &world.notes.finished(index + 1).await[index];
        assert_eq!(&record.bytes(Part::Response), answer, "{}", page.path);
        assert_eq!(record.ending().outcome, Outcome::Complete, "{}", page.path);
    }
    lab.stop().await;
}

#[tokio::test]
async fn every_script_of_frames_and_every_event_stream_passes() {
    let (lab, answers) = lab().await;
    let host = host(&lab, "web");
    let world = World::new(&[], &[]).await;
    for (index, socket) in answers.websocket.iter().enumerate() {
        let mut tab = world.browser().await;
        tab.write(format!(
            "GET http://{host}{} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {SAMPLE_NONCE}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            socket.path
        ))
        .await;
        assert!(tab.head().await.starts_with("HTTP/1.1 101"));
        let frames = &socket.frames.0;
        assert_eq!(&tab.exactly(frames.len()).await, frames, "{}", socket.path);
        drop(tab);
        let record = &world.notes.finished(index + 1).await[index];
        let last = record
            .messages
            .iter()
            .rfind(|m| m.direction == Direction::ToBrowser);
        assert_eq!(last.unwrap().opcode, 8, "{}", socket.path);
    }
    let before = answers.websocket.len();
    for (index, events) in answers.events.iter().enumerate() {
        let mut tab = world.browser().await;
        tab.write(format!(
            "GET http://{host}{} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n",
            events.path
        ))
        .await;
        let answer = tab.rest_text().await;
        assert!(answer.contains("text/event-stream"), "{answer}");
        let record = &world.notes.finished(before + index + 1).await[before + index];
        assert_eq!(record.text(Part::Response), answer);
        for part in &events.parts {
            assert!(answer.contains(part.as_str()), "{part:?} in {answer:?}");
        }
    }
    lab.stop().await;
}

#[tokio::test]
async fn every_http2_answer_passes() {
    let (lab, answers) = lab().await;
    let (address, port) = host(&lab, "http2_tls").rsplit_once(':').unwrap();
    let pem = lab.detail("certificate_pem").unwrap();
    let certificate = CertificateDer::from_pem_slice(pem.as_bytes()).unwrap();
    let mut plan = Plan::new(&[], &[]);
    plan.trust.push(certificate);
    let world = plan.start().await;
    let tab = world.secure(address, port.parse().unwrap(), &[b"h2"]).await;
    let (client, connection) = h2::client::handshake(tab.tab.stream).await.unwrap();
    tokio::spawn(connection);
    for message in &answers.message {
        let request = http::Request::builder()
            .method(message.method.as_str())
            .uri(format!("https://{address}:{port}{}", message.path))
            .body(())
            .unwrap();
        let (head, body, trailers) = crate::http2::answer(&client, request).await.unwrap();
        assert_eq!(head.status(), message.status);
        assert_eq!(body, message.full_body().as_bytes(), "{}", message.path);
        for (name, value) in &message.headers {
            let mut values = head.headers().get_all(name).iter();
            assert!(values.any(|found| found == value), "{name}");
        }
        assert_eq!(trailers.map_or(0, |t| t.len()), message.trailers.len());
    }
    lab.stop().await;
}
