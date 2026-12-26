//! The proxy as a person controls it: start, stop, state and the certificate authority.
//!
//! All of it is for the person alone. A tool that could end the capture, or put a host on the
//! pass-through list, could hide its own traffic.

use rawbyte_core::{Timestamp, Untrusted, id::RunId};
use rawbyte_proxy::Switches;

use super::prelude::*;
use crate::{
    capture::{CaptureSettings, View},
    engine::{blocking, to_the_end},
    recorder::Trouble,
};

/// Which kinds of traffic wait for a decision.
#[expect(clippy::struct_excessive_bools, reason = "four independent switches")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SwitchSettings {
    /// Requests before they are sent.
    pub(crate) requests: bool,
    /// Responses before the browser gets them.
    pub(crate) responses: bool,
    /// WebSocket messages in both directions.
    pub(crate) messages: bool,
    /// Requests outside the scope as well. Only their method and host are shown.
    pub(crate) outside: bool,
}

impl From<Switches> for SwitchSettings {
    fn from(switches: Switches) -> Self {
        let Switches {
            requests,
            responses,
            messages,
            outside,
        } = switches;
        Self {
            requests,
            responses,
            messages,
            outside,
        }
    }
}

impl From<SwitchSettings> for Switches {
    fn from(switches: SwitchSettings) -> Self {
        Self {
            requests: switches.requests,
            responses: switches.responses,
            messages: switches.messages,
            outside: switches.outside,
        }
    }
}

/// The running proxy.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ProxyOutput {
    /// Names this run. A decision about a waiting item has to repeat it.
    run: RunId,
    /// Address for the proxy settings of a browser, such as `127.0.0.1:8080`.
    address: String,
    /// Which traffic waits.
    switches: SwitchSettings,
    /// Hosts whose traffic never waits.
    skip_hosts: Vec<String>,
    /// How many items wait for a decision.
    waiting: u64,
    /// What failed since the start, newest first, at most 50.
    troubles: Vec<TroubleOutput>,
}

/// A connection or request that failed.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct TroubleOutput {
    /// When it happened.
    time: Timestamp,
    /// What went wrong.
    problem: String,
    /// What to do about it.
    next: String,
    /// What was seen.
    traffic: Untrusted<TroubleText>,
}

/// The part of a failure that the traffic can influence.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct TroubleText {
    /// Host, when it is known.
    host: Option<String>,
    /// What was observed.
    evidence: String,
}

impl From<Trouble> for TroubleOutput {
    fn from(trouble: Trouble) -> Self {
        Self {
            time: trouble.time,
            problem: trouble.problem,
            next: trouble.next.to_owned(),
            traffic: Untrusted::new(TroubleText {
                host: trouble.host,
                evidence: trouble.evidence,
            }),
        }
    }
}

impl From<&View> for ProxyOutput {
    fn from(view: &View) -> Self {
        Self {
            run: view.run,
            address: view.address.to_string(),
            switches: view.intercept.switches().into(),
            skip_hosts: view.skipped().iter().map(ToString::to_string).collect(),
            waiting: count(view.intercept.waiting().len()),
            troubles: view.troubles().into_iter().map(Into::into).collect(),
        }
    }
}

/// State of the capture.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct CaptureOutput {
    /// The proxy, or null while none runs.
    proxy: Option<ProxyOutput>,
    /// What applies to this project, also at the next start. Null when it cannot be read.
    settings: Option<CaptureSettings>,
}

async fn state(
    engine: &Arc<Engine>,
    project: rawbyte_core::id::ProjectId,
) -> Result<CaptureOutput, CommandError> {
    let reader = Arc::clone(engine);
    let settings = blocking(move || {
        Ok(reader
            .capture_settings
            .load(project)
            .inspect_err(|error| {
                reader
                    .log
                    .write("the capture settings cannot be read", error);
            })
            .ok())
    })
    .await?;
    Ok(CaptureOutput {
        proxy: engine.capture.view(project).as_ref().map(Into::into),
        settings,
    })
}

pub(crate) struct Status(pub(crate) Arc<Engine>);

impl Command for Status {
    type Input = NoInput;
    type Work = ();
    type Output = CaptureOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "capture.status",
            "Show whether the proxy runs, its address and what failed.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .person_only()
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("Show the state of the capture."), ()))
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<CaptureOutput>, CommandError> {
        let project = self.0.project(context.caller())?.id();
        let output = state(&self.0, project).await?;
        let summary = if output.proxy.is_some() {
            "The proxy runs."
        } else {
            "The proxy does not run."
        };
        Ok(Outcome::new(output, summary))
    }
}

/// Input of a start.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct StartInput {
    /// Port to listen on, and no other one. The port of the last start when left out, or a free
    /// one when that is taken.
    #[serde(default)]
    port: Option<u16>,
}

pub(crate) struct Start(pub(crate) Arc<Engine>);

impl Command for Start {
    type Input = StartInput;
    type Work = Option<u16>;
    type Output = CaptureOutput;

    /// Write and not Sensitive: it opens nothing to targets that the scope does not allow, listens
    /// on this computer only and makes no program trust its certificate.
    fn definition(&self) -> Definition {
        Definition::new(
            "capture.start",
            "Start the proxy of this project on this computer.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Stop the capture instead.")
        // The keychain may ask the person to unlock it.
        .timeout(std::time::Duration::from_secs(300))
    }

    async fn prepare(
        &self,
        input: &StartInput,
        _: &Caller,
    ) -> Result<(Action, Option<u16>), CommandError> {
        let preview = Preview::new(
            "Start the proxy. The first start creates a certificate authority, which no program \
             trusts until you install it.",
        );
        Ok((Action::new(Effect::ChangeLocal, preview), input.port))
    }

    async fn run(
        &self,
        port: Option<u16>,
        context: Context,
    ) -> Result<Outcome<CaptureOutput>, CommandError> {
        let project = self.0.project(context.caller())?.id();
        let started = self.0.start_capture(project, port).await?;
        let address = started.view.address;
        let output = state(&self.0, project).await?;
        let outcome = Outcome::new(output, format!("The proxy listens on {address}."));
        Ok(if started.has_other_port {
            outcome.warning(
                "The port of the last time is used by another program, so this is a different \
                 one. Change it in your browser too.",
            )
        } else {
            outcome
        })
    }
}

pub(crate) struct Stop(pub(crate) Arc<Engine>);

impl Command for Stop {
    type Input = NoInput;
    type Work = ();
    type Output = CaptureOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "capture.stop",
            "Stop the proxy. What waits for a decision is dropped.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Closed connections stay closed. You can start the capture again.")
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        let preview = Preview::new("Close the proxy and every connection through it.");
        Ok((Action::new(Effect::ChangeLocal, preview), ()))
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<CaptureOutput>, CommandError> {
        let project = self.0.project(context.caller())?.id();
        let summary = if self.0.stop_capture().await {
            "The proxy is stopped."
        } else {
            "The proxy did not run."
        };
        Ok(Outcome::new(state(&self.0, project).await?, summary))
    }
}

/// Input of a change to the settings.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetInput {
    /// Hosts whose connections stay encrypted from end to end, written like scope rules. They are
    /// not captured, also in scope.
    pass_through: Vec<String>,
    /// Whether host, size and time of browsing outside the scope are recorded.
    records_outside: bool,
}

pub(crate) struct Set(pub(crate) Arc<Engine>);

impl Command for Set {
    type Input = SetInput;
    type Work = CaptureSettings;
    type Output = CaptureOutput;

    /// Write and not Sensitive: it can only make Rawbyte see less, and it opens no way to a target.
    fn definition(&self) -> Definition {
        Definition::new(
            "capture.set",
            "Choose which hosts are not captured.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Set the old list again instead.")
    }

    async fn prepare(
        &self,
        input: &SetInput,
        _: &Caller,
    ) -> Result<(Action, CaptureSettings), CommandError> {
        let settings = CaptureSettings {
            pass_through: input.pass_through.clone(),
            records_outside: input.records_outside,
            ..CaptureSettings::default()
        };
        settings.rules()?;
        let preview = Preview::new("Change which hosts are not captured.");
        Ok((Action::new(Effect::ChangeLocal, preview), settings))
    }

    async fn run(
        &self,
        mut settings: CaptureSettings,
        context: Context,
    ) -> Result<Outcome<CaptureOutput>, CommandError> {
        let project = self.0.project(context.caller())?.id();
        let engine = Arc::clone(&self.0);
        to_the_end(async move {
            let _changing = engine.changing.lock().await;
            let writer = Arc::clone(&engine);
            let settings = blocking(move || {
                let folder = &writer.capture_settings;
                // A damaged file is replaced, because this is the way to repair it.
                settings.port = folder.load(project).map_or(0, |old| old.port);
                folder.save(project, &settings).map_err(|error| {
                    writer
                        .log
                        .write("the capture settings cannot be saved", &error);
                    CommandError::before_send(ErrorCode::Internal, "The list was not saved.")
                        .with_next("Check that the disk is not full, then try again.")
                })?;
                Ok(settings)
            })
            .await?;
            engine.capture.apply(project, &settings, settings.rules()?);
            Ok(())
        })
        .await?;
        let output = state(&self.0, project).await?;
        Ok(Outcome::new(
            output,
            "Changed which hosts are not captured. It applies to new connections.",
        ))
    }
}

/// The public part of the certificate authority.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct AuthorityOutput {
    /// The authority, or null before the first start.
    authority: Option<PublicAuthority>,
}

/// What a person compares and installs. The private key is never part of an answer.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct PublicAuthority {
    /// Name in a trust store.
    name: String,
    /// SHA-256 of the certificate, as pairs of digits with colons.
    fingerprint: String,
    /// When it ends.
    valid_until: Timestamp,
    /// The certificate in PEM form.
    certificate: String,
}

fn public(authority: &rawbyte_authority::Authority) -> PublicAuthority {
    PublicAuthority {
        name: authority.name().to_owned(),
        fingerprint: authority.fingerprint().to_string(),
        valid_until: authority.valid_until(),
        certificate: authority.certificate_pem(),
    }
}

pub(crate) struct ShowAuthority(pub(crate) Arc<Engine>);

impl Command for ShowAuthority {
    type Input = NoInput;
    type Work = ();
    type Output = AuthorityOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "capture.authority",
            "Show the certificate that a browser has to trust.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .person_only()
        .timeout(std::time::Duration::from_secs(300))
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("Show the public certificate."), ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<AuthorityOutput>, CommandError> {
        let authority = self.0.authority(false).await?;
        Ok(Outcome::new(
            AuthorityOutput {
                authority: authority.as_deref().map(public),
            },
            "Read the public certificate.",
        ))
    }
}

pub(crate) struct ReplaceAuthority(pub(crate) Arc<Engine>);

impl Command for ReplaceAuthority {
    type Input = NoInput;
    type Work = ();
    type Output = AuthorityOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "capture.replace_authority",
            "Create a new certificate authority in place of the current one.",
            PermissionClass::Sensitive,
            Risk::Medium,
        )
        .person_only()
        .cannot_undo("The old private key is gone. Browsers have to trust the new certificate.")
        .timeout(std::time::Duration::from_secs(300))
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        // A damaged one can be replaced as well, so an error is no reason to refuse.
        let current = match self.0.authority(false).await {
            Ok(Some(authority)) => authority.name().to_owned(),
            Ok(None) => "none".to_owned(),
            Err(_) => "one that cannot be used".to_owned(),
        };
        let preview = Preview::new(
            "Stop the capture and create a new certificate authority. Remove the old certificate \
             from every program that trusts it.",
        );
        let action = Action::new(Effect::ChangeControls, preview).difference(Difference::changed(
            "Certificate authority",
            current,
            "a new one that no program trusts yet",
        ));
        Ok((action, ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<AuthorityOutput>, CommandError> {
        let authority = self.0.replace_authority().await?;
        Ok(Outcome::new(
            AuthorityOutput {
                authority: Some(public(&authority)),
            },
            "Created a new certificate authority.",
        ))
    }
}
