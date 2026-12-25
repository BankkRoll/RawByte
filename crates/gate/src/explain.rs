//! Every check for one target, for the scope tester and for tools that ask why.
//!
//! It calls the same functions as a real connection, in the same order, but opens nothing and
//! counts nothing.

use std::{net::IpAddr, time::Instant};

use rawbyte_core::Timestamp;
use serde::Serialize;

use crate::{Block, Gate, Scope, Target, TestKind};

/// What to explain.
#[derive(Clone, Debug)]
pub struct Query {
    /// Where the request would go.
    pub target: Target,
    /// Path of the request. Without one, path rules are judged as for a new connection.
    pub path: Option<String>,
    /// What the tool would do.
    pub kind: TestKind,
    /// Whether to look up the name. This contacts name servers, and happens only when every
    /// earlier check has passed.
    pub lookup: bool,
}

/// One check of the gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Traffic is not stopped.
    StopSwitch,
    /// The scope has not reached its end date.
    Expiry,
    /// The program allows testing at this time.
    TestingHours,
    /// No exclusion matches.
    Exclusions,
    /// An inclusion matches.
    Inclusions,
    /// The kind of test is not banned.
    TestKind,
    /// Rate, concurrency and budget allow a request now.
    Limits,
    /// The name has an address.
    Lookup,
    /// Each address may be contacted.
    Address,
}

/// How a check ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It would let the request through.
    Passed,
    /// It would block the request.
    Blocked,
    /// It did not run.
    NotChecked,
}

/// One check with its result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    /// Which check.
    pub step: Step,
    /// How it ended.
    pub outcome: Outcome,
    /// The rule that decided it, as written.
    pub rule: Option<String>,
    /// The address it was about.
    pub address: Option<IpAddr>,
    /// Why it blocked or did not run.
    pub reason: Option<String>,
}

/// The overall answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Every check passed.
    Allowed,
    /// At least one check blocks it.
    Blocked,
    /// Nothing blocks it so far, but its addresses were not checked.
    Unknown,
}

/// Every check for one target, in the order the gate runs them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Explanation {
    /// The target after normalization.
    pub target: String,
    /// The overall answer.
    pub verdict: Verdict,
    /// Whether an upstream proxy looks up names itself, so that addresses cannot be checked.
    pub reduced_checks: bool,
    /// Every check.
    pub checks: Vec<Check>,
}

impl Check {
    const fn passed(step: Step) -> Self {
        Self {
            step,
            outcome: Outcome::Passed,
            rule: None,
            address: None,
            reason: None,
        }
    }

    fn blocked(step: Step, reason: &impl ToString) -> Self {
        Self {
            outcome: Outcome::Blocked,
            reason: Some(reason.to_string()),
            ..Self::passed(step)
        }
    }

    fn skipped(step: Step, reason: &str) -> Self {
        Self {
            outcome: Outcome::NotChecked,
            reason: Some(reason.to_owned()),
            ..Self::passed(step)
        }
    }

    fn from_result(step: Step, result: Result<(), impl ToString>) -> Self {
        match result {
            Ok(()) => Self::passed(step),
            Err(error) => Self::blocked(step, &error),
        }
    }

    fn from_scope(step: Step, result: Result<Option<&str>, Block>) -> Self {
        match result {
            Ok(rule) => Self {
                rule: rule.map(ToOwned::to_owned),
                ..Self::passed(step)
            },
            Err(block) => {
                let mut check = Self::blocked(step, &block);
                if let Block::Excluded { rule } = block {
                    check.rule = Some(rule);
                }
                check
            }
        }
    }
}

impl Gate {
    /// Runs every check for a target and reports each result.
    pub async fn explain(&self, query: &Query) -> Explanation {
        let Query { target, path, .. } = query;
        let path = path.as_deref();
        let (run, upstream, mut checks) = {
            let state = self.0.state();
            let stopped = state.run.is_cancelled();
            let mut checks = vec![if stopped {
                Check::blocked(Step::StopSwitch, &"target traffic is stopped")
            } else {
                Check::passed(Step::StopSwitch)
            }];
            checks.extend(check_scope(&state.scope, query, path));
            (state.run.clone(), state.upstream.clone(), checks)
        };
        checks.push(Check::from_result(
            Step::Limits,
            self.0.limiter.check(&target.host, Instant::now()),
        ));

        let reduced_checks = upstream.is_some_and(|upstream| upstream.has_reduced_checks());
        let is_blocked =
            |checks: &[Check]| checks.iter().any(|check| check.outcome == Outcome::Blocked);
        if reduced_checks && target.host.name().is_some() {
            let own = self.0.state().own_ports.contains(&target.port);
            let reason = "the upstream proxy looks up this name";
            checks.push(Check::skipped(Step::Lookup, reason));
            checks.push(if own {
                Check::blocked(Step::Address, &crate::GateError::OwnListener)
            } else {
                Check::skipped(Step::Address, reason)
            });
        } else if target.host.name().is_some() && (is_blocked(&checks) || !query.lookup) {
            let reason = if query.lookup {
                "an earlier check blocks this target"
            } else {
                "a name lookup was not requested"
            };
            checks.push(Check::skipped(Step::Lookup, reason));
            checks.push(Check::skipped(Step::Address, reason));
        } else {
            let found = if target.host.name().is_some() {
                run.run_until_cancelled(self.lookup(&target.host)).await
            } else {
                Some(self.lookup(&target.host).await)
            };
            match found {
                None => checks.push(Check::blocked(Step::Lookup, &"target traffic was stopped")),
                Some(Err(_)) => checks.push(Check::blocked(
                    Step::Lookup,
                    &"the host name could not be found",
                )),
                Some(Ok(addresses)) => {
                    checks.push(Check::passed(Step::Lookup));
                    let state = self.0.state();
                    checks.extend(addresses.into_iter().map(|address| {
                        let own = state.check_own_listener(address, target.port);
                        let mut check = match own {
                            Err(error) => Check::blocked(Step::Address, &error),
                            Ok(()) => Check::from_scope(
                                Step::Address,
                                state
                                    .scope
                                    .check_address_for(target, address, path)
                                    .map(|()| None),
                            ),
                        };
                        check.address = Some(address);
                        check
                    }));
                }
            }
        }

        let is_complete = reduced_checks
            || !checks
                .iter()
                .any(|check| check.outcome == Outcome::NotChecked);
        let verdict = match (is_blocked(&checks), is_complete) {
            (true, _) => Verdict::Blocked,
            (false, true) => Verdict::Allowed,
            (false, false) => Verdict::Unknown,
        };
        Explanation {
            target: target.to_string(),
            verdict,
            reduced_checks,
            checks,
        }
    }
}

fn check_scope(scope: &Scope, query: &Query, path: Option<&str>) -> [Check; 5] {
    let target = &query.target;
    let now = Timestamp::now();
    [
        Check::from_scope(Step::Expiry, scope.check_expiry(now).map(|()| None)),
        Check::from_scope(Step::TestingHours, scope.check_hours(now).map(|()| None)),
        Check::from_scope(
            Step::Exclusions,
            scope.check_exclusions(target, None, path).map(|()| None),
        ),
        Check::from_scope(
            Step::Inclusions,
            scope.check_inclusions(target, path).map(Some),
        ),
        Check::from_scope(Step::TestKind, scope.check_kind(query.kind).map(|()| None)),
    ]
}
