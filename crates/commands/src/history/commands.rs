//! Undo and redo as commands, so they take the same path as every other action.

use std::{future::ready, sync::Arc};

use rawbyte_core::{CommandError, ErrorCode, PermissionClass, Risk, id::ActionId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Direction, History, Selected};
use crate::{
    Action, Caller, Command, Context, Definition, Effect, ObjectId, Outcome, Preview, Undo,
};

/// Input of undo and redo.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryInput {
    /// Action to reverse, such as `act_...`. Without it, the caller's own last one.
    action: Option<String>,
}

/// Result of undo and redo.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HistoryOutput {
    /// Command whose change was reversed or repeated.
    command: &'static str,
    /// Items that changed.
    items: Vec<String>,
}

/// Reverses a local change.
pub struct UndoCommand(Arc<History>);

/// Repeats a local change that was undone.
pub struct RedoCommand(Arc<History>);

impl UndoCommand {
    /// Uses the history that the executor writes to.
    pub const fn new(history: Arc<History>) -> Self {
        Self(history)
    }
}

impl RedoCommand {
    /// Uses the history that the executor writes to.
    pub const fn new(history: Arc<History>) -> Self {
        Self(history)
    }
}

fn prepare(
    history: &History,
    direction: Direction,
    input: &HistoryInput,
    caller: &Caller,
) -> Result<(Action, Selected), CommandError> {
    let action: Option<ActionId> = input
        .action
        .as_deref()
        .map(str::parse)
        .transpose()
        .map_err(|_| {
            CommandError::before_send(
                ErrorCode::InvalidInput,
                "The action must be an identifier such as `act_...`.",
            )
        })?;
    let selected = history.select(caller, direction, action)?;
    let word = match direction {
        Direction::Undo => "Undo",
        Direction::Redo => "Redo",
    };
    let sentence = format!(
        "{word} the change made by {} ({} items).",
        selected.command, selected.items
    );
    Ok((
        Action::new(Effect::ChangeLocal, Preview::new(sentence)).body(selected.action.to_string()),
        selected,
    ))
}

async fn run(
    history: &History,
    direction: Direction,
    selected: Selected,
    context: &Context,
) -> Result<Outcome<HistoryOutput>, CommandError> {
    let items = history
        .apply(context.caller(), direction, selected.action)
        .await?;
    let output = HistoryOutput {
        command: selected.command,
        items: items.iter().map(ObjectId::to_string).collect(),
    };
    let summary = match direction {
        Direction::Undo => "The change was undone.",
        Direction::Redo => "The change was made again.",
    };
    let mut outcome = Outcome::new(output, summary);
    outcome.objects = items;
    Ok(outcome)
}

macro_rules! history_command {
    ($command:ty, $direction:expr, $name:literal, $summary:literal) => {
        impl Command for $command {
            type Input = HistoryInput;
            type Work = Selected;
            type Output = HistoryOutput;

            fn definition(&self) -> Definition {
                Definition::new($name, $summary, PermissionClass::Write, Risk::Passive)
                    .undo(Undo::Reverses)
            }

            fn prepare(
                &self,
                input: &HistoryInput,
                caller: &Caller,
            ) -> impl Future<Output = Result<(Action, Selected), CommandError>> + Send {
                ready(prepare(&self.0, $direction, input, caller))
            }

            async fn run(
                &self,
                selected: Selected,
                context: Context,
            ) -> Result<Outcome<HistoryOutput>, CommandError> {
                run(&self.0, $direction, selected, &context).await
            }
        }
    };
}

history_command!(
    UndoCommand,
    Direction::Undo,
    "history.undo",
    "Reverses the last local change, or a named one."
);
history_command!(
    RedoCommand,
    Direction::Redo,
    "history.redo",
    "Repeats the last local change that was undone, or a named one."
);
