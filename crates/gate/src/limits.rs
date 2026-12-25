//! Rate, concurrency and request budgets, shared by every tool.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use thiserror::Error;

use crate::Host;

/// Idle hosts are forgotten once this many are tracked.
const MAX_TRACKED: usize = 10_000;

/// Limits that apply to target traffic. The defaults come from the agent run limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Requests per second for each host.
    pub per_second: u32,
    /// Requests at the same time for each host.
    pub at_once: u32,
    /// Requests in total, if limited.
    pub budget: Option<u64>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_second: 5,
            at_once: 4,
            budget: None,
        }
    }
}

/// Why a request must wait or stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum LimitError {
    /// Too many requests to this host in the last second.
    #[error("the rate limit allows the next request in {} ms", .0.as_millis())]
    Rate(Duration),
    /// Too many requests to this host are running.
    #[error("too many requests to this host are running")]
    Concurrency,
    /// The total budget is used up.
    #[error("the request budget is used up")]
    Budget,
}

#[derive(Debug)]
struct HostState {
    running: u32,
    next: Instant,
}

#[derive(Debug)]
struct State {
    limits: Limits,
    used: u64,
    hosts: HashMap<Host, HostState>,
}

/// Counts requests across every tool, so running tools in parallel cannot multiply the rate.
#[derive(Clone, Debug)]
pub(crate) struct Limiter(Arc<Mutex<State>>);

impl Limiter {
    pub(crate) fn new(limits: Limits) -> Self {
        Self(Arc::new(Mutex::new(State {
            limits,
            used: 0,
            hosts: HashMap::new(),
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reserves one request. The slot is released when the permit is dropped.
    ///
    /// Requests are spaced evenly instead of sent in a burst each second, which is easier on the
    /// target and never exceeds the program's limit in any one-second window.
    pub(crate) fn reserve(&self, host: &Host, now: Instant) -> Result<Permit, LimitError> {
        let mut state = self.state();
        let limits = state.limits;
        if limits.budget.is_some_and(|budget| state.used >= budget) {
            return Err(LimitError::Budget);
        }
        if state.hosts.len() >= MAX_TRACKED {
            state
                .hosts
                .retain(|_, host| host.running > 0 || host.next > now);
        }
        let entry = state.hosts.entry(host.clone()).or_insert(HostState {
            running: 0,
            next: now,
        });
        if entry.running >= limits.at_once {
            return Err(LimitError::Concurrency);
        }
        if entry.next > now {
            return Err(LimitError::Rate(entry.next.duration_since(now)));
        }
        let Some(gap) = Duration::from_secs(1).checked_div(limits.per_second) else {
            return Err(LimitError::Rate(Duration::MAX));
        };
        entry.running = entry.running.saturating_add(1);
        entry.next = now.checked_add(gap).unwrap_or(now);
        state.used = state.used.saturating_add(1);
        Ok(Permit {
            limiter: self.clone(),
            host: host.clone(),
        })
    }
}

/// A reserved request slot.
#[derive(Debug)]
pub struct Permit {
    limiter: Limiter,
    host: Host,
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(host) = self.limiter.state().hosts.get_mut(&self.host) {
            host.running = host.running.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{LimitError, Limiter, Limits};
    use crate::Host;

    fn host(name: &str) -> Host {
        Host::parse(name).unwrap()
    }

    #[test]
    fn spaces_requests_evenly() {
        let limiter = Limiter::new(Limits::default());
        let start = Instant::now();
        drop(limiter.reserve(&host("a.test"), start).unwrap());
        assert_eq!(
            limiter.reserve(&host("a.test"), start).unwrap_err(),
            LimitError::Rate(Duration::from_millis(200))
        );
        assert!(limiter.reserve(&host("b.test"), start).is_ok());
        let later = start + Duration::from_millis(200);
        assert!(limiter.reserve(&host("a.test"), later).is_ok());
    }

    #[test]
    fn never_exceeds_the_rate_in_any_second() {
        let limiter = Limiter::new(Limits::default());
        let start = Instant::now();
        let sent: Vec<u64> = (0..3000)
            .filter(|&ms| {
                limiter
                    .reserve(&host("a.test"), start + Duration::from_millis(ms))
                    .is_ok()
            })
            .collect();
        for first in &sent {
            let window = sent.iter().filter(|t| (*first..first + 1000).contains(t));
            assert!(window.count() <= 5);
        }
    }

    #[test]
    fn releases_a_slot_when_the_permit_is_dropped() {
        let limiter = Limiter::new(Limits {
            per_second: 1000,
            at_once: 2,
            budget: None,
        });
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let first = limiter.reserve(&host("a.test"), at(0)).unwrap();
        let _second = limiter.reserve(&host("a.test"), at(1)).unwrap();
        assert_eq!(
            limiter.reserve(&host("a.test"), at(2)).unwrap_err(),
            LimitError::Concurrency
        );
        drop(first);
        assert!(limiter.reserve(&host("a.test"), at(3)).is_ok());
    }

    #[test]
    fn a_budget_counts_every_host() {
        let limiter = Limiter::new(Limits {
            budget: Some(2),
            ..Limits::default()
        });
        let now = Instant::now();
        drop(limiter.reserve(&host("a.test"), now).unwrap());
        drop(limiter.reserve(&host("b.test"), now).unwrap());
        assert_eq!(
            limiter.reserve(&host("c.test"), now).unwrap_err(),
            LimitError::Budget
        );
    }

    #[test]
    fn a_zero_rate_blocks_instead_of_dividing_by_zero() {
        let limiter = Limiter::new(Limits {
            per_second: 0,
            ..Limits::default()
        });
        assert!(limiter.reserve(&host("a.test"), Instant::now()).is_err());
    }
}
