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
mod capture;
mod chain;
mod data;
mod engine;
mod import;
mod inspect;
mod intercept;
mod job;
mod project;
mod query;
mod replay;
mod sandbox;
mod scope;
pub(crate) mod shapes;
mod stream;
#[cfg(test)]
pub(crate) mod tests;
mod traffic;
mod transform;
#[cfg(test)]
mod typescript;

use std::{collections::BTreeMap, sync::Arc};

use rawbyte_commands::{
    Command, Registry, RegistryError,
    approval::WaitForPerson,
    history::{RedoCommand, UndoCommand},
    rule::{ListRules, RevokeRule},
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

struct Builder {
    catalog: Catalog,
    is_wanted: fn(Place) -> bool,
}

impl Builder {
    fn add<C: Command>(
        &mut self,
        command: C,
        place: Place,
        topics: &'static [Topic],
    ) -> Result<(), RegistryError> {
        if !(self.is_wanted)(place) {
            return Ok(());
        }
        let name = command.definition().name;
        self.catalog.registry.register(command)?;
        self.catalog.routes.insert(name, Route { place, topics });
        #[cfg(test)]
        self.catalog
            .outputs
            .insert(name, typescript::written_schema::<C::Output>());
        Ok(())
    }
}

/// Registers every command.
pub(crate) fn catalog(engine: &Arc<Engine>) -> Result<Catalog, RegistryError> {
    catalog_of(engine, |_| true)
}

/// Registers the commands of some places only.
fn catalog_of(
    engine: &Arc<Engine>,
    is_wanted: fn(Place) -> bool,
) -> Result<Catalog, RegistryError> {
    use Place::{Either, Installation, Project};
    use Topic::{
        Approvals, Capture, Chains, Engine as Status, Jobs, Projects, Rules, Scope, Traffic,
    };

    use crate::engine::Step;

    let mut list = Builder {
        catalog: Catalog {
            registry: Registry::new(),
            routes: BTreeMap::new(),
            #[cfg(test)]
            outputs: BTreeMap::new(),
        },
        is_wanted,
    };
    let with = || Arc::clone(engine);

    list.add(engine::Status(with()), Either, &[])?;
    list.add(engine::Quit(with()), Installation, &[])?;
    list.add(engine::Stop(with()), Either, &[Status, Capture])?;
    list.add(engine::Resume(with()), Either, &[Status])?;
    list.add(sandbox::Status(with()), Either, &[])?;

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
        &[Status, Projects, Scope, Traffic, Capture, Approvals],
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
    list.add(data::Find(with()), Installation, &[])?;
    list.add(
        data::Remove(with()),
        Installation,
        &[Status, Projects, Scope, Traffic, Capture, Approvals],
    )?;

    list.add(scope::Show(with()), Project, &[])?;
    list.add(scope::Set(with()), Project, &[Scope])?;
    list.add(scope::SetLimits(with()), Project, &[Scope])?;
    list.add(scope::Explain(with()), Project, &[])?;

    list.add(traffic::Search(with()), Project, &[])?;
    list.add(traffic::Get(with()), Project, &[])?;
    list.add(stream::Messages(with()), Project, &[])?;
    list.add(inspect::Details(with()), Project, &[])?;
    list.add(inspect::Headers(with()), Project, &[])?;
    list.add(inspect::Find(with()), Project, &[])?;
    list.add(traffic::Annotate(with()), Project, &[Traffic])?;
    list.add(traffic::Pin(with()), Project, &[Traffic])?;
    list.add(traffic::Unpin(with()), Project, &[Traffic])?;
    list.add(import::Add(with()), Project, &[])?;
    list.add(import::Run(with()), Project, &[Traffic])?;

    add_capture(&mut list, engine)?;

    list.add(activity::Search(with()), Either, &[])?;
    list.add(approval::List(with()), Either, &[])?;
    list.add(approval::Read(with()), Either, &[])?;
    list.add(approval::Answer(with()), Either, &[Approvals])?;
    let waiting = WaitForPerson::new(Arc::clone(&engine.shared.approvals));
    list.add(waiting, Either, &[])?;
    let rules = &engine.shared.rules;
    list.add(ListRules::new(Arc::clone(rules)), Either, &[])?;
    list.add(RevokeRule::new(Arc::clone(rules)), Either, &[Rules])?;
    list.add(approval::EndAll(with()), Either, &[Rules])?;
    list.add(job::List(with()), Either, &[])?;
    list.add(job::Cancel(with()), Either, &[Jobs])?;
    let everything = &[Projects, Status, Scope, Traffic];
    let history = &engine.shared.history;
    list.add(UndoCommand::new(Arc::clone(history)), Either, everything)?;
    list.add(RedoCommand::new(Arc::clone(history)), Either, everything)?;

    list.add(query::Check, Either, &[])?;
    list.add(query::Complete, Either, &[])?;
    list.add(transform::List::default(), Either, &[])?;
    list.add(transform::Hold(with()), Either, &[])?;
    list.add(transform::Run::new(with()), Either, &[])?;
    list.add(transform::Read(with()), Either, &[])?;
    list.add(transform::Suggest, Either, &[])?;
    list.add(chain::List(with()), Project, &[])?;
    list.add(chain::Versions(with()), Project, &[])?;
    list.add(chain::Get(with()), Project, &[])?;
    list.add(chain::Save::new(with()), Project, &[Chains])?;
    add_replay(&mut list, engine)?;
    Ok(list.catalog)
}

/// The proxy, and what waits in it for a decision.
fn add_capture(list: &mut Builder, engine: &Arc<Engine>) -> Result<(), RegistryError> {
    use Place::{Either, Project};
    use Topic::{Capture, Traffic};

    let with = || Arc::clone(engine);
    list.add(capture::Status(with()), Project, &[])?;
    list.add(capture::Start(with()), Project, &[Capture])?;
    list.add(capture::Stop(with()), Project, &[Capture, Traffic])?;
    list.add(capture::Set(with()), Project, &[Capture])?;
    list.add(capture::ShowAuthority(with()), Either, &[])?;
    list.add(capture::ReplaceAuthority(with()), Either, &[Capture])?;
    list.add(intercept::Set(with()), Project, &[Capture])?;
    list.add(intercept::List(with()), Project, &[])?;
    list.add(intercept::Get(with()), Project, &[])?;
    for drops in [false, true] {
        let command = intercept::Release {
            engine: with(),
            drops,
        };
        list.add(command, Project, &[Capture])?;
    }
    list.add(intercept::Edit(with()), Project, &[Capture])?;
    list.add(intercept::Answer(with()), Project, &[Capture])?;
    list.add(intercept::Propose(with()), Project, &[Capture])?;
    Ok(())
}

fn add_replay(list: &mut Builder, engine: &Arc<Engine>) -> Result<(), RegistryError> {
    use Place::{Either, Project};
    use Topic::{Replay, Traffic};

    let with = || Arc::clone(engine);
    list.add(replay::tabs::List(with()), Project, &[])?;
    list.add(replay::tabs::Create(with()), Project, &[Replay])?;
    list.add(replay::tabs::Change(with()), Project, &[Replay])?;
    list.add(replay::tabs::Move(with()), Project, &[Replay])?;
    for reopens in [false, true] {
        let command = replay::tabs::Close {
            engine: with(),
            reopens,
        };
        list.add(command, Project, &[Replay])?;
    }
    // Every window opens its own request, so the others need not read the list again.
    list.add(replay::tabs::Activate(with()), Project, &[])?;
    list.add(replay::tabs::CreateGroup(with()), Project, &[Replay])?;
    list.add(replay::tabs::ChangeGroup(with()), Project, &[Replay])?;
    list.add(replay::tabs::RemoveGroup(with()), Project, &[Replay])?;
    list.add(replay::drafts::Get(with()), Project, &[])?;
    list.add(replay::drafts::Save(with()), Project, &[Replay])?;
    list.add(replay::drafts::Check(with()), Project, &[])?;
    list.add(replay::drafts::Variables, Either, &[])?;
    list.add(replay::versions::List(with()), Project, &[])?;
    list.add(replay::versions::Get(with()), Project, &[])?;
    list.add(replay::versions::Name(with()), Project, &[Replay])?;
    list.add(replay::versions::NameBranch(with()), Project, &[Replay])?;
    let sending = &[Replay, Traffic];
    list.add(replay::sending::Send(with()), Project, sending)?;
    list.add(replay::sending::CheckGroup(with()), Project, &[])?;
    list.add(replay::sending::SendGroup(with()), Project, sending)?;
    Ok(())
}

/// Imports that every command needs.
mod prelude {
    use std::collections::BTreeMap;
    pub(super) use std::sync::Arc;

    pub(super) use rawbyte_commands::{
        Action, Caller, Command, Context, Definition, Effect, Outcome, Preview,
        difference::Difference,
    };
    pub(super) use rawbyte_core::{Actor, CommandError, ErrorCode, PermissionClass, Risk};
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

    /// Who stands behind a change of controls or a deletion for good.
    ///
    /// SECURITY: the gate and the store accept only a person. The command layer runs such an
    /// action only after a person has confirmed exactly it, whoever asked for it, and no rule or
    /// plan can replace that answer. The activity record names the caller and the answer. Use this
    /// nowhere else.
    pub(super) const CONFIRMED_BY: Actor = Actor::User;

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
