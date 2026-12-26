//! The list of requests and their groups.

use rawbyte_core::id::{ExchangeId, ReplayGroupId, ReplayTabId};
use rawbyte_store::{Completeness, NewReplayTab, Project, Reader, ReplayChange, Side, StoreError};

use super::{super::traffic::Color, prelude::*};
use crate::{
    commands::chain::check_name,
    replay::draft::{Destination, Draft, DraftScheme, MAX_MESSAGE},
};

/// Most fields that a comparison leaves out, and the longest one in bytes.
const MAX_IGNORED: usize = 200;
const MAX_FIELD: usize = 500;

// Listing

pub(crate) struct List(pub(crate) Arc<Engine>);

impl Command for List {
    type Input = NoInput;
    type Work = Caller;
    type Output = ReplayListOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.list",
            "List the requests of Replay and their groups.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        _: &NoInput,
        caller: &Caller,
    ) -> Result<(Action, Caller), CommandError> {
        Ok((reading("List the requests of Replay."), caller.clone()))
    }

    async fn run(
        &self,
        caller: Caller,
        _: Context,
    ) -> Result<Outcome<ReplayListOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let list = open
            .storage
            .read(Reader::replay_list)
            .await
            .map_err(|error| self.0.failed("the requests cannot be listed", &error))?;
        let summary = format!("Found {} requests.", list.tabs.len());
        Ok(Outcome::new(list.into(), summary))
    }
}

// Creating

/// Where a new request comes from.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Origin {
    /// An empty one.
    Blank {},
    /// Stored traffic. Its braces stay plain text.
    Exchange {
        /// The exchange.
        id: ExchangeId,
    },
    /// A copy of another request, placed after it.
    Tab {
        /// The request.
        id: ReplayTabId,
    },
}

/// Input of a new request.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateInput {
    /// Where it comes from.
    origin: Origin,
    /// Group that it belongs to.
    #[serde(default)]
    group: Option<ReplayGroupId>,
}

/// One request.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct OneTabOutput {
    /// The request.
    tab: TabOutput,
}

pub(crate) struct Create(pub(crate) Arc<Engine>);

/// Makes a draft that sends a stored request again.
fn captured(reader: &Reader, id: ExchangeId) -> Result<Result<Draft, CommandError>, StoreError> {
    let context = reader.exchange(id)?.context;
    let refused = |reason: &'static str| Ok(Err(invalid(reason)));
    let Some(message) = reader.message(id, Side::Request)? else {
        return refused("This entry holds no request.");
    };
    if message.completeness != Completeness::Complete {
        return refused("The stored request is not complete, so it cannot be sent again.");
    }
    let size = message.body.map_or(0, |body| body.size);
    let size = usize::try_from(size).unwrap_or(usize::MAX);
    if message.head.len().saturating_add(size) > MAX_MESSAGE {
        return Ok(Err(CommandError::before_send(
            ErrorCode::TooLarge,
            format!("A request in Replay has at most {MAX_MESSAGE} bytes."),
        )));
    }
    let body = match message.body {
        Some(body) => reader.bodies().read(body, count(MAX_MESSAGE))?,
        None => Vec::new(),
    };
    let is_secure = !matches!(context.scheme.as_deref(), Some("http" | "ws"));
    let target = Destination {
        scheme: if is_secure {
            DraftScheme::Https
        } else {
            DraftScheme::Http
        },
        host: context.host.unwrap_or_default(),
        port: context.port.unwrap_or(if is_secure { 443 } else { 80 }),
    };
    let is_http2 = context.protocol.as_deref() == Some("http/2");
    let draft = Draft::from_stored(&message.head, &body, is_http2, target);
    // Braces of captured text get a backslash, so the draft can be larger than the request was.
    Ok(draft.check_size().map(|_| draft))
}

impl Command for Create {
    type Input = CreateInput;
    type Work = (Caller, Origin, Option<ReplayGroupId>);
    type Output = OneTabOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.tab_create",
            "Add a request to Replay. Nothing is sent.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo("Close the request to take it out of the list.")
    }

    async fn prepare(
        &self,
        input: &CreateInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let action = changing("Add a request to Replay without sending it.");
        Ok((action, (caller.clone(), input.origin, input.group)))
    }

    async fn run(
        &self,
        (caller, origin, group): Self::Work,
        _: Context,
    ) -> Result<Outcome<OneTabOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let new = |draft: Draft| -> Result<NewReplayTab, CommandError> {
            Ok(NewReplayTab {
                group,
                name: None,
                color: None,
                ignored: "[]".to_owned(),
                start: draft.start(),
                draft: draft.stored()?,
            })
        };
        let (tab, after) = match origin {
            Origin::Blank {} => (new(Draft::blank())?, None),
            Origin::Exchange { id } => {
                let draft = open
                    .storage
                    .read(move |reader| captured(reader, id))
                    .await
                    .map_err(|error| self.0.failed("the exchange cannot be read", &error))??;
                (new(draft)?, None)
            }
            Origin::Tab { id } => {
                let copy = open
                    .storage
                    .read(move |reader| {
                        let tab = reader.replay_tab(id)?;
                        Ok(NewReplayTab {
                            group,
                            name: tab.name,
                            color: tab.color,
                            ignored: tab.ignored,
                            start: tab.start,
                            draft: reader.replay_draft(id)?.draft,
                        })
                    })
                    .await
                    .map_err(|error| self.0.failed("the request cannot be read", &error))?;
                (copy, Some(id))
            }
        };
        let tab = open
            .storage
            .write(move |project, reader| {
                let id = project.add_replay_tab(&tab, after, caller.actor())?;
                reader.replay_tab(id)
            })
            .await
            .map_err(|error| self.0.failed("the request cannot be saved", &error))?;
        let id = tab.id;
        Ok(Outcome::new(OneTabOutput { tab: tab.into() }, "The request was added.").object(id))
    }
}

// Changing

/// Changes of a request in the list. What is left out stays.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeInput {
    /// The request.
    id: ReplayTabId,
    /// New name of 1 to 100 characters. An empty one takes the name away.
    #[serde(default)]
    name: Option<String>,
    /// New color.
    #[serde(default)]
    color: Option<Color>,
    /// Fields that a comparison leaves out, at most 200.
    #[serde(default)]
    ignored: Option<Vec<String>>,
}

pub(crate) struct Change(pub(crate) Arc<Engine>);

impl Command for Change {
    type Input = ChangeInput;
    type Work = (Caller, ReplayTabId, ReplayChange);
    type Output = OneTabOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.tab_change",
            "Change the name, color or ignored fields of a request in Replay.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo(NOT_DELETED)
    }

    async fn prepare(
        &self,
        input: &ChangeInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let name = input.name.as_deref().map(Some);
        let name = name.map(|name| name.filter(|name| !name.is_empty()));
        if let Some(Some(name)) = name {
            check_name(name)?;
        }
        let ignored = match &input.ignored {
            None => None,
            Some(fields)
                if fields.len() > MAX_IGNORED
                    || fields.iter().any(|field| field.len() > MAX_FIELD) =>
            {
                return Err(invalid(format!(
                    "Leave out at most {MAX_IGNORED} fields of {MAX_FIELD} bytes."
                )));
            }
            Some(fields) => Some(serde_json::to_string(fields).map_err(|_| {
                CommandError::before_send(ErrorCode::Internal, "The fields cannot be written.")
            })?),
        };
        let change = ReplayChange {
            name: name.map(|name| name.map(str::to_owned)),
            color: input.color.map(|color| color.stored().map(str::to_owned)),
            ignored,
        };
        let action = changing("Change how a request appears in the list.");
        Ok((action, (caller.clone(), input.id, change)))
    }

    async fn run(
        &self,
        (caller, id, change): Self::Work,
        _: Context,
    ) -> Result<Outcome<OneTabOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let tab = open
            .storage
            .write(move |project, reader| {
                project.change_replay_tab(id, &change, caller.actor())?;
                reader.replay_tab(id)
            })
            .await
            .map_err(|error| self.0.failed("the request cannot be changed", &error))?;
        Ok(Outcome::new(OneTabOutput { tab: tab.into() }, "The request was changed.").object(id))
    }
}

/// Runs a change and reads the list after it.
async fn list_after(
    engine: &Engine,
    caller: &Caller,
    change: impl FnOnce(&mut Project) -> Result<(), StoreError> + Send + 'static,
    summary: &'static str,
) -> Result<Outcome<ReplayListOutput>, CommandError> {
    let list = engine
        .project(caller)?
        .storage
        .write(move |project, reader| {
            change(project)?;
            reader.replay_list()
        })
        .await
        .map_err(|error| engine.failed("the requests cannot be changed", &error))?;
    Ok(Outcome::new(list.into(), summary))
}

/// A new place for a request.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MoveInput {
    /// The request.
    id: ReplayTabId,
    /// Its group from now on, or null for none.
    #[serde(default)]
    group: Option<ReplayGroupId>,
    /// The request that it stands before, or null for the end.
    #[serde(default)]
    before: Option<ReplayTabId>,
}

pub(crate) struct Move(pub(crate) Arc<Engine>);

impl Command for Move {
    type Input = MoveInput;
    type Work = (Caller, MoveInput);
    type Output = ReplayListOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.tab_move",
            "Put a request of Replay into a group or another place.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo(NOT_DELETED)
    }

    async fn prepare(
        &self,
        input: &MoveInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let action = changing("Move a request in the list.");
        Ok((action, (caller.clone(), *input)))
    }

    async fn run(
        &self,
        (caller, MoveInput { id, group, before }): Self::Work,
        _: Context,
    ) -> Result<Outcome<ReplayListOutput>, CommandError> {
        let actor = caller.actor().clone();
        let change =
            move |project: &mut Project| project.move_replay_tab(id, group, before, &actor);
        list_after(&self.0, &caller, change, "The request was moved.").await
    }
}

/// Names a request.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TabInput {
    /// The request.
    pub(super) id: ReplayTabId,
}

/// Closes a request or brings it back.
pub(crate) struct Close {
    pub(crate) engine: Arc<Engine>,
    pub(crate) reopens: bool,
}

impl Command for Close {
    type Input = TabInput;
    type Work = (Caller, ReplayTabId);
    type Output = ReplayListOutput;

    fn definition(&self) -> Definition {
        let (name, summary) = if self.reopens {
            (
                "replay.tab_reopen",
                "Bring a closed request of Replay back to its place.",
            )
        } else {
            (
                "replay.tab_close",
                "Take a request out of the list of Replay. Its versions stay.",
            )
        };
        Definition::new(name, summary, PermissionClass::Write, Risk::Passive)
            .cannot_undo(NOT_DELETED)
    }

    async fn prepare(
        &self,
        input: &TabInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let action = changing(if self.reopens {
            "Bring a request back into the list."
        } else {
            "Take a request out of the list. Its versions stay."
        });
        Ok((action, (caller.clone(), input.id)))
    }

    async fn run(
        &self,
        (caller, id): Self::Work,
        _: Context,
    ) -> Result<Outcome<ReplayListOutput>, CommandError> {
        let (actor, is_closed) = (caller.actor().clone(), !self.reopens);
        let change = move |project: &mut Project| project.close_replay_tab(id, is_closed, &actor);
        let summary = if self.reopens {
            "The request is back."
        } else {
            "The request was closed."
        };
        list_after(&self.engine, &caller, change, summary).await
    }
}

/// The request that is open.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActivateInput {
    /// The request, or null for none.
    id: Option<ReplayTabId>,
}

/// The request that is open now.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ActivateOutput {
    /// The request, or null for none.
    active: Option<ReplayTabId>,
}

pub(crate) struct Activate(pub(crate) Arc<Engine>);

impl Command for Activate {
    type Input = ActivateInput;
    type Work = (Caller, Option<ReplayTabId>);
    type Output = ActivateOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.tab_activate",
            "Remember which request of Replay is open.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo(NOT_DELETED)
    }

    async fn prepare(
        &self,
        input: &ActivateInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let action = changing("Remember which request is open.");
        Ok((action, (caller.clone(), input.id)))
    }

    async fn run(
        &self,
        (caller, id): Self::Work,
        _: Context,
    ) -> Result<Outcome<ActivateOutput>, CommandError> {
        self.0
            .project(&caller)?
            .storage
            .write(move |project, _| project.activate_replay_tab(id))
            .await
            .map_err(|error| self.0.failed("the open request cannot be saved", &error))?;
        Ok(Outcome::new(
            ActivateOutput { active: id },
            "The open request was saved.",
        ))
    }
}

// Groups

/// A new group.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewGroupInput {
    /// Name, 1 to 100 characters.
    name: String,
    /// Color.
    #[serde(default)]
    color: Option<Color>,
}

/// One group.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct OneGroupOutput {
    /// The group.
    group: GroupOutput,
}

pub(crate) struct CreateGroup(pub(crate) Arc<Engine>);

impl Command for CreateGroup {
    type Input = NewGroupInput;
    type Work = (Caller, String, Option<&'static str>);
    type Output = OneGroupOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.group_create",
            "Add a group for requests of Replay.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo("Remove the group. Its requests stay.")
    }

    async fn prepare(
        &self,
        input: &NewGroupInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        check_name(&input.name)?;
        let color = input.color.and_then(Color::stored);
        let action = changing("Add a group for requests.");
        Ok((action, (caller.clone(), input.name.clone(), color)))
    }

    async fn run(
        &self,
        (caller, name, color): Self::Work,
        _: Context,
    ) -> Result<Outcome<OneGroupOutput>, CommandError> {
        let group = self
            .0
            .project(&caller)?
            .storage
            .write(move |project, _| project.add_replay_group(&name, color, caller.actor()))
            .await
            .map_err(|error| self.0.failed("the group cannot be saved", &error))?;
        let group = group.into();
        Ok(Outcome::new(
            OneGroupOutput { group },
            "The group was added.",
        ))
    }
}

/// Changes of a group. What is left out stays.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeGroupInput {
    /// The group.
    id: ReplayGroupId,
    /// New name, 1 to 100 characters.
    #[serde(default)]
    name: Option<String>,
    /// New color.
    #[serde(default)]
    color: Option<Color>,
}

pub(crate) struct ChangeGroup(pub(crate) Arc<Engine>);

impl Command for ChangeGroup {
    type Input = ChangeGroupInput;
    type Work = (Caller, ReplayGroupId, Option<String>, Option<Color>);
    type Output = OneGroupOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.group_change",
            "Change the name or color of a group of Replay.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo(NOT_DELETED)
    }

    async fn prepare(
        &self,
        input: &ChangeGroupInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        if let Some(name) = &input.name {
            check_name(name)?;
        }
        let action = changing("Change a group of requests.");
        let work = (caller.clone(), input.id, input.name.clone(), input.color);
        Ok((action, work))
    }

    async fn run(
        &self,
        (caller, id, name, color): Self::Work,
        _: Context,
    ) -> Result<Outcome<OneGroupOutput>, CommandError> {
        let group = self
            .0
            .project(&caller)?
            .storage
            .write(move |project, _| {
                let color = color.map(Color::stored);
                project.change_replay_group(id, name.as_deref(), color, caller.actor())
            })
            .await
            .map_err(|error| self.0.failed("the group cannot be changed", &error))?;
        let group = group.into();
        Ok(Outcome::new(
            OneGroupOutput { group },
            "The group was changed.",
        ))
    }
}

/// Names a group.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupInput {
    /// The group.
    id: ReplayGroupId,
}

pub(crate) struct RemoveGroup(pub(crate) Arc<Engine>);

impl Command for RemoveGroup {
    type Input = GroupInput;
    type Work = (Caller, ReplayGroupId);
    type Output = ReplayListOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.group_remove",
            "Remove a group of Replay. Its requests stay.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo("The requests stay, so they can be put into a new group.")
    }

    async fn prepare(
        &self,
        input: &GroupInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let action = changing("Remove a group. Its requests stay in the list.");
        Ok((action, (caller.clone(), input.id)))
    }

    async fn run(
        &self,
        (caller, id): Self::Work,
        _: Context,
    ) -> Result<Outcome<ReplayListOutput>, CommandError> {
        let change = move |project: &mut Project| project.remove_replay_group(id);
        list_after(&self.0, &caller, change, "The group was removed.").await
    }
}
