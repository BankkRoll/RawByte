//! Undo and redo for local changes.
//!
//! A command that changes something returns a [`Change`]: which items it touched, their versions
//! before and after, and how to switch between the two. Undo only happens while every item still has
//! the version the change left behind. Otherwise someone else's work would be overwritten.
//!
//! The history lives in memory and holds the last changes of each actor.

mod commands;

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex},
};

use rawbyte_core::{
    Actor, CommandError, ErrorCode,
    id::{ActionId, ProjectId},
};

use crate::{BoxFuture, Caller, ObjectId, lock};

pub use commands::{HistoryInput, HistoryOutput, RedoCommand, UndoCommand};

/// Changes remembered per actor and project.
pub const MAX_CHANGES: usize = 200;

/// Version of an item, such as a counter or content hash. It must differ after every change.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version(String);

impl Version {
    /// Wraps the store's own version text.
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The version text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One item that a change touched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemChange {
    /// The item.
    pub item: ObjectId,
    /// Version before the change.
    pub before: Version,
    /// Version after the change.
    pub after: Version,
}

/// Which way to apply a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Back to the state before.
    Undo,
    /// Forward again.
    Redo,
}

/// Why a change could not be reversed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReverseError {
    /// An item does not have the expected version any more.
    Conflict {
        /// Item that changed.
        item: ObjectId,
        /// Who changed it, when known.
        by: Option<Actor>,
    },
    /// The store failed and nothing changed.
    Failed,
}

/// Switches items between two states.
pub trait Reversible: Send + Sync {
    /// Applies all items or none.
    ///
    /// `expected` holds the version each item must still have, in the order of the change. The
    /// check and the write must be one transaction. Returns the new version of each item, in the
    /// same order.
    fn apply<'a>(
        &'a self,
        direction: Direction,
        expected: &'a [Version],
    ) -> BoxFuture<'a, Result<Vec<Version>, ReverseError>>;
}

/// A finished local change that can be reversed.
#[derive(Clone)]
pub struct Change {
    items: Vec<ItemChange>,
    steps: Arc<dyn Reversible>,
}

impl Change {
    /// Describes a change.
    pub fn new(items: Vec<ItemChange>, steps: impl Reversible + 'static) -> Self {
        Self {
            items,
            steps: Arc::new(steps),
        }
    }

    /// Items that it touched.
    pub fn items(&self) -> &[ItemChange] {
        &self.items
    }
}

impl fmt::Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Change")
            .field("items", &self.items)
            .finish_non_exhaustive()
    }
}

struct Undone {
    by: Actor,
    order: u64,
}

struct Entry {
    action: ActionId,
    actor: Actor,
    command: &'static str,
    change: Change,
    undone: Option<Undone>,
    /// The last attempt met someone else's change. The entry no longer counts as the caller's last
    /// one, so older changes stay reachable, but it can still be named.
    conflicted: bool,
}

#[derive(Default)]
struct Timeline {
    entries: Vec<Entry>,
    undone: u64,
    busy: bool,
}

/// Local changes of every open project.
#[derive(Default)]
pub struct History(Mutex<HashMap<ProjectId, Timeline>>);

/// The change that an undo or redo will apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selected {
    action: ActionId,
    command: &'static str,
    items: usize,
}

impl History {
    /// Stores a finished change. The actor's own undone changes can no longer be redone.
    pub(crate) fn push(
        &self,
        caller: &Caller,
        action: ActionId,
        command: &'static str,
        change: Change,
    ) {
        let mut projects = lock(&self.0);
        let entries = &mut projects.entry(caller.project()).or_default().entries;
        entries.retain(|entry| {
            entry
                .undone
                .as_ref()
                .is_none_or(|undone| &undone.by != caller.actor())
        });
        entries.push(Entry {
            action,
            actor: caller.actor().clone(),
            command,
            change,
            undone: None,
            conflicted: false,
        });
        let own = |entry: &Entry| &entry.actor == caller.actor();
        if entries.iter().filter(|entry| own(entry)).count() > MAX_CHANGES
            && let Some(oldest) = entries.iter().position(own)
        {
            entries.remove(oldest);
        }
    }

    /// Forgets the changes of a project.
    pub fn close_project(&self, project: ProjectId) {
        lock(&self.0).remove(&project);
    }

    /// Finds the change to undo or redo.
    ///
    /// Without an action it is the caller's own last one. A person can name any action in the
    /// project, so an agent's change can be undone too.
    pub(crate) fn select(
        &self,
        caller: &Caller,
        direction: Direction,
        action: Option<ActionId>,
    ) -> Result<Selected, CommandError> {
        let projects = lock(&self.0);
        let entries = projects
            .get(&caller.project())
            .map_or(&[][..], |timeline| &timeline.entries);
        let owner = |entry: &Entry| match (&entry.undone, direction) {
            (None, Direction::Undo) => Some(entry.actor.clone()),
            (Some(undone), Direction::Redo) => Some(undone.by.clone()),
            _ => None,
        };
        let mut possible = entries.iter().filter(|entry| match (action, owner(entry)) {
            (_, None) => false,
            (None, Some(owner)) => &owner == caller.actor() && !entry.conflicted,
            (Some(action), Some(owner)) => {
                entry.action == action && (caller.is_person() || &owner == caller.actor())
            }
        });
        let entry = match direction {
            Direction::Undo => possible.next_back(),
            Direction::Redo => {
                possible.max_by_key(|entry| entry.undone.as_ref().map(|undone| undone.order))
            }
        };
        entry
            .map(|entry| Selected {
                action: entry.action,
                command: entry.command,
                items: entry.change.items.len(),
            })
            .ok_or_else(|| {
                CommandError::before_send(
                    ErrorCode::NotFound,
                    match direction {
                        Direction::Undo => "There is nothing to undo.",
                        Direction::Redo => "There is nothing to redo.",
                    },
                )
            })
    }

    /// Applies a change in one direction and returns the items it touched.
    ///
    /// Only one runs at a time per project, because each one updates versions that the others
    /// depend on. If the future is dropped halfway, the entry stays as it was, and the version
    /// check decides what a later attempt may do.
    pub(crate) async fn apply(
        &self,
        caller: &Caller,
        direction: Direction,
        action: ActionId,
    ) -> Result<Vec<ObjectId>, CommandError> {
        let project = caller.project();
        self.select(caller, direction, Some(action))?;
        let (_busy, change) = self.begin(project, action)?;
        let expected: Vec<_> = change
            .items
            .iter()
            .map(|item| match direction {
                Direction::Undo => item.after.clone(),
                Direction::Redo => item.before.clone(),
            })
            .collect();
        let result = change.steps.apply(direction, &expected).await;

        let mut projects = lock(&self.0);
        let Some(timeline) = projects.get_mut(&project) else {
            return Err(CommandError::before_send(
                ErrorCode::Cancelled,
                "The project was closed.",
            ));
        };
        match result {
            Ok(versions) => {
                timeline.renumber(direction, &change.items, &versions);
                timeline.undone = timeline.undone.saturating_add(1);
                let order = timeline.undone;
                if let Some(entry) = timeline.entry(action) {
                    entry.undone = (direction == Direction::Undo).then(|| Undone {
                        by: caller.actor().clone(),
                        order,
                    });
                    entry.conflicted = false;
                }
                Ok(change.items.into_iter().map(|item| item.item).collect())
            }
            Err(ReverseError::Conflict { item, by }) => {
                if let Some(entry) = timeline.entry(action) {
                    entry.conflicted = true;
                }
                Err(conflict(direction, &item, by.as_ref()))
            }
            Err(ReverseError::Failed) => Err(CommandError::before_send(
                ErrorCode::Internal,
                "The change could not be stored. Nothing was changed.",
            )),
        }
    }

    fn begin(
        &self,
        project: ProjectId,
        action: ActionId,
    ) -> Result<(Busy<'_>, Change), CommandError> {
        let mut projects = lock(&self.0);
        let timeline = projects.entry(project).or_default();
        if timeline.busy {
            return Err(CommandError::before_send(
                ErrorCode::Conflict,
                "Another undo or redo is still running.",
            )
            .with_next("Try again in a moment."));
        }
        let change = timeline
            .entry(action)
            .map(|entry| entry.change.clone())
            .ok_or_else(|| {
                CommandError::before_send(ErrorCode::NotFound, "This change is no longer known.")
            })?;
        timeline.busy = true;
        Ok((
            Busy {
                history: self,
                project,
            },
            change,
        ))
    }
}

fn conflict(direction: Direction, item: &ObjectId, by: Option<&Actor>) -> CommandError {
    let who = match by {
        Some(Actor::User) => "A person",
        Some(Actor::Script { .. }) => "A script",
        Some(Actor::Pack { .. }) => "A pack",
        Some(Actor::Agent { .. }) => "An agent",
        Some(Actor::McpClient { .. }) => "An MCP client",
        None => "Someone else",
    };
    let word = match direction {
        Direction::Undo => "undone",
        Direction::Redo => "redone",
    };
    CommandError::before_send(
        ErrorCode::Conflict,
        format!("{who} changed {item} in between, so this change cannot be {word}."),
    )
    .with_next("Look at the current version and edit it directly.")
}

impl Timeline {
    fn entry(&mut self, action: ActionId) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.action == action)
    }

    /// After an undo the item has its old content but often a new version number. Every remembered
    /// change that refers to the old number must follow, or undoing two changes to one item in a
    /// row would look like a conflict.
    fn renumber(&mut self, direction: Direction, items: &[ItemChange], versions: &[Version]) {
        for (item, new) in items.iter().zip(versions) {
            let old = match direction {
                Direction::Undo => &item.before,
                Direction::Redo => &item.after,
            };
            let known = self
                .entries
                .iter_mut()
                .flat_map(|entry| &mut entry.change.items)
                .filter(|known| known.item == item.item);
            for known in known {
                for version in [&mut known.before, &mut known.after] {
                    if version == old {
                        version.clone_from(new);
                    }
                }
            }
        }
    }
}

struct Busy<'a> {
    history: &'a History,
    project: ProjectId,
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        if let Some(timeline) = lock(&self.history.0).get_mut(&self.project) {
            timeline.busy = false;
        }
    }
}

#[cfg(test)]
mod tests;
