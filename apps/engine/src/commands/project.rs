//! The list of projects.

use rawbyte_commands::{
    BoxFuture, ObjectId,
    history::{Change, Direction, ItemChange, ReverseError, Reversible, Version},
};
use rawbyte_core::{Timestamp, id::ProjectId};
use rawbyte_store::{Project, library::FoundProject};

use super::{prelude::*, shapes::RecordCheck};
use crate::{
    engine::{Step, blocking, conflict, to_the_end},
    storage::explain,
};

/// Input of a command about one project.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectInput {
    /// The project.
    id: ProjectId,
}

/// One project.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ProjectOutput {
    /// Identifier.
    id: ProjectId,
    /// Name.
    name: String,
}

fn change(id: ProjectId, before: &str, after: &str, steps: impl Reversible + 'static) -> Change {
    let item = ItemChange {
        item: ObjectId::from(id),
        before: Version::new(before),
        after: Version::new(after),
    };
    Change::new(vec![item], steps)
}

fn reversed(id: ProjectId, error: &CommandError) -> ReverseError {
    if error.code == ErrorCode::Conflict || error.code == ErrorCode::NotFound {
        ReverseError::Conflict {
            item: ObjectId::from(id),
            by: None,
        }
    } else {
        ReverseError::Failed
    }
}

// Listing

/// Input of the project list.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListInput {
    /// Whether to list the deleted projects instead.
    deleted: Option<bool>,
}

/// The projects in the projects folder.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ListOutput {
    /// Projects, newest first.
    projects: Vec<Listed>,
    /// Folders that hold a project that cannot be used.
    unusable: Vec<Unusable>,
}

/// One project in the list.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Listed {
    /// Identifier.
    id: ProjectId,
    /// Name.
    name: String,
    /// When it was created.
    created: Timestamp,
    /// When it was archived.
    archived: Option<Timestamp>,
    /// Whether it is open now.
    open: bool,
}

/// A folder that cannot be used.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Unusable {
    /// Name of the folder.
    folder: String,
    /// Why.
    reason: String,
    /// What the person can do.
    next: Option<String>,
}

pub(crate) struct List(pub(crate) Arc<Engine>);

impl Command for List {
    type Input = ListInput;
    type Work = bool;
    type Output = ListOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "project.list",
            "List projects.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .person_only()
    }

    async fn prepare(&self, input: &ListInput, _: &Caller) -> Result<(Action, bool), CommandError> {
        Ok((
            reading("List the projects on this computer."),
            input.deleted.unwrap_or_default(),
        ))
    }

    async fn run(&self, deleted: bool, _: Context) -> Result<Outcome<ListOutput>, CommandError> {
        let engine = Arc::clone(&self.0);
        let found = blocking(move || engine.list(deleted)).await?;
        let mut output = ListOutput {
            projects: Vec::new(),
            unusable: Vec::new(),
        };
        for FoundProject { folder, info } in found {
            match info {
                Ok(info) => output.projects.push(Listed {
                    open: !deleted && self.0.is_open(info.id),
                    id: info.id,
                    name: info.name,
                    created: info.created,
                    archived: info.archived,
                }),
                Err(error) => {
                    let CommandError { reason, next, .. } = explain(&error);
                    output.unusable.push(Unusable {
                        folder: folder
                            .file_name()
                            .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                        reason: reason.into_owned(),
                        next: next.map(Into::into),
                    });
                }
            }
        }
        output
            .projects
            .sort_by_key(|project| std::cmp::Reverse((project.created, project.id)));
        let summary = format!("Found {} projects.", output.projects.len());
        Ok(Outcome::new(output, summary))
    }
}

// Creating, opening and closing

/// Input of a command that creates a project.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateInput {
    /// Name.
    name: String,
}

pub(crate) struct Create(pub(crate) Arc<Engine>);

impl Command for Create {
    type Input = CreateInput;
    type Work = String;
    type Output = ProjectOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "project.create",
            "Create an empty project.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Delete the project instead.")
    }

    async fn prepare(
        &self,
        input: &CreateInput,
        _: &Caller,
    ) -> Result<(Action, String), CommandError> {
        let preview = Preview::new("Create a project.").detail("Name", &input.name);
        Ok((
            Action::new(Effect::ChangeLocal, preview),
            input.name.clone(),
        ))
    }

    async fn run(&self, name: String, _: Context) -> Result<Outcome<ProjectOutput>, CommandError> {
        let engine = Arc::clone(&self.0);
        let id = blocking(move || {
            let project = Project::create(&engine.folders.projects, &name)
                .map_err(|error| engine.failed("the project cannot be created", &error.into()))?;
            let output = ProjectOutput {
                id: project.id(),
                name: project.name().to_owned(),
            };
            project
                .close()
                .map_err(|error| engine.failed("the project cannot be closed", &error.into()))?;
            Ok(output)
        })
        .await?;
        let object = id.id;
        Ok(Outcome::new(id, "Created a project.").object(object))
    }
}

pub(crate) struct Open(pub(crate) Arc<Engine>);

impl Command for Open {
    type Input = ProjectInput;
    type Work = ProjectId;
    type Output = ProjectOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "project.open",
            "Open a project and enforce its confirmed scope.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Close the project instead.")
    }

    async fn prepare(
        &self,
        input: &ProjectInput,
        _: &Caller,
    ) -> Result<(Action, ProjectId), CommandError> {
        let preview = Preview::new("Open a project.").detail("Project", input.id.to_string());
        Ok((Action::new(Effect::ChangeLocal, preview), input.id))
    }

    async fn run(
        &self,
        id: ProjectId,
        context: Context,
    ) -> Result<Outcome<ProjectOutput>, CommandError> {
        let engine = Arc::clone(&self.0);
        let actor = context.caller().actor().clone();
        let (open, problem) = to_the_end(async move {
            let _changing = engine.changing.lock().await;
            engine.open_project(id, &actor).await
        })
        .await?;
        let output = ProjectOutput {
            id,
            name: open.name(),
        };
        let outcome = Outcome::new(output, "Opened the project.").object(id);
        Ok(match problem {
            Some(problem) => outcome.warning(problem),
            None => outcome,
        })
    }
}

pub(crate) struct Close(pub(crate) Arc<Engine>);

impl Command for Close {
    type Input = ProjectInput;
    type Work = ProjectId;
    type Output = ProjectOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "project.close",
            "Stop the work in a project and close it.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Its running work ends and its undo steps are forgotten.")
    }

    async fn prepare(
        &self,
        input: &ProjectInput,
        _: &Caller,
    ) -> Result<(Action, ProjectId), CommandError> {
        let preview = Preview::new("Stop the running work of a project and close it.")
            .detail("Project", input.id.to_string());
        Ok((Action::new(Effect::ChangeLocal, preview), input.id))
    }

    async fn run(&self, id: ProjectId, _: Context) -> Result<Outcome<ProjectOutput>, CommandError> {
        let name = self
            .0
            .current()
            .filter(|open| open.id() == id)
            .map(|open| open.name())
            .ok_or_else(|| conflict("This project is not open."))?;
        let engine = Arc::clone(&self.0);
        to_the_end(async move {
            let _changing = engine.changing.lock().await;
            engine.close_project(id).await
        })
        .await?;
        Ok(Outcome::new(ProjectOutput { id, name }, "Closed the project.").object(id))
    }
}

// Status

/// State of the open project.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct StatusOutput {
    /// Identifier.
    id: ProjectId,
    /// Name.
    name: String,
    /// Whether target traffic is stopped.
    stopped: bool,
    /// Exchanges in the project.
    exchanges: u64,
    /// Exchanges that the search index does not cover yet. Search still finds them.
    waiting_for_index: u64,
    /// Activity record.
    record: RecordCheck,
}

pub(crate) struct Status(pub(crate) Arc<Engine>);

impl Command for Status {
    type Input = NoInput;
    type Work = ();
    type Output = StatusOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "project.status",
            "Show the state of the open project.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("project_status")
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("Show the state of the project."), ()))
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<StatusOutput>, CommandError> {
        let project = self.0.project(context.caller())?;
        let index = project
            .storage
            .read(rawbyte_store::Reader::index_status)
            .await
            .map_err(|error| self.0.failed("the project cannot be read", &error))?;
        let output = StatusOutput {
            id: project.id(),
            name: project.name(),
            stopped: self.0.controls.is_stopped(),
            exchanges: index.total,
            waiting_for_index: index.waiting,
            record: project.state().into(),
        };
        Ok(Outcome::new(output, "Read the state of the project."))
    }
}

// Renaming

/// Input of a rename.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RenameInput {
    /// The project.
    id: ProjectId,
    /// New name.
    name: String,
}

pub(crate) struct NameChange {
    id: ProjectId,
    before: String,
    after: String,
}

struct ReverseRename {
    engine: Arc<Engine>,
    names: NameChange,
}

impl Reversible for ReverseRename {
    fn apply<'a>(
        &'a self,
        direction: Direction,
        expected: &'a [Version],
    ) -> BoxFuture<'a, Result<Vec<Version>, ReverseError>> {
        Box::pin(async move {
            let NameChange { id, before, after } = &self.names;
            let name = match direction {
                Direction::Undo => before,
                Direction::Redo => after,
            };
            let expected = expected.first().ok_or(ReverseError::Failed)?;
            rename(&self.engine, *id, expected.as_str(), name)
                .await
                .map_err(|error| reversed(*id, &error))?;
            Ok(vec![Version::new(name)])
        })
    }
}

async fn rename(
    engine: &Arc<Engine>,
    id: ProjectId,
    before: &str,
    after: &str,
) -> Result<(), CommandError> {
    let (engine, before, after) = (Arc::clone(engine), before.to_owned(), after.to_owned());
    to_the_end(async move {
        let _changing = engine.changing.lock().await;
        engine.rename_project(id, before, after).await
    })
    .await
}

pub(crate) struct Rename(pub(crate) Arc<Engine>);

impl Command for Rename {
    type Input = RenameInput;
    type Work = NameChange;
    type Output = ProjectOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "project.rename",
            "Rename a project.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
    }

    async fn prepare(
        &self,
        input: &RenameInput,
        _: &Caller,
    ) -> Result<(Action, NameChange), CommandError> {
        let id = input.id;
        let before = if let Some(open) = self.0.current().filter(|open| open.id() == id) {
            open.name()
        } else {
            let engine = Arc::clone(&self.0);
            blocking(move || engine.find(id, false)).await?.1.name
        };
        let preview = Preview::new("Rename a project.")
            .detail("Old name", &before)
            .detail("New name", &input.name);
        let names = NameChange {
            id,
            before,
            after: input.name.clone(),
        };
        Ok((Action::new(Effect::ChangeLocal, preview), names))
    }

    async fn run(
        &self,
        names: NameChange,
        _: Context,
    ) -> Result<Outcome<ProjectOutput>, CommandError> {
        rename(&self.0, names.id, &names.before, &names.after).await?;
        let output = ProjectOutput {
            id: names.id,
            name: names.after.clone(),
        };
        let (before, after) = (names.before.clone(), names.after.clone());
        let steps = ReverseRename {
            engine: Arc::clone(&self.0),
            names,
        };
        let undo = change(output.id, &before, &after, steps);
        Ok(Outcome::new(output, "Renamed the project.").change(undo))
    }
}

// Copying

/// Input of a copy.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DuplicateInput {
    /// The project to copy.
    id: ProjectId,
    /// Name of the copy.
    name: String,
}

pub(crate) struct Duplicate(pub(crate) Arc<Engine>);

impl Command for Duplicate {
    type Input = DuplicateInput;
    type Work = (ProjectId, String);
    type Output = ProjectOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "project.duplicate",
            "Copy a project with its confirmed scope.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Delete the copy instead.")
        .timeout(std::time::Duration::from_hours(1))
    }

    async fn prepare(
        &self,
        input: &DuplicateInput,
        _: &Caller,
    ) -> Result<(Action, (ProjectId, String)), CommandError> {
        let preview = Preview::new("Copy a project, including its traffic and confirmed scope.")
            .detail("Project", input.id.to_string())
            .detail("Name of the copy", &input.name);
        Ok((
            Action::new(Effect::ChangeLocal, preview),
            (input.id, input.name.clone()),
        ))
    }

    async fn run(
        &self,
        (id, name): (ProjectId, String),
        _: Context,
    ) -> Result<Outcome<ProjectOutput>, CommandError> {
        let engine = Arc::clone(&self.0);
        let (output, unreadable) =
            to_the_end(async move { duplicate(&engine, id, name).await }).await?;
        let copy = output.id;
        let outcome = Outcome::new(output, "Copied the project.").object(copy);
        Ok(if unreadable == 0 {
            outcome
        } else {
            outcome.warning(format!(
                "{unreadable} bodies are damaged in the original, so they are damaged in the copy \
                 too."
            ))
        })
    }
}

async fn duplicate(
    engine: &Arc<Engine>,
    id: ProjectId,
    name: String,
) -> Result<(ProjectOutput, usize), CommandError> {
    let parent = engine.folders.projects.clone();
    let failed = |error| engine.failed("the project cannot be copied", &error);
    let copy = if let Some(open) = engine.current().filter(|open| open.id() == id) {
        // The copy shows one moment, and work in the project goes on meanwhile.
        open.storage
            .read(move |reader| reader.duplicate(&parent, &name))
            .await
            .map_err(failed)?
    } else {
        let _changing = engine.changing.lock().await;
        let engine = Arc::clone(engine);
        blocking(move || {
            let (folder, _) = engine.find(id, false)?;
            let copy = || {
                let project = Project::open(&folder)?;
                let copy = project.reader()?.duplicate(&parent, &name)?;
                project.close()?;
                Ok(copy)
            };
            copy().map_err(|error: rawbyte_store::StoreError| {
                engine.failed("the project cannot be copied", &error.into())
            })
        })
        .await?
    };
    let engine = Arc::clone(engine);
    blocking(move || {
        let info = rawbyte_store::library::inspect(&copy.folder)
            .map_err(|error| engine.failed("the copy cannot be read", &error.into()))?;
        let copied = engine
            .settings
            .load(id)
            .and_then(|confirmed| engine.settings.save(info.id, &confirmed));
        if let Err(error) = copied {
            // The copy then starts with an empty scope, which allows nothing.
            engine.log.write("the scope was not copied", &error);
        }
        let output = ProjectOutput {
            id: info.id,
            name: info.name,
        };
        Ok((output, copy.unreadable.len()))
    })
    .await
}

// Archiving and deleting

pub(crate) struct Move {
    pub(crate) engine: Arc<Engine>,
    pub(crate) step: Step,
}

struct ReverseMove {
    engine: Arc<Engine>,
    id: ProjectId,
    step: Step,
}

async fn move_project(engine: &Arc<Engine>, id: ProjectId, step: Step) -> Result<(), CommandError> {
    let engine = Arc::clone(engine);
    to_the_end(async move {
        let _changing = engine.changing.lock().await;
        engine.move_project(id, step).await
    })
    .await
}

impl Reversible for ReverseMove {
    /// The step itself fails when the project is not in the state that it starts from, so the
    /// expected version needs no other check.
    fn apply<'a>(
        &'a self,
        direction: Direction,
        _: &'a [Version],
    ) -> BoxFuture<'a, Result<Vec<Version>, ReverseError>> {
        Box::pin(async move {
            let step = match direction {
                Direction::Undo => self.step.reverse(),
                Direction::Redo => self.step,
            };
            move_project(&self.engine, self.id, step)
                .await
                .map_err(|error| reversed(self.id, &error))?;
            Ok(vec![Version::new(step.result())])
        })
    }
}

impl Command for Move {
    type Input = ProjectInput;
    type Work = ProjectOutput;
    type Output = ProjectOutput;

    fn definition(&self) -> Definition {
        let (name, summary) = match self.step {
            Step::Archive => ("project.archive", "Put a closed project away."),
            Step::Unarchive => (
                "project.unarchive",
                "Make an archived project usable again.",
            ),
            Step::Delete => (
                "project.delete",
                "Move a closed project to the deleted projects.",
            ),
            Step::Restore => ("project.restore", "Bring a deleted project back."),
        };
        Definition::new(name, summary, PermissionClass::Write, Risk::Passive).person_only()
    }

    async fn prepare(
        &self,
        input: &ProjectInput,
        _: &Caller,
    ) -> Result<(Action, ProjectOutput), CommandError> {
        let (id, engine) = (input.id, Arc::clone(&self.engine));
        let deleted = self.step == Step::Restore;
        let (_, info) = blocking(move || engine.find(id, deleted)).await?;
        let sentence = match self.step {
            Step::Archive => "Archive a project. It cannot be opened until it is unarchived.",
            Step::Unarchive => "Make an archived project usable again.",
            Step::Delete => "Move a project to the deleted projects. It can be restored.",
            Step::Restore => "Bring a deleted project back.",
        };
        let preview = Preview::new(sentence).detail("Name", &info.name);
        let output = ProjectOutput {
            id,
            name: info.name,
        };
        Ok((
            Action::new(Effect::ChangeLocal, preview).body(id.to_string()),
            output,
        ))
    }

    async fn run(
        &self,
        output: ProjectOutput,
        _: Context,
    ) -> Result<Outcome<ProjectOutput>, CommandError> {
        let id = output.id;
        move_project(&self.engine, id, self.step).await?;
        let summary = match self.step {
            Step::Archive => "Archived the project.",
            Step::Unarchive => "Unarchived the project.",
            Step::Delete => "Deleted the project. It can be restored.",
            Step::Restore => "Restored the project.",
        };
        let undo = change(
            id,
            self.step.reverse().result(),
            self.step.result(),
            ReverseMove {
                engine: Arc::clone(&self.engine),
                id,
                step: self.step,
            },
        );
        Ok(Outcome::new(output, summary).change(undo))
    }
}

/// Input of a permanent deletion.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteForeverInput {
    /// The project. It must be deleted already.
    id: ProjectId,
    /// Its exact name, typed by the person as a confirmation.
    name: String,
}

pub(crate) struct DeleteForever(pub(crate) Arc<Engine>);

impl Command for DeleteForever {
    type Input = DeleteForeverInput;
    type Work = ProjectOutput;
    type Output = ProjectOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "project.delete_forever",
            "Remove a deleted project from the disk.",
            PermissionClass::Destructive,
            Risk::High,
        )
        .tool("project_delete_forever")
    }

    async fn prepare(
        &self,
        input: &DeleteForeverInput,
        _: &Caller,
    ) -> Result<(Action, ProjectOutput), CommandError> {
        let (id, engine) = (input.id, Arc::clone(&self.0));
        let (_, info) = blocking(move || engine.find(id, true)).await?;
        if info.name != input.name {
            return Err(invalid("The name does not match the project.")
                .with_next("Type the exact name of the project."));
        }
        let preview = Preview::new(
            "Remove a project from the disk with all of its traffic, evidence and activity.",
        );
        let action = Action::new(Effect::DeleteForGood, preview)
            .difference(Difference::removed("Project", &info.name))
            .body(id.to_string());
        let output = ProjectOutput {
            id,
            name: info.name,
        };
        Ok((action, output))
    }

    async fn run(
        &self,
        output: ProjectOutput,
        _: Context,
    ) -> Result<Outcome<ProjectOutput>, CommandError> {
        let (id, name, engine) = (output.id, output.name.clone(), Arc::clone(&self.0));
        to_the_end(async move {
            let _changing = engine.changing.lock().await;
            engine.erase_project(id, name, CONFIRMED_BY).await
        })
        .await?;
        Ok(Outcome::new(output, "Removed the project from the disk."))
    }
}
