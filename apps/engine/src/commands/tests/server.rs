//! A target on this machine that writes down every byte it receives.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use rawbyte_lab_support::{
    Mode, Options,
    listen::{self, Stream},
};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_util::sync::{CancellationToken, DropGuard};

type Received = Arc<Mutex<Vec<Vec<u8>>>>;

/// A server. The path of a request decides what it does.
pub(crate) struct Server {
    pub(crate) port: u16,
    /// Bytes of each connection, in the order in which they were opened.
    received: Received,
    _stop: DropGuard,
}

impl Server {
    pub(crate) async fn start() -> Self {
        let bound = listen::bind(&Options::new(Mode::Vulnerable)).await.unwrap();
        let port = bound.address.port();
        let (received, stop) = (Received::default(), CancellationToken::new());
        let log = Arc::clone(&received);
        tokio::spawn(bound.serve(stop.clone(), move |stream| {
            let number = {
                let mut log = log.lock().unwrap();
                log.push(Vec::new());
                log.len().saturating_sub(1)
            };
            serve(stream, Arc::clone(&log), number)
        }));
        Self {
            port,
            received,
            _stop: stop.drop_guard(),
        }
    }

    /// What arrived on each connection.
    pub(crate) fn received(&self) -> Vec<String> {
        let all = self.received.lock().unwrap();
        all.iter()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .collect()
    }

    /// Waits until something arrived that contains this text.
    pub(crate) async fn wait_for(&self, text: &str) {
        for _ in 0..1000 {
            if self.received().iter().any(|all| all.contains(text)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the server never received {text}");
    }
}

async fn serve(mut stream: Box<dyn Stream>, log: Received, number: usize) {
    let mut buffer = vec![0; 64 * 1024];
    let mut request = Vec::new();
    loop {
        let Ok(size @ 1..) = stream.read(&mut buffer).await else {
            return;
        };
        let new = &buffer[..size];
        log.lock().unwrap()[number].extend_from_slice(new);
        request.extend_from_slice(new);
        let Some(end) = request.windows(4).position(|part| part == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&request[..end]).into_owned();
        let length: usize = head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, value)| value.trim().parse().unwrap_or(0));
        if request.len().saturating_sub(end) < length.saturating_add(4) {
            continue;
        }
        request.clear();
        let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
        let answer = match path.split_once('?').unwrap_or((&path, "")) {
            ("/redirect", to) => {
                format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n")
            }
            ("/chunked", _) => "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                 5\r\nhello\r\n0\r\n\r\n"
                .to_owned(),
            ("/early", _) => "HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\n\
                 HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nlate"
                .to_owned(),
            ("/hang", _) => {
                std::future::pending::<()>().await;
                return;
            }
            ("/half", _) => {
                let part = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhalf";
                let _ = stream.write_all(part).await;
                std::future::pending::<()>().await;
                return;
            }
            ("/close", _) => return,
            _ => "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\n\r\nhello"
                .to_owned(),
        };
        if stream.write_all(answer.as_bytes()).await.is_err() {
            return;
        }
    }
}
