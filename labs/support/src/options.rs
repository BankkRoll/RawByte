//! Start options, shared by every lab.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    str::FromStr,
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::LabError;

/// Text shown for `--help`.
pub const HELP: &str = "\
Options:
  --mode <vulnerable|fixed>  Which twin to run (required)
  --port <number>            Port to listen on, 0 for any free port (default 0)
  --address <ip>             Address to listen on (default 127.0.0.1)
  --allow-remote             Permit an address that other machines can reach. Dangerous
  --exit-after <seconds>     Stop after this time
  --exit-with-parent         Stop when standard input closes
  --help                     Show this text";

/// Which twin of a lab runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Every planted weakness is present.
    Vulnerable,
    /// The same app with every planted weakness repaired.
    Fixed,
}

impl Mode {
    /// Whether planted weaknesses are present.
    pub const fn is_vulnerable(self) -> bool {
        matches!(self, Self::Vulnerable)
    }

    /// The name used on the command line and in the ready line.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Vulnerable => "vulnerable",
            Self::Fixed => "fixed",
        }
    }
}

impl FromStr for Mode {
    type Err = LabError;

    fn from_str(text: &str) -> Result<Self, LabError> {
        match text {
            "vulnerable" => Ok(Self::Vulnerable),
            "fixed" => Ok(Self::Fixed),
            other => Err(LabError::Usage(format!(
                "unknown mode {other:?}: use vulnerable or fixed"
            ))),
        }
    }
}

/// How to start a lab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Which twin to run.
    pub mode: Mode,
    /// Address to listen on.
    pub address: IpAddr,
    /// Port to listen on. Zero picks a free one.
    pub port: u16,
    /// Permits an address that other machines can reach.
    pub allow_remote: bool,
    /// Stops the lab after this time.
    pub exit_after: Option<Duration>,
    /// Stops the lab when standard input closes.
    pub exit_with_parent: bool,
}

impl Options {
    /// Options for a lab on a free loopback port, as tests want it.
    pub const fn new(mode: Mode) -> Self {
        Self {
            mode,
            address: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port: 0,
            allow_remote: false,
            exit_after: None,
            exit_with_parent: false,
        }
    }

    /// Reads command-line arguments, without the program name.
    ///
    /// Returns `None` when help was requested.
    pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Option<Self>, LabError> {
        let mut arguments = arguments.into_iter();
        let mut options = Self::new(Mode::Fixed);
        let mut mode = None;
        while let Some(flag) = arguments.next() {
            let mut value = || {
                arguments
                    .next()
                    .ok_or_else(|| LabError::Usage(format!("{flag} needs a value")))
            };
            match flag.as_str() {
                "--mode" => mode = Some(value()?.parse()?),
                "--port" => options.port = number(&flag, &value()?)?,
                "--address" => options.address = number(&flag, &value()?)?,
                "--exit-after" => {
                    options.exit_after = Some(Duration::from_secs(number(&flag, &value()?)?));
                }
                "--allow-remote" => options.allow_remote = true,
                "--exit-with-parent" => options.exit_with_parent = true,
                "--help" | "-h" => return Ok(None),
                other => return Err(LabError::Usage(format!("unknown option {other:?}"))),
            }
        }
        options.mode = mode.ok_or_else(|| {
            LabError::Usage("choose a twin with --mode vulnerable or --mode fixed".to_owned())
        })?;
        options.checked_address()?;
        Ok(Some(options))
    }

    /// The address to listen on, if these options permit it.
    pub fn checked_address(&self) -> Result<SocketAddr, LabError> {
        if self.address.to_canonical().is_loopback() || self.allow_remote {
            Ok(SocketAddr::new(self.address, self.port))
        } else {
            Err(LabError::NotLoopback(self.address))
        }
    }

    /// Whether other machines can reach a lab started with these options.
    pub const fn is_remote(&self) -> bool {
        !self.address.to_canonical().is_loopback()
    }
}

fn number<T: FromStr>(flag: &str, text: &str) -> Result<T, LabError> {
    text.parse()
        .map_err(|_| LabError::Usage(format!("{flag} does not accept {text:?}")))
}

#[cfg(test)]
mod tests {
    use super::{Mode, Options};
    use crate::LabError;

    fn parse(line: &str) -> Result<Option<Options>, LabError> {
        Options::parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn listens_on_loopback_by_default() {
        let options = parse("--mode vulnerable").unwrap().unwrap();
        assert_eq!(options, Options::new(Mode::Vulnerable));
        assert!(options.checked_address().unwrap().ip().is_loopback());
        assert!(!options.is_remote());
    }

    #[test]
    fn refuses_other_addresses_without_the_flag() {
        for address in ["0.0.0.0", "192.168.1.10", "::", "::ffff:10.0.0.1"] {
            let line = format!("--mode fixed --address {address}");
            assert!(
                matches!(parse(&line), Err(LabError::NotLoopback(_))),
                "accepted {address}"
            );
            let allowed = parse(&format!("{line} --allow-remote")).unwrap().unwrap();
            assert!(allowed.is_remote());
        }
        for address in ["127.0.0.1", "127.8.8.8", "::1", "::ffff:127.0.0.1"] {
            assert!(parse(&format!("--mode fixed --address {address}")).is_ok());
        }
    }

    #[test]
    fn refuses_unclear_command_lines() {
        for line in [
            "",
            "--port 1",
            "--mode",
            "--mode broken",
            "--mode fixed --port 70000",
            "--mode fixed --address localhost",
            "--mode fixed --exit-after -1",
            "--mode fixed --unknown",
        ] {
            assert!(
                matches!(parse(line), Err(LabError::Usage(_))),
                "accepted {line:?}"
            );
        }
        assert!(parse("--help").unwrap().is_none());
    }
}
