//! Direct connections, name lookup and local services, with and without an exit.

use std::{
    future::Future,
    io::BufRead,
    pin::Pin,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use rawbyte_sandbox::{Credential, Exit, StartError, StopReason, Stream, Task, Way};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::support::{
    Place, assert_refused, assert_worked, assert_works_outside, probe, probe_path, stdout,
};

/// A server outside the sandbox that says whether anyone came.
struct Visitor(Child, String);

impl Visitor {
    fn wait() -> Self {
        let mut child = Command::new(probe_path())
            .args(["network", "wait-for-visitor"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        Self(child, format!("127.0.0.1:{}", line.trim()))
    }

    fn came(mut self) -> bool {
        self.0.wait().unwrap().code() == Some(60)
    }
}

/// Answers every request that has the right credential with a fixed text.
pub(crate) struct Fixed {
    expected: String,
    served: AtomicUsize,
    answer: Vec<u8>,
}

impl Exit for Fixed {
    fn serve(&self, mut stream: Stream) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read_buf(&mut head).await.unwrap_or(0) == 0 {
                    return;
                }
            }
            let is_known = String::from_utf8_lossy(&head).contains(&self.expected);
            let sent = if is_known {
                self.served.fetch_add(1, Ordering::AcqRel);
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\n\r\n")
                    .await
                    .and(Ok(()))
            } else {
                stream.write_all(b"HTTP/1.1 407 Who are you\r\n\r\n").await
            };
            if is_known && sent.is_ok() {
                let _ = stream.write_all(&self.answer).await;
            }
            let _ = stream.flush().await;
        })
    }
}

fn base64(credential: &Credential) -> String {
    struct Silent;
    impl rawbyte_secrets::AccessLog for Silent {
        fn record(&self, _: &rawbyte_secrets::Label, _: rawbyte_secrets::AccessReason) {}
    }
    let secret = credential.secret().unwrap();
    secret.expose(rawbyte_secrets::AccessReason::Send, &Silent, |value| {
        data_encoding::BASE64.encode(value)
    })
}

pub(crate) fn with_exit(task: Task, answer: &[u8]) -> (Task, Arc<Fixed>) {
    let credential = Credential::new().unwrap();
    let exit = Arc::new(Fixed {
        expected: format!("Proxy-Authorization: Basic {}", base64(&credential)),
        served: AtomicUsize::new(0),
        answer: answer.to_vec(),
    });
    (task.way(Way::new(credential, exit.clone())), exit)
}

#[tokio::test]
async fn nothing_connects_directly_with_or_without_an_exit() {
    let place = Place::new().await;
    let control = Visitor::wait();
    assert_works_outside(&["network", "tcp", &control.1]);
    assert!(control.came());

    for has_exit in [false, true] {
        let visitor = Visitor::wait();
        let task = probe(&["network", "tcp", &visitor.1]);
        let task = if has_exit {
            with_exit(task, b"").0
        } else {
            task
        };
        assert_refused(&place.run(task).await);
        assert!(!visitor.came(), "with an exit: {has_exit}");
        for address in ["192.0.2.1:80", "[2001:db8::1]:80", "[::1]:9"] {
            for kind in ["tcp", "udp"] {
                let task = probe(&["network", kind, address]);
                let task = if has_exit {
                    with_exit(task, b"").0
                } else {
                    task
                };
                let finished = place.run(task).await;
                // Sending without a connection reports success where nobody answers. Windows does
                // the same for what it drops in the AppContainer of a run with an exit.
                let is_silent = address.starts_with("[::1]") || (cfg!(windows) && has_exit);
                if kind == "tcp" || !is_silent {
                    assert_refused(&finished);
                }
            }
        }
    }
}

#[tokio::test]
async fn names_are_not_looked_up() {
    let place = Place::new().await;
    // The name of this computer is answered without any traffic.
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").unwrap()
    } else {
        "localhost".into()
    };
    assert_works_outside(&["network", "name", &name]);
    if cfg!(windows) {
        assert_refused(&place.attempt(&["network", "name", &name]).await);
    }
}

#[tokio::test]
async fn a_tool_that_uses_the_proxy_gets_through() {
    let place = Place::new().await;
    let answer = vec![b'x'; 300_000];
    let (task, exit) = with_exit(
        probe(&["network", "proxy", "http://target.test/a"]),
        &answer,
    );
    let finished = place.run(task).await;
    assert_worked(&finished);
    let output = stdout(&finished);
    assert!(output.starts_with("HTTP/1.1 200"));
    assert_eq!(output.matches('x').count(), answer.len());
    assert_eq!(exit.served.load(Ordering::Acquire), 1);
}

#[tokio::test]
async fn the_proxy_asks_for_the_credential_of_this_run() {
    let place = Place::new().await;
    let words = [
        "network",
        "proxy-without-credential",
        "http://target.test/a",
    ];
    let (task, exit) = with_exit(probe(&words), b"");
    let finished = place.run(task).await;
    assert!(
        stdout(&finished).starts_with("HTTP/1.1 407"),
        "{finished:?}"
    );
    assert_eq!(exit.served.load(Ordering::Acquire), 0);

    // An exit that lets anyone in does not get a run at all.
    let open = Way::new(
        Credential::new().unwrap(),
        Arc::new(Fixed {
            expected: String::new(),
            served: AtomicUsize::new(0),
            answer: Vec::new(),
        }),
    );
    let started = place.sandbox.start(probe(&["nothing"]).way(open)).await;
    assert!(matches!(started, Err(StartError::OpenExit)), "{started:?}");
}

/// Two runs at once must not reach each other's forwarder.
#[tokio::test]
async fn the_exit_of_another_run_is_out_of_reach() {
    let place = Place::new().await;
    let (task, _) = with_exit(probe(&["environment-and-sleep"]), b"");
    let mut first = place.sandbox.start(task).await.unwrap();
    let output = first.output().await.unwrap().bytes;
    let output = String::from_utf8_lossy(&output).into_owned();
    let address = output.trim().rsplit_once('@').unwrap().1.to_owned();
    let (task, _) = with_exit(probe(&["network", "tcp", &address]), b"");
    let finished = place.run(task).await;
    // In a Linux namespace both runs have the same address, and each finds its own.
    if cfg!(target_os = "linux") {
        assert_worked(&finished);
    } else {
        assert_refused(&finished);
    }
    // Waiting also deletes the folder of the run, which dropping would leave to its thread.
    first.stopper().stop(StopReason::Cancelled);
    drop(first.wait().await);
}
