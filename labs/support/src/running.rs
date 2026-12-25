//! A started lab, and the command-line loop around it.

use std::{
    collections::BTreeMap,
    future::Future,
    io::{self, Write},
    net::SocketAddr,
    process::ExitCode,
    time::Duration,
};

use axum::Router;
use serde::Serialize;
use tokio::io::AsyncReadExt;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{LabError, Options, guard::HostGuard, listen, options::HELP};

/// How long open connections may finish when a lab stops.
const GRACE: Duration = Duration::from_secs(2);

/// A started lab. Dropping it stops the lab.
#[derive(Debug)]
pub struct Running {
    addresses: BTreeMap<&'static str, String>,
    details: BTreeMap<&'static str, String>,
    first: SocketAddr,
    stop: CancellationToken,
    tasks: TaskTracker,
}

/// The one line that a lab prints when it is ready.
#[derive(Serialize)]
struct Ready<'a> {
    lab: &'a str,
    mode: &'a str,
    url: String,
    remote: bool,
    addresses: &'a BTreeMap<&'static str, String>,
    #[serde(flatten)]
    details: &'a BTreeMap<&'static str, String>,
}

impl Running {
    /// Creates a lab without servers, for a first listening address.
    pub fn new(first: SocketAddr) -> Self {
        Self {
            addresses: BTreeMap::new(),
            details: BTreeMap::new(),
            first,
            stop: CancellationToken::new(),
            tasks: TaskTracker::new(),
        }
    }

    /// Starts a web app behind the host guard.
    pub async fn serve(options: &Options, app: Router) -> Result<Self, LabError> {
        let bound = listen::bind(options).await?;
        let mut running = Self::new(bound.address);
        running.add_web("http", bound, app);
        Ok(running)
    }

    /// Adds a web app on its own listener, behind the host guard.
    pub fn add_web(&mut self, name: &'static str, bound: listen::Bound, app: Router) {
        let app = HostGuard::new(bound.address).protect(app);
        let stop = self.stop.clone();
        self.add(name, format!("http://{}", bound.address), async move {
            let served = axum::serve(bound.listener, app)
                .with_graceful_shutdown(stop.clone().cancelled_owned())
                .into_future();
            let finished = async {
                stop.cancelled().await;
                tokio::time::sleep(GRACE).await;
            };
            tokio::select! {
                _ = served => {}
                () = finished => {}
            }
        });
    }

    /// Adds a server task and the address it is reached at. The task must end when
    /// [`Self::stopping`] is cancelled.
    pub fn add(
        &mut self,
        name: &'static str,
        address: String,
        server: impl Future<Output = ()> + Send + 'static,
    ) {
        self.addresses.insert(name, address);
        self.tasks.spawn(server);
    }

    /// Adds a value to the ready line, such as a certificate hash.
    pub fn add_detail(&mut self, name: &'static str, value: String) {
        self.details.insert(name, value);
    }

    /// A token that is cancelled when the lab stops.
    pub fn stopping(&self) -> CancellationToken {
        self.stop.clone()
    }

    /// Tracks tasks that outlive one request, so that [`Self::stop`] waits for them too.
    pub fn tasks(&self) -> TaskTracker {
        self.tasks.clone()
    }

    /// The first listening address.
    pub const fn address(&self) -> SocketAddr {
        self.first
    }

    /// The address of a named server, such as `http`.
    pub fn url(&self, name: &str) -> Option<&str> {
        self.addresses.get(name).map(String::as_str)
    }

    /// A value from the ready line, such as a certificate hash.
    pub fn detail(&self, name: &str) -> Option<&str> {
        self.details.get(name).map(String::as_str)
    }

    /// Stops the lab and waits until its servers have ended.
    pub async fn stop(self) {
        self.stop.cancel();
        self.tasks.close();
        self.tasks.wait().await;
    }

    fn ready_line(&self, lab: &str, options: &Options) -> io::Result<String> {
        Ok(serde_json::to_string(&Ready {
            lab,
            mode: options.mode.name(),
            url: format!("http://{}", self.first),
            remote: options.is_remote(),
            addresses: &self.addresses,
            details: &self.details,
        })?)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// Runs a lab as a command-line program until it is told to stop.
///
/// Prints one JSON line on standard output when the lab is ready. Everything else goes to
/// standard error.
pub fn run<F>(lab: &str, start: impl FnOnce(Options) -> F) -> ExitCode
where
    F: Future<Output = Result<Running, LabError>>,
{
    let result = parse(lab).and_then(|options| match options {
        Some(options) => execute(lab, options, start),
        None => Ok(()),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            say(&format!("error: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Reads this program's arguments. Prints help and returns `None` when it was requested.
pub fn parse(lab: &str) -> Result<Option<Options>, LabError> {
    let options = Options::parse(std::env::args().skip(1))?;
    if options.is_none() {
        say(&format!("Starts the {lab} lab.\n\n{HELP}"));
    }
    Ok(options)
}

/// Writes a message for a person to standard error.
pub fn say(message: &str) {
    // Nobody is left to tell when standard error itself is closed.
    let _ = writeln!(io::stderr(), "{message}");
}

fn execute<F>(lab: &str, options: Options, start: impl FnOnce(Options) -> F) -> Result<(), LabError>
where
    F: Future<Output = Result<Running, LabError>>,
{
    let runtime = tokio::runtime::Runtime::new().map_err(LabError::setup)?;
    let result = runtime.block_on(async {
        let running = start(options).await?;
        if options.is_remote() {
            say(&format!(
                "WARNING: the {lab} lab is vulnerable on purpose and other machines can reach it \
                 at {}. Stop it unless this network is isolated and yours.",
                running.address()
            ));
        }
        let line = running.ready_line(lab, &options).map_err(LabError::setup)?;
        writeln!(io::stdout(), "{line}").map_err(LabError::setup)?;
        wait_for_end(&options).await;
        running.stop().await;
        Ok(())
    });
    // A read from standard input cannot be interrupted, so the runtime must not wait for it.
    runtime.shutdown_background();
    result
}

async fn wait_for_end(options: &Options) {
    let deadline = async {
        match options.exit_after {
            Some(time) => tokio::time::sleep(time).await,
            None => std::future::pending().await,
        }
    };
    let parent = async {
        if options.exit_with_parent {
            let mut input = tokio::io::stdin();
            let mut buffer = [0; 256];
            while matches!(input.read(&mut buffer).await, Ok(count) if count > 0) {}
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::select! {
        () = deadline => {}
        () = parent => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

#[cfg(test)]
mod tests {
    use axum::{Router, routing::get};

    use super::Running;
    use crate::{Mode, Options, client::Client};

    #[tokio::test]
    async fn a_lab_refuses_foreign_hosts_and_stops() {
        let options = Options::new(Mode::Fixed);
        let app = Router::new().route("/", get(|| async { "hello" }));
        let running = Running::serve(&options, app).await.unwrap();
        let mut client = Client::new(running.address());
        assert_eq!(client.get("/").await.text(), "hello");

        let foreign = client.request("GET", "/").header("host", "evil.example");
        let answer = foreign.send().await;
        assert_eq!(answer.status, 421);
        assert!(!answer.text().contains("hello"));

        let address = running.address();
        running.stop().await;
        assert!(Client::new(address).try_get("/").await.is_err());
    }

    #[test]
    fn the_ready_line_is_one_json_object() {
        let running = Running::new("127.0.0.1:4000".parse().unwrap());
        let line = running
            .ready_line("access", &Options::new(Mode::Vulnerable))
            .unwrap();
        assert!(!line.contains('\n'));
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["lab"], "access");
        assert_eq!(value["mode"], "vulnerable");
        assert_eq!(value["url"], "http://127.0.0.1:4000");
        assert_eq!(value["remote"], false);
    }
}
