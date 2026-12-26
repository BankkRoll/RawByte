//! The one way out of a sandbox.
//!
//! The program connects to a forwarder on its own loopback. The forwarder opens one private pipe
//! or socket file for each connection, and this module hands it to the [`Exit`], which is the gate
//! proxy. The credential ties that traffic to one run. Nothing in the sandbox is trusted: whoever
//! takes over the forwarder has the same pipe to the same proxy, and no more.

use std::{fmt, future::Future, io, pin::Pin, sync::Arc, time::Duration};

use rawbyte_secrets::{Label, Secret};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::Semaphore,
    task::{JoinHandle, JoinSet},
    time::timeout,
};

use crate::{StartError, system};

const USER: &str = "run";
const QUESTION: &[u8] =
    b"GET http://rawbyte.invalid/ HTTP/1.1\r\nHost: rawbyte.invalid\r\nConnection: close\r\n\r\n";
const PATIENCE: Duration = Duration::from_secs(5);

/// One connection from inside a sandbox.
pub type Stream = Box<dyn Duplex>;

/// Reads and writes bytes.
pub trait Duplex: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Duplex for T {}

/// Where connections from inside go: an HTTP proxy that sends everything through the gate.
///
/// SECURITY: the proxy must treat the connection as a tool, never as a person, and must ask for
/// the credential of the run. The sandbox checks the second part before each run.
pub trait Exit: Send + Sync + 'static {
    /// Serves one connection until it ends. The future is dropped when the run ends.
    fn serve(&self, stream: Stream) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

/// `name:password` for one run.
pub struct Credential(String);

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credential")
    }
}

impl Credential {
    /// Makes a new one from random bytes of the system.
    pub fn new() -> io::Result<Self> {
        let mut bytes = [0_u8; 32];
        getrandom::fill(&mut bytes).map_err(io::Error::other)?;
        Ok(Self(format!("{USER}:{}", hex(&bytes))))
    }

    /// The form that the proxy checks.
    pub fn secret(&self) -> Result<Secret, rawbyte_secrets::LabelError> {
        let label = Label::new("sandbox", "credential")?;
        Ok(Secret::new(label, self.0.clone().into_bytes()))
    }

    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}

/// Bytes as small hexadecimal letters.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: [char; 16] = [
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
    ];
    let digit = |value: u8| DIGITS.get(usize::from(value)).copied().unwrap_or('0');
    bytes
        .iter()
        .flat_map(|byte| [digit(byte >> 4), digit(byte & 15)])
        .collect()
}

/// An exit together with the credential that it asks for.
pub struct Way {
    pub(crate) credential: Credential,
    exit: Arc<dyn Exit>,
}

impl fmt::Debug for Way {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Way")
    }
}

impl Way {
    /// Joins the two. Use a new credential for each run.
    pub fn new(credential: Credential, exit: Arc<dyn Exit>) -> Self {
        Self { credential, exit }
    }

    /// Refuses an exit that serves someone without the credential.
    pub(crate) async fn check(&self) -> Result<(), StartError> {
        let (mut near, far) = tokio::io::duplex(16 * 1024);
        let ask = async {
            near.write_all(QUESTION).await?;
            let mut answer = Vec::new();
            while answer.len() < 12 {
                if near.read_buf(&mut answer).await? == 0 {
                    break;
                }
            }
            io::Result::Ok(answer)
        };
        let serve = self.exit.serve(Box::new(far));
        let both = async {
            tokio::pin!(ask);
            tokio::select! {
                biased;
                answer = &mut ask => answer,
                () = serve => ask.await,
            }
        };
        let answer = timeout(PATIENCE, both).await;
        match answer {
            Ok(Ok(bytes)) if is_refusal(&bytes) => Ok(()),
            _ => Err(StartError::OpenExit),
        }
    }

    /// Passes connections on until the returned value is dropped.
    pub(crate) fn serve(self: &Arc<Self>, mut endpoint: system::Endpoint, most: u32) -> Serving {
        let way = Arc::clone(self);
        let free = Arc::new(Semaphore::new(usize::try_from(most).unwrap_or(1)));
        Serving(tokio::spawn(async move {
            let mut open = JoinSet::new();
            while let Ok(permit) = Arc::clone(&free).acquire_owned().await {
                let Ok(stream) = endpoint.accept().await else {
                    break;
                };
                let way = Arc::clone(&way);
                open.spawn(async move {
                    way.exit.serve(stream).await;
                    drop(permit);
                });
                while open.try_join_next().is_some() {}
            }
            // Without an endpoint no new connection comes, but the open ones may finish.
            while open.join_next().await.is_some() {}
        }))
    }
}

/// `HTTP/1.x 407`: proxy authentication required.
fn is_refusal(answer: &[u8]) -> bool {
    answer.starts_with(b"HTTP/1.") && answer.get(8..12) == Some(b" 407")
}

/// Ends every connection of a run when dropped.
#[derive(Debug)]
pub(crate) struct Serving(JoinHandle<()>);

impl Drop for Serving {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The variables that common tools read to find a proxy. `NO_PROXY` is set to nothing, because a
/// tool could otherwise try hosts directly and fail.
pub(crate) fn variables(port: u16, credential: &str) -> Vec<(&'static str, String)> {
    let address = format!("http://{credential}@127.0.0.1:{port}");
    let mut names = vec!["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"];
    let mut empty = vec!["NO_PROXY"];
    // Windows does not tell large from small letters here.
    if cfg!(unix) {
        names.extend(["http_proxy", "https_proxy", "all_proxy"]);
        empty.push("no_proxy");
    }
    names
        .into_iter()
        .map(|name| (name, address.clone()))
        .chain(empty.into_iter().map(|name| (name, String::new())))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{future::Future, pin::Pin, sync::Arc};

    use rawbyte_secrets::{AccessLog, AccessReason, Label};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::{Credential, Exit, Stream, Way};
    use crate::StartError;

    struct Silent;

    impl AccessLog for Silent {
        fn record(&self, _: &Label, _: AccessReason) {}
    }

    struct Fixed(&'static [u8]);

    impl Exit for Fixed {
        fn serve(&self, mut stream: Stream) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async move {
                let mut question = [0; 16];
                stream.read_exact(&mut question).await.unwrap();
                stream.write_all(self.0).await.unwrap();
            })
        }
    }

    #[tokio::test]
    async fn an_exit_that_lets_anyone_in_is_refused() {
        for (answer, is_good) in [
            (
                &b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n"[..],
                true,
            ),
            (b"HTTP/1.1 200 OK\r\n\r\n", false),
            (b"HTTP/1.1 502 Bad Gateway\r\n\r\n", false),
            (b"", false),
        ] {
            let way = Way::new(Credential::new().unwrap(), Arc::new(Fixed(answer)));
            let checked = way.check().await;
            assert_eq!(checked.is_ok(), is_good);
            assert!(is_good || matches!(checked, Err(StartError::OpenExit)));
        }
    }

    #[test]
    fn credentials_are_different_and_stay_out_of_debug_output() {
        let one = Credential::new().unwrap();
        let two = Credential::new().unwrap();
        assert_ne!(one.text(), two.text());
        let password = one.text().strip_prefix("run:").unwrap();
        assert_eq!(password.len(), 64);
        assert!(!format!("{one:?}").contains(password));
        let secret = one.secret().unwrap();
        secret.expose(AccessReason::Send, &Silent, |value| {
            assert_eq!(value, one.text().as_bytes());
        });
    }
}
