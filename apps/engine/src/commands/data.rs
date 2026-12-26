//! What Rawbyte keeps on this computer, for a person who is about to remove the app.

use std::{collections::BTreeSet, time::Duration};

use rawbyte_core::id::RunId;
use tokio::time::{Instant, sleep};

use super::prelude::*;
use crate::{
    engine::{blocking, conflict, to_the_end},
    leftovers::{Found, LeftoverError, Places, remove_secrets},
};

/// Other short calls of the interface may still be running when the person says yes.
const QUIET_WITHIN: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(20);

/// One kind of data that can be removed by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DataKind {
    /// Everything that the engine and the app remember, such as confirmed scopes. It is removed
    /// when the app closes.
    Settings,
    /// Passwords and keys in the keychain of the system.
    Secrets,
    /// The certificate for HTTPS capture and its key.
    Authority,
    /// Every project in the projects folder, with those that were deleted.
    Projects,
}

/// What is there.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub(crate) struct Leftovers {
    /// Whether there are settings. That is always so while the engine runs.
    has_settings: bool,
    /// Entries in the keychain, without the key of the certificate.
    secrets: u64,
    /// Whether there is a certificate or its key.
    has_authority: bool,
    /// Projects directly in the projects folder, with those that were deleted.
    projects: u64,
    /// Full path of the projects folder.
    projects_folder: String,
    /// Whether that folder is a link. Projects behind it are neither counted nor removed.
    projects_folder_is_link: bool,
}

/// Looks everywhere. It fails when one place cannot be read.
async fn look(engine: &Arc<Engine>) -> Result<(Found, Leftovers), CommandError> {
    let engine = Arc::clone(engine);
    blocking(move || {
        let found = engine
            .folders
            .leftovers()
            .find(&*engine.keychain)
            .map_err(|error| {
                engine.log.write("the kept data cannot be found", &error);
                CommandError::before_send(
                    ErrorCode::Internal,
                    "Rawbyte could not look for all of its data, so nothing was counted.",
                )
            })?;
        let leftovers = Leftovers {
            has_settings: true,
            secrets: count(found.secrets),
            has_authority: found.authority,
            projects: count(found.projects),
            projects_folder: engine.folders.projects.display().to_string(),
            projects_folder_is_link: found.is_link,
        };
        Ok((found, leftovers))
    })
    .await
}

pub(crate) struct Find(pub(crate) Arc<Engine>);

impl Command for Find {
    type Input = NoInput;
    type Work = ();
    type Output = Leftovers;

    fn definition(&self) -> Definition {
        Definition::new(
            "data.find",
            "Show what Rawbyte keeps on this computer.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .person_only()
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("Look for the data of Rawbyte."), ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<Leftovers>, CommandError> {
        let (_, leftovers) = look(&self.0).await?;
        Ok(Outcome::new(leftovers, "Looked for the data of Rawbyte."))
    }
}

/// Input of a removal.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveInput {
    /// What to remove, and nothing else.
    kinds: Vec<DataKind>,
}

/// What a removal left.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct RemoveOutput {
    /// What is there now.
    left: Leftovers,
    /// Whether the settings are removed when the app closes.
    settings_on_exit: bool,
    /// Whether a step failed. What it could not remove is in `left`.
    has_failed: bool,
}

pub(crate) struct Remove(pub(crate) Arc<Engine>);

impl Command for Remove {
    type Input = RemoveInput;
    type Work = BTreeSet<DataKind>;
    type Output = RemoveOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "data.remove",
            "Remove data of Rawbyte from this computer for good.",
            PermissionClass::Destructive,
            Risk::High,
        )
        .person_only()
    }

    async fn prepare(
        &self,
        input: &RemoveInput,
        _: &Caller,
    ) -> Result<(Action, BTreeSet<DataKind>), CommandError> {
        let kinds: BTreeSet<_> = input.kinds.iter().copied().collect();
        if kinds.is_empty() {
            return Err(invalid("Choose what should be removed."));
        }
        // SECURITY: the person confirms what is found here, and not what the interface said. The
        // command layer prepares again after the answer, so a changed number asks again.
        let (_, found) = look(&self.0).await?;
        let preview = Preview::new("Remove data of Rawbyte from this computer.");
        let mut action = Action::new(Effect::DeleteForGood, preview);
        for kind in &kinds {
            action = action.difference(match kind {
                DataKind::Settings => {
                    let folder = self.0.folders.data.display();
                    Difference::removed(
                        "Settings and the record of the app, when Rawbyte closes",
                        folder.to_string(),
                    )
                }
                DataKind::Secrets => Difference::removed(
                    "Passwords and keys in the keychain",
                    found.secrets.to_string(),
                ),
                DataKind::Authority => Difference::removed(
                    "Certificate for HTTPS capture",
                    if found.has_authority { "1" } else { "0" },
                ),
                DataKind::Projects => Difference::removed(
                    "Projects",
                    format!("{} in {}", found.projects, found.projects_folder),
                ),
            });
        }
        Ok((action, kinds))
    }

    async fn run(
        &self,
        kinds: BTreeSet<DataKind>,
        context: Context,
    ) -> Result<Outcome<RemoveOutput>, CommandError> {
        let (engine, own) = (Arc::clone(&self.0), context.job());
        let chosen = kinds.clone();
        let failures = to_the_end(async move {
            let _changing = engine.changing.lock().await;
            wait_until_quiet(&engine, own).await?;
            // Every project goes, so the open one has to be closed. Other kinds leave it open.
            if chosen.contains(&DataKind::Projects)
                && let Some(open) = engine.current()
            {
                engine.close_project(open.id()).await?;
            }
            if chosen.contains(&DataKind::Authority) {
                engine.end_authority().await;
            }
            let worker = Arc::clone(&engine);
            blocking(move || Ok(worker.remove_leftovers(&chosen))).await
        })
        .await?;
        let (_, left) = look(&self.0).await?;
        let output = RemoveOutput {
            left,
            settings_on_exit: kinds.contains(&DataKind::Settings),
            has_failed: failures > 0,
        };
        let outcome = Outcome::new(output, "Removed data of Rawbyte.");
        Ok(if failures == 0 {
            outcome
        } else {
            outcome.warning(format!("{failures} steps failed."))
        })
    }
}

/// Refuses while something else runs. Deleting the ground under a test could lose its last
/// requests, and the person would not know what was sent.
async fn wait_until_quiet(engine: &Engine, own: RunId) -> Result<(), CommandError> {
    let start = Instant::now();
    while engine.is_working_besides(Some(own)) {
        if start.elapsed() >= QUIET_WITHIN {
            return Err(conflict("Work is still running, so nothing was removed.")
                .with_next("Stop the running work first."));
        }
        sleep(PAUSE).await;
    }
    Ok(())
}

impl Engine {
    /// Removes these kinds in a fixed order. A step that fails does not stop the others. Returns
    /// the number of failures. The settings stay, because the engine itself still uses them.
    pub(super) fn remove_leftovers(&self, kinds: &BTreeSet<DataKind>) -> usize {
        let places = self.folders.leftovers();
        let mut errors: Vec<LeftoverError> = Vec::new();
        for kind in kinds {
            match kind {
                DataKind::Settings => {}
                DataKind::Secrets => errors.extend(remove_secrets(&*self.keychain)),
                DataKind::Authority => errors.extend(places.remove_authority(&*self.keychain)),
                DataKind::Projects => {
                    match places.projects() {
                        Ok(projects) => {
                            for folder in projects {
                                let id =
                                    rawbyte_store::library::inspect(&folder).map(|info| info.id);
                                match Places::remove_project(&folder) {
                                    Ok(()) => {
                                        if let Ok(id) = id {
                                            self.forget(id);
                                        }
                                    }
                                    Err(error) => errors.push(error.into()),
                                }
                            }
                        }
                        Err(error) => errors.push(error.into()),
                    }
                    places.remove_empty();
                }
            }
        }
        for error in &errors {
            self.log.write("kept data was not removed", error);
        }
        errors.len()
    }
}
