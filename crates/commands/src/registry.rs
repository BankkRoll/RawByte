//! The list of commands and the check of their input.

use std::{collections::BTreeMap, sync::Arc};

use rawbyte_core::{Actor, CommandError, ErrorCode, PermissionClass, Risk};
use serde::Deserialize as _;
use serde_json::Value;
use thiserror::Error;

use crate::{
    BoxFuture, Caller, Policy,
    command::{Command, Definition, Outcome, Ready, Undo},
};

/// No command may accept more than this many bytes.
pub const HARD_MAX_INPUT: usize = 16 * 1024 * 1024;

const MAX_NAME: usize = 64;

/// Why a command cannot be registered.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum RegistryError {
    /// The name is not `area.action`.
    #[error("`{0}` is not a valid `area.action` name")]
    InvalidName(&'static str),
    /// The tool name has other characters than lowercase letters, digits and `_`.
    #[error("`{0}` is not a valid tool name")]
    InvalidTool(&'static str),
    /// Another command has the same name or tool name.
    #[error("`{0}` is already registered")]
    Duplicate(&'static str),
    /// The definition contradicts itself.
    #[error("`{command}` has an inconsistent definition: {problem}")]
    Inconsistent {
        /// Command name.
        command: &'static str,
        /// What does not fit together.
        problem: &'static str,
    },
    /// The input or output type cannot be checked or published.
    #[error("the {side} schema of `{command}` is not usable at `{path}`: {problem}")]
    Schema {
        /// Command name.
        command: &'static str,
        /// `input` or `output`.
        side: &'static str,
        /// Place in the schema.
        path: String,
        /// What is wrong.
        problem: &'static str,
    },
}

/// One registered command.
pub struct Registered {
    definition: Definition,
    input_schema: Value,
    output_schema: Value,
    command: Arc<dyn Erased>,
}

impl Registered {
    /// The fixed facts about the command.
    pub const fn definition(&self) -> &Definition {
        &self.definition
    }

    /// JSON Schema of the input.
    pub const fn input_schema(&self) -> &Value {
        &self.input_schema
    }

    /// JSON Schema of the output.
    pub const fn output_schema(&self) -> &Value {
        &self.output_schema
    }

    /// Checks size, then unknown fields and types.
    ///
    /// The typed input is built from the parsed JSON value, not from the bytes a second time. The
    /// approval hash covers that value, so both always mean the same thing.
    pub(crate) fn decode(&self, input: &[u8]) -> Result<Box<dyn Decoded>, CommandError> {
        if input.len() > self.definition.max_input {
            return Err(too_large(self.definition.max_input));
        }
        let value: Value = serde_json::from_slice(input).map_err(|error| invalid(&error))?;
        // Serde also builds a struct from a list. An empty one would pass for an input whose
        // fields are all optional.
        if !value.is_object() {
            return Err(invalid(&"expected an object"));
        }
        Arc::clone(&self.command).decode(value)
    }
}

/// Every command that exists. It is filled once at startup.
#[derive(Default)]
pub struct Registry {
    commands: BTreeMap<&'static str, Registered>,
}

impl Registry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a command after checking its definition and schemas.
    pub fn register<C: Command>(&mut self, command: C) -> Result<(), RegistryError> {
        let definition = command.definition();
        check_definition(&definition)?;
        let taken = |name: &str| {
            self.commands
                .values()
                .any(|other| other.definition.name == name || other.definition.tool == Some(name))
        };
        for name in [Some(definition.name), definition.tool]
            .into_iter()
            .flatten()
        {
            if taken(name) {
                return Err(RegistryError::Duplicate(name));
            }
        }
        let input_schema = schema::<C::Input>();
        let output_schema = schema::<C::Output>();
        check_schema(definition.name, "input", &input_schema, true)?;
        check_schema(definition.name, "output", &output_schema, false)?;
        self.commands.insert(
            definition.name,
            Registered {
                definition,
                input_schema,
                output_schema,
                command: Arc::new(Typed(Arc::new(command))),
            },
        );
        Ok(())
    }

    /// Every command, in name order. Use [`Registry::visible`] for anything a caller sees.
    pub fn all(&self) -> impl Iterator<Item = &Registered> {
        self.commands.values()
    }

    /// Commands this caller may know about, in name order.
    pub fn visible<'a>(
        &'a self,
        caller: &'a Caller,
        policy: &'a dyn Policy,
    ) -> impl Iterator<Item = &'a Registered> {
        self.all()
            .filter(move |command| may_see(&command.definition, caller, policy))
    }

    /// Finds a command by its name or tool name.
    ///
    /// SECURITY: a missing command and a hidden one give the same error, so a caller cannot find
    /// out what else exists.
    pub(crate) fn find(
        &self,
        name: &str,
        caller: &Caller,
        policy: &dyn Policy,
    ) -> Result<&Registered, CommandError> {
        self.commands
            .get(name)
            .or_else(|| self.all().find(|other| other.definition.tool == Some(name)))
            .filter(|command| may_see(&command.definition, caller, policy))
            .ok_or_else(unknown_command)
    }
}

/// SECURITY: agents and MCP clients only get what is meant to be a tool. A policy that grants too
/// much must not open the rest.
pub(crate) fn may_see(definition: &Definition, caller: &Caller, policy: &dyn Policy) -> bool {
    let needs_tool = matches!(
        caller.actor(),
        Actor::Agent { .. } | Actor::McpClient { .. }
    );
    caller.is_person()
        || (!definition.person_only
            && (definition.tool.is_some() || !needs_tool)
            && policy.may_use(caller, definition))
}

pub(crate) fn unknown_command() -> CommandError {
    CommandError::before_send(
        ErrorCode::UnknownCommand,
        "There is no such command, or it was not granted.",
    )
    .with_next("List the available commands.")
}

pub(crate) fn too_large(limit: usize) -> CommandError {
    CommandError::before_send(
        ErrorCode::TooLarge,
        format!("The input is larger than {limit} bytes."),
    )
}

fn invalid(error: &dyn std::fmt::Display) -> CommandError {
    CommandError::before_send(
        ErrorCode::InvalidInput,
        format!("The input does not match the command: {error}"),
    )
    .with_next("Check the command's input schema.")
}

fn check_definition(definition: &Definition) -> Result<(), RegistryError> {
    let command = definition.name;
    let valid_name = command.len() <= MAX_NAME
        && command
            .split_once('.')
            .is_some_and(|(area, action)| is_word(area) && is_word(action));
    if !valid_name {
        return Err(RegistryError::InvalidName(command));
    }
    if let Some(tool) = definition.tool
        && (tool.len() > MAX_NAME || !is_word(tool))
    {
        return Err(RegistryError::InvalidTool(tool));
    }
    let local = matches!(
        definition.class,
        PermissionClass::Read | PermissionClass::Write
    );
    let undo_fits = match definition.undo {
        Undo::NotNeeded => definition.class == PermissionClass::Read,
        Undo::Supported | Undo::Reverses => definition.class == PermissionClass::Write,
        Undo::Impossible { reason } => {
            definition.class != PermissionClass::Read && !reason.is_empty()
        }
    };
    let problem = if definition.summary.is_empty() {
        "the summary is empty"
    } else if !undo_fits {
        "the undo behavior does not fit the permission class"
    } else if local && definition.risk != Risk::Passive {
        "a command that sends nothing must be passive"
    } else if definition.class == PermissionClass::Send && definition.risk == Risk::Passive {
        "a command that sends cannot be passive"
    } else if definition.person_only && definition.tool.is_some() {
        "a person-only command cannot be a tool"
    } else if definition.timeout.is_zero() {
        "the time limit is zero"
    } else if definition.max_input > HARD_MAX_INPUT {
        "the input limit is above the hard limit"
    } else {
        return Ok(());
    };
    Err(RegistryError::Inconsistent { command, problem })
}

fn is_word(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_lowercase())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn schema<T: schemars::JsonSchema>() -> Value {
    schemars::SchemaGenerator::default()
        .into_root_schema_for::<T>()
        .to_value()
}

/// Requires an object at the top and, for input, no place that silently accepts unknown fields.
///
/// Serde ignores unknown fields unless a type opts out. This turns a forgotten attribute into a
/// failed start instead of an input that is quietly misread.
fn check_schema(
    command: &'static str,
    side: &'static str,
    schema: &Value,
    closed: bool,
) -> Result<(), RegistryError> {
    let problem = if schema.get("type").and_then(Value::as_str) == Some("object") {
        if !closed {
            return Ok(());
        }
        match find_open(schema, "#") {
            None => return Ok(()),
            Some(found) => found,
        }
    } else {
        ("#".to_owned(), "the top level must be an object")
    };
    Err(RegistryError::Schema {
        command,
        side,
        path: problem.0,
        problem: problem.1,
    })
}

/// Walks only the places where a schema may stand, so a field that is itself called `properties`
/// is not mistaken for a keyword.
fn find_open(schema: &Value, path: &str) -> Option<(String, &'static str)> {
    let Value::Object(keywords) = schema else {
        return (schema == &Value::Bool(true))
            .then(|| (path.to_owned(), "any value is accepted without a type"));
    };
    let has = |keyword: &str| keywords.contains_key(keyword);
    if !["type", "$ref", "enum", "const", "oneOf", "anyOf", "allOf"]
        .into_iter()
        .any(has)
    {
        return Some((path.to_owned(), "any value is accepted without a type"));
    }
    let is_object = match keywords.get("type") {
        Some(Value::String(name)) => name == "object",
        Some(Value::Array(names)) => names.iter().any(|name| name == "object"),
        _ => has("properties"),
    };
    let rest = keywords
        .get("additionalProperties")
        .or_else(|| keywords.get("unevaluatedProperties"));
    if is_object && rest.is_none_or(|rest| rest == &Value::Bool(true)) {
        return Some((path.to_owned(), "unknown fields are accepted"));
    }
    for keyword in ["properties", "$defs", "patternProperties"] {
        if let Some(Value::Object(children)) = keywords.get(keyword) {
            for (name, child) in children {
                if let found @ Some(_) = find_open(child, &format!("{path}/{keyword}/{name}")) {
                    return found;
                }
            }
        }
    }
    for keyword in ["oneOf", "anyOf", "allOf", "prefixItems"] {
        if let Some(Value::Array(children)) = keywords.get(keyword) {
            for (index, child) in children.iter().enumerate() {
                if let found @ Some(_) = find_open(child, &format!("{path}/{keyword}/{index}")) {
                    return found;
                }
            }
        }
    }
    for keyword in ["items", "additionalProperties", "unevaluatedProperties"] {
        if let Some(child) = keywords.get(keyword)
            && let found @ Some(_) = find_open(child, &format!("{path}/{keyword}"))
        {
            return found;
        }
    }
    None
}

trait Erased: Send + Sync {
    fn decode(self: Arc<Self>, value: Value) -> Result<Box<dyn Decoded>, CommandError>;
}

/// Checked input together with the command it belongs to.
pub(crate) trait Decoded: Send + Sync {
    fn input(&self) -> &Value;
    fn prepare<'a>(&'a self, caller: &'a Caller) -> BoxFuture<'a, Result<Ready, CommandError>>;
}

struct Typed<C>(Arc<C>);

impl<C: Command> Erased for Typed<C> {
    fn decode(self: Arc<Self>, value: Value) -> Result<Box<dyn Decoded>, CommandError> {
        let input = C::Input::deserialize(&value).map_err(|error| invalid(&error))?;
        Ok(Box::new(Bound {
            command: Arc::clone(&self.0),
            input,
            value,
        }))
    }
}

struct Bound<C: Command> {
    command: Arc<C>,
    input: C::Input,
    value: Value,
}

impl<C: Command> Decoded for Bound<C> {
    fn input(&self) -> &Value {
        &self.value
    }

    fn prepare<'a>(&'a self, caller: &'a Caller) -> BoxFuture<'a, Result<Ready, CommandError>> {
        Box::pin(async move {
            let (action, work) = self.command.prepare(&self.input, caller).await?;
            let command = Arc::clone(&self.command);
            Ok(Ready {
                action,
                run: Box::new(move |context| {
                    Box::pin(async move { Ok(to_json(command.run(work, context).await?)) })
                }),
            })
        })
    }
}

/// The work is already done here, so a result that cannot be shown must not look like a failure
/// that is safe to repeat.
fn to_json<T: serde::Serialize>(outcome: Outcome<T>) -> Outcome<Value> {
    let (output, unreadable) = match serde_json::to_value(outcome.output) {
        Ok(output) => (output, false),
        Err(_) => (Value::Null, true),
    };
    let outcome = Outcome {
        output,
        summary: outcome.summary,
        objects: outcome.objects,
        warnings: outcome.warnings,
        next_cursor: outcome.next_cursor,
        change: outcome.change,
    };
    if unreadable {
        outcome.warning("The command finished, but its result could not be written as JSON.")
    } else {
        outcome
    }
}

#[cfg(test)]
mod tests;
