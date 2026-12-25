//! Every command, and where each one applies.
//!
//! The class, preview and undo of each command follow from its definition. Nothing here
//! checks who is calling: the command layer does that before a command runs.

#![expect(
    clippy::unused_async_trait_impl,
    reason = "the trait is asynchronous, and many commands answer from memory"
)]

mod activity;
mod approval;
mod engine;
mod job;
mod project;
mod query;
mod scope;
mod shapes;
#[cfg(test)]
pub(crate) mod tests;
mod traffic;
mod transform;
#[cfg(test)]
mod typescript;

use std::{collections::BTreeMap, sync::Arc};

use rawbyte_commands::{
    Command, Registry, RegistryError,
    history::{RedoCommand, UndoCommand},
};
use rawbyte_protocol::message::Topic;

use crate::engine::Engine;

/// Which project a command applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// The engine or the list of projects. The call names no project.
    Installation,
    /// The open project. The call must name it.
    Project,
    /// The open project when the call names it, otherwise the installation.
    Either,
}

/// What the connection needs to know about a command.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Route {
    pub(crate) place: Place,
    /// What clients should read again after it succeeded.
    pub(crate) topics: &'static [Topic],
}

/// Commands and their routes by name.
pub(crate) struct Catalog {
    pub(crate) registry: Registry,
    pub(crate) routes: BTreeMap<&'static str, Route>,
    /// Exact shapes of what the engine writes. The registry describes what it would read, where
    /// an empty field may be missing.
    #[cfg(test)]
    outputs: BTreeMap<&'static str, serde_json::Value>,
}

struct Builder(Catalog);

impl Builder {
    fn add<C: Command>(
        &mut self,
        command: C,
        place: Place,
        topics: &'static [Topic],
    ) -> Result<(), RegistryError> {
        let name = command.definition().name;
        self.0.registry.register(command)?;
        self.0.routes.insert(name, Route { place, topics });
        #[cfg(test)]
        self.0
            .outputs
            .insert(name, typescript::written_schema::<C::Output>());
        Ok(())
    }
}

/// Registers every command.
pub(crate) fn catalog(engine: &Arc<Engine>) -> Result<Catalog, RegistryError> {
    use Place::{Either, Installation, Project};
    use Topic::{Approvals, Engine as Status, Jobs, Projects, Scope, Traffic};

    use crate::engine::Step;

    let mut list = Builder(Catalog {
        registry: Registry::new(),
        routes: BTreeMap::new(),
        #[cfg(test)]
        outputs: BTreeMap::new(),
    });
    let with = || Arc::clone(engine);

    list.add(engine::Status(with()), Either, &[])?;
    list.add(engine::Quit(with()), Installation, &[])?;
    list.add(engine::Stop(with()), Either, &[Status])?;
    list.add(engine::Resume(with()), Either, &[Status])?;

    list.add(project::List(with()), Installation, &[])?;
    list.add(project::Create(with()), Installation, &[Projects])?;
    list.add(
        project::Open(with()),
        Installation,
        &[Status, Projects, Scope, Traffic],
    )?;
    list.add(
        project::Close(with()),
        Installation,
        &[Status, Projects, Scope, Traffic, Approvals],
    )?;
    list.add(project::Rename(with()), Installation, &[Projects, Status])?;
    list.add(project::Duplicate(with()), Installation, &[Projects])?;
    for step in [Step::Archive, Step::Unarchive, Step::Delete, Step::Restore] {
        let command = project::Move {
            engine: with(),
            step,
        };
        list.add(command, Installation, &[Projects])?;
    }
    list.add(project::DeleteForever(with()), Installation, &[Projects])?;
    list.add(project::Status(with()), Project, &[])?;

    list.add(scope::Show(with()), Project, &[])?;
    list.add(scope::Set(with()), Project, &[Scope])?;
    list.add(scope::SetLimits(with()), Project, &[Scope])?;
    list.add(scope::Explain(with()), Project, &[])?;

    list.add(traffic::Search(with()), Project, &[])?;
    list.add(traffic::Get(with()), Project, &[])?;
    list.add(traffic::Annotate(with()), Project, &[Traffic])?;
    list.add(traffic::Pin(with()), Project, &[Traffic])?;
    list.add(traffic::Unpin(with()), Project, &[Traffic])?;

    list.add(activity::Search(with()), Either, &[])?;
    list.add(approval::List(with()), Either, &[])?;
    list.add(approval::Answer(with()), Either, &[Approvals])?;
    list.add(job::List(with()), Either, &[])?;
    list.add(job::Cancel(with()), Either, &[Jobs])?;
    let everything = &[Projects, Status, Scope, Traffic];
    let history = &engine.shared.history;
    list.add(UndoCommand::new(Arc::clone(history)), Either, everything)?;
    list.add(RedoCommand::new(Arc::clone(history)), Either, everything)?;

    list.add(query::Check, Either, &[])?;
    list.add(query::Complete, Either, &[])?;
    list.add(transform::List::default(), Either, &[])?;
    list.add(transform::Run::default(), Either, &[])?;
    list.add(transform::Suggest, Either, &[])?;
    Ok(list.0)
}

/// Imports that every command needs.
mod prelude {
    use std::collections::BTreeMap;
    pub(super) use std::sync::Arc;

    pub(super) use rawbyte_commands::{
        Action, Caller, Command, Context, Definition, Effect, Outcome, Preview,
    };
    pub(super) use rawbyte_core::{CommandError, ErrorCode, PermissionClass, Risk};
    pub(super) use schemars::JsonSchema;
    pub(super) use serde::{Deserialize, Serialize};

    use serde::{
        Deserializer,
        de::{Error as _, IgnoredAny},
    };

    pub(super) use crate::engine::Engine;

    /// Input of a command that needs none.
    #[derive(Debug, Default, JsonSchema)]
    #[schemars(deny_unknown_fields)]
    pub(crate) struct NoInput {}

    /// A derived implementation would also accept an empty list.
    impl<'de> Deserialize<'de> for NoInput {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let fields = BTreeMap::<String, IgnoredAny>::deserialize(deserializer)?;
            if fields.is_empty() {
                Ok(Self {})
            } else {
                Err(D::Error::custom("this command has no input"))
            }
        }
    }

    pub(super) fn invalid(reason: impl Into<std::borrow::Cow<'static, str>>) -> CommandError {
        CommandError::before_send(ErrorCode::InvalidInput, reason)
    }

    pub(super) fn count(number: usize) -> u64 {
        u64::try_from(number).unwrap_or(u64::MAX)
    }

    /// Describes a command that only reads.
    pub(super) fn reading(sentence: &'static str) -> Action {
        Action::new(Effect::ReadProject, Preview::new(sentence))
    }
}
