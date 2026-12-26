//! Where a request belongs, and which connections it may use.

use std::sync::Arc;

use rawbyte_core::{Actor, Timestamp};
use rawbyte_gate::{Gate, Outcome, Query, Rule, Scope, Target, TestKind, explain::Step};

use crate::{Action, OutsideReason, Source};

/// Where a request belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// It is captured, and sent by the client that checks every reading.
    InScope,
    /// It is not captured.
    Outside(OutsideReason),
    /// Nothing may be sent.
    Stopped,
}

/// Asks the scope about a request, or about a connection if there is no path.
///
/// Limits do not matter here, because the person's browsing has none and the client counts the
/// rest. Addresses do not matter either, because the gate checks them when it connects.
pub(crate) async fn route(
    gate: &Gate,
    target: &Target,
    path: Option<&str>,
    kind: TestKind,
) -> Route {
    let query = Query {
        target: target.clone(),
        path: path.map(ToOwned::to_owned),
        kind,
        lookup: false,
    };
    let explanation = gate.explain(&query).await;
    for check in explanation.checks {
        if check.outcome != Outcome::Blocked {
            continue;
        }
        return Route::Outside(match check.step {
            Step::StopSwitch => return Route::Stopped,
            Step::Exclusions => check
                .rule
                .map_or(OutsideReason::NotIncluded, OutsideReason::Excluded),
            Step::Inclusions => OutsideReason::NotIncluded,
            Step::Expiry | Step::TestingHours | Step::TestKind => OutsideReason::Closed,
            Step::Limits | Step::Lookup | Step::Address => continue,
        });
    }
    Route::InScope
}

/// A list of hosts, written like scope rules.
pub(crate) fn matches(rules: &[Rule], target: &Target) -> bool {
    Scope::new(rules.to_vec(), Vec::new(), None)
        .check_connection(target, Timestamp::now())
        .into_result()
        .is_ok()
}

/// Who made a decision about a waiting item.
///
/// SECURITY: the engine fills this in from the connection on which the command arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decider {
    /// Who it was.
    pub actor: Actor,
    /// What kind of test it is if this is not a person.
    pub kind: TestKind,
    /// What a person confirmed before this decision, if anybody was asked.
    pub confirmed: Option<Arc<Confirmed>>,
}

/// A change that a person has seen and confirmed.
///
/// SECURITY: the engine creates this only from the person's answer to a question that showed this
/// action for this item. The queue compares both, so a confirmation is of no use for another item
/// or another change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmed {
    /// Number of the waiting item.
    pub item: u64,
    /// The whole change.
    pub action: Action,
}

/// Which connections a request uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lane {
    /// The person's own browsing, without request limits.
    Browsing,
    /// A test with every limit.
    Testing(TestKind),
}

/// Chooses the connections for a request that `editor` changed, or that nobody changed.
///
/// SECURITY: this is the only place that decides it. Only what the person's browser sent, or what
/// the person edited, is browsing. Everything else is a test with limits.
pub(crate) const fn lane(source: Source, editor: Option<&Decider>) -> Lane {
    match (source, editor) {
        (Source::Tool(kind), None) => Lane::Testing(kind),
        (Source::Person, None) => Lane::Browsing,
        (source, Some(editor)) => tool_lane(source, &editor.actor, editor.kind),
    }
}

/// The same choice for something that `actor` wrote.
pub(crate) const fn tool_lane(source: Source, actor: &Actor, kind: TestKind) -> Lane {
    match source {
        Source::Tool(kind) => Lane::Testing(kind),
        Source::Person if actor.is_person() => Lane::Browsing,
        Source::Person => Lane::Testing(kind),
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_core::{
        Actor,
        id::{ClientId, RunId},
    };
    use rawbyte_gate::TestKind;

    use super::{Decider, Lane, lane};
    use crate::Source;

    #[test]
    fn only_the_person_browses() {
        let by = |actor| Decider {
            actor,
            kind: TestKind::Scan,
            confirmed: None,
        };
        let person = by(Actor::User);
        assert_eq!(lane(Source::Person, None), Lane::Browsing);
        assert_eq!(lane(Source::Person, Some(&person)), Lane::Browsing);
        for actor in [
            Actor::Script { name: "s".into() },
            Actor::Pack { name: "p".into() },
            Actor::Agent { run: RunId::new() },
            Actor::McpClient {
                client: ClientId::new(),
            },
        ] {
            let editor = by(actor);
            assert_eq!(
                lane(Source::Person, Some(&editor)),
                Lane::Testing(TestKind::Scan),
                "{editor:?}"
            );
        }
        for editor in [None, Some(&person)] {
            assert_eq!(
                lane(Source::Tool(TestKind::Crawl), editor),
                Lane::Testing(TestKind::Crawl)
            );
        }
    }
}
