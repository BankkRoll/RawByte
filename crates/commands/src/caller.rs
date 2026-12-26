//! Who is calling, as the engine knows it.

use rawbyte_core::{
    Actor,
    id::{IdentityId, ProjectId, RunId},
};

use crate::{Redact, RedactError, Redacted};

/// Longest shown name of a script or pack, in characters.
const SHOWN_NAME: usize = 200;

/// The source of a call and where it applies.
///
/// SECURITY: the engine builds this from the connection a call arrived on. It cannot be
/// deserialized, so nothing in a command's input can change it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Caller {
    actor: Actor,
    project: ProjectId,
    run: Option<RunId>,
    identity: Option<IdentityId>,
}

impl Caller {
    /// Describes a caller. An agent's run is taken from the actor.
    pub fn new(actor: Actor, project: ProjectId) -> Self {
        let run = match actor {
            Actor::Agent { run } => Some(run),
            _ => None,
        };
        Self {
            actor,
            project,
            run,
            identity: None,
        }
    }

    /// Sets the run for a script, pack or MCP client. An agent keeps the run in its actor.
    #[must_use]
    pub fn in_run(mut self, run: RunId) -> Self {
        if !matches!(self.actor, Actor::Agent { .. }) {
            self.run = Some(run);
        }
        self
    }

    /// Sets the identity this caller normally works as. Using any other one is a separate decision.
    #[must_use]
    pub const fn as_identity(mut self, identity: IdentityId) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Who is calling.
    pub const fn actor(&self) -> &Actor {
        &self.actor
    }

    /// Project the call applies to.
    pub const fn project(&self) -> ProjectId {
        self.project
    }

    /// Run the call belongs to.
    pub const fn run(&self) -> Option<RunId> {
        self.run
    }

    /// Identity the caller normally works as.
    pub const fn identity(&self) -> Option<IdentityId> {
        self.identity
    }

    /// Whether a person is calling.
    pub const fn is_person(&self) -> bool {
        self.actor.is_person()
    }

    /// Key for permissions that last one run. Without a run there is nothing to attach them to.
    pub(crate) fn holder(&self) -> Option<Holder> {
        self.run.map(|run| Holder {
            project: self.project,
            run,
            actor: self.actor.clone(),
        })
    }

    /// The actor for a record or a question. Script and pack names come from files, so they are
    /// treated like any other outside text.
    pub(crate) fn shown_actor(&self, redactor: &dyn Redact) -> Result<Actor, RedactError> {
        let clean = |name: &str| {
            Redacted::short(redactor, self.project, name, SHOWN_NAME).map(Redacted::into_string)
        };
        Ok(match &self.actor {
            Actor::Script { name } => Actor::Script { name: clean(name)? },
            Actor::Pack { name } => Actor::Pack { name: clean(name)? },
            other => other.clone(),
        })
    }

    /// Whether this caller may see and control something that `owner` started.
    pub(crate) fn controls(&self, owner: &Self) -> bool {
        self.project == owner.project
            && (self.is_person() || (self.actor == owner.actor && self.run == owner.run))
    }
}

/// One actor in one run of one project.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Holder {
    /// Project the permission applies to.
    pub project: ProjectId,
    /// Run the permission ends with.
    pub run: RunId,
    /// Actor that may use it.
    pub actor: Actor,
}

#[cfg(test)]
mod tests {
    use rawbyte_core::{
        Actor,
        id::{ClientId, ProjectId, RunId},
    };

    use super::Caller;

    #[test]
    fn an_agent_cannot_be_moved_to_another_run() {
        let run = RunId::new();
        let caller = Caller::new(Actor::Agent { run }, ProjectId::new()).in_run(RunId::new());
        assert_eq!(caller.run(), Some(run));
    }

    #[test]
    fn only_the_owner_and_a_person_in_the_project_have_control() {
        let project = ProjectId::new();
        let owner = Caller::new(Actor::Agent { run: RunId::new() }, project);
        let client = Actor::McpClient {
            client: ClientId::new(),
        };
        assert!(owner.controls(&owner));
        assert!(Caller::new(Actor::User, project).controls(&owner));
        assert!(!Caller::new(Actor::User, ProjectId::new()).controls(&owner));
        assert!(!Caller::new(client, project).controls(&owner));
        assert!(!owner.controls(&Caller::new(Actor::User, project)));
    }
}
