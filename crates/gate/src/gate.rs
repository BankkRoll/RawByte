//! The gate itself: when a connection may open, and when it must close.
//!
//! Lock order: the save lock, then the gate state, then a socket or the limiter. No lock is held
//! across an await.

use std::{
    collections::{HashMap, HashSet},
    io,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicI64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use rawbyte_core::{Actor, CommandError, ErrorCode, Timestamp};
use thiserror::Error;
use tokio::{runtime::Handle, sync::Notify, time::timeout};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{
    Block, GateStream, Host, LimitError, Limits, Resolve, Scheme, Scope, StartState, StopStore,
    Stopped, Target, TestKind, Upstream,
    connect::{Dialed, Socket, dial, is_this_machine},
    limits::{ConnectionSlot, Limiter, Permit},
    upstream::{Destination, open_tunnel},
};

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);
const TUNNEL_TIMEOUT: Duration = Duration::from_secs(30);

/// Most addresses tried for one connection. All of them are checked.
const MAX_ATTEMPTS: usize = 8;

/// Most times a further attempt waits for its turn under the rate limit.
const MAX_WAITS: usize = 10;

/// Longest sleep before the clock is read again, because the system's time can jump.
const MAX_SLEEP: Duration = Duration::from_secs(1);

/// What a connection is for. It follows from which value opened it, [`Gate`] or [`Control`], and
/// never from a header, a client name or any other value in a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectionClass {
    /// Traffic from a tool, pack, script, Flow or agent. In scope only.
    Target,
    /// A person's own browsing through a capture listener. It may leave scope.
    UserBrowsing,
}

/// The action is reserved for a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("only a person can do this")]
pub struct NotAPerson;

/// Why the gate refused or lost a connection.
#[derive(Debug, Error)]
pub enum GateError {
    /// Target traffic is stopped until a person resumes it.
    #[error("target traffic is stopped")]
    Stopped,
    /// Scope or a program rule does not allow it.
    #[error(transparent)]
    Blocked(#[from] Block),
    /// A limit was reached.
    #[error(transparent)]
    Limit(#[from] LimitError),
    /// The target is one of Rawbyte's own listeners.
    #[error("this address is one of Rawbyte's own listeners")]
    OwnListener,
    /// The name has no address.
    #[error("the host name could not be found")]
    Lookup(#[source] io::Error),
    /// No checked address accepted the connection.
    #[error("the target did not accept the connection")]
    Connect(#[source] io::Error),
    /// The upstream proxy could not be reached or refused the connection.
    #[error("the upstream proxy did not open the connection")]
    Upstream(#[source] io::Error),
    /// The upstream proxy was changed while the connection was being opened.
    #[error("the upstream proxy was changed, so try again")]
    UpstreamChanged,
    /// The request is for a different protocol, port or unchecked host than this connection.
    #[error("this request needs its own connection")]
    WrongConnection,
    /// The connection is already closed.
    #[error("the connection is closed")]
    Closed,
}

impl From<&GateError> for CommandError {
    fn from(error: &GateError) -> Self {
        let code = match error {
            GateError::Stopped => ErrorCode::Stopped,
            GateError::Blocked(_) | GateError::OwnListener => ErrorCode::OutOfScope,
            GateError::Limit(_) => ErrorCode::LimitReached,
            GateError::Lookup(_) => ErrorCode::NotFound,
            GateError::Connect(_) | GateError::Upstream(_) => ErrorCode::TimedOut,
            GateError::UpstreamChanged | GateError::Closed => ErrorCode::Cancelled,
            GateError::WrongConnection => ErrorCode::InvalidInput,
        };
        Self::before_send(code, error.to_string())
    }
}

/// Why traffic could not be resumed. It stays stopped.
#[derive(Debug, Error)]
pub enum ResumeError {
    /// Only a person can resume.
    #[error(transparent)]
    NotAPerson(#[from] NotAPerson),
    /// The new state could not be saved.
    #[error("the state could not be saved, so traffic stays stopped")]
    NotSaved(#[source] io::Error),
    /// Stop was pressed again in the meantime.
    #[error("stop was pressed again")]
    StoppedAgain,
}

/// The gate was started outside a Tokio runtime, so nothing could enforce expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("the gate must be started inside a Tokio runtime")]
pub struct NoRuntime;

/// Everything the gate needs to start.
pub struct Setup {
    /// What may be tested.
    pub scope: Scope,
    /// Rate, concurrency and budget.
    pub limits: Limits,
    /// How names are looked up.
    pub resolver: Box<dyn Resolve>,
    /// Where the stopped state is kept.
    pub store: Box<dyn StopStore>,
}

/// How a connection reaches its target.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Route {
    /// The checked address of the target. `None` if a proxy with reduced checks looks it up.
    pub(crate) address: Option<IpAddr>,
    /// Where the socket goes: the target itself or the upstream proxy.
    pub(crate) endpoint: SocketAddr,
}

/// What a connection holds until it closes.
struct Reserved {
    /// The first request, which was counted when the connection was opened.
    first: Permit,
    slot: ConnectionSlot,
}

pub(crate) struct Open {
    pub(crate) class: ConnectionClass,
    pub(crate) kind: TestKind,
    pub(crate) target: Target,
    pub(crate) route: Route,
    /// Requests that are running, with the target and path each one was checked for.
    pub(crate) requests: HashMap<u64, (Target, String)>,
    pub(crate) running: Arc<AtomicUsize>,
    pub(crate) first: Option<Permit>,
    socket: Arc<Socket>,
    _slot: Option<ConnectionSlot>,
}

impl Open {
    fn is_allowed(&self, scope: &Scope, now: Timestamp) -> bool {
        let check = |target: &Target, path: Option<&str>| {
            scope.check(target, path, self.kind, now).is_ok()
                && self
                    .route
                    .address
                    .is_none_or(|address| scope.check_address_for(target, address, path).is_ok())
        };
        self.class == ConnectionClass::UserBrowsing
            || (check(&self.target, None)
                && self
                    .requests
                    .values()
                    .all(|(target, path)| check(target, Some(path))))
    }

    fn reaches_own_port(&self, port: u16) -> bool {
        let Route { address, endpoint } = self.route;
        (self.target.port == port && address.is_none_or(is_this_machine))
            || (endpoint.port() == port && is_this_machine(endpoint.ip()))
    }
}

pub(crate) struct State {
    pub(crate) scope: Arc<Scope>,
    /// Cancelled by stop, and replaced by resume. An attempt keeps the one it started with, so
    /// resuming never revives it.
    pub(crate) run: CancellationToken,
    /// Counts every press, so that resuming notices one that arrives while it saves.
    stops: u64,
    pub(crate) next_id: u64,
    pub(crate) open: HashMap<u64, Open>,
    pub(crate) own_ports: HashSet<u16>,
    pub(crate) upstream: Option<Arc<Upstream>>,
}

impl State {
    fn check(
        &self,
        class: ConnectionClass,
        target: &Target,
        kind: TestKind,
    ) -> Result<(), GateError> {
        if self.run.is_cancelled() {
            return Err(GateError::Stopped);
        }
        if class == ConnectionClass::Target {
            self.scope.check(target, None, kind, Timestamp::now())?;
        }
        Ok(())
    }

    fn check_address(
        &self,
        class: ConnectionClass,
        target: &Target,
        address: IpAddr,
    ) -> Result<(), GateError> {
        self.check_own_listener(address, target.port)?;
        if class == ConnectionClass::Target {
            self.scope.check_address(target, address)?;
        }
        Ok(())
    }

    pub(crate) fn check_own_listener(&self, address: IpAddr, port: u16) -> Result<(), GateError> {
        if self.own_ports.contains(&port) && is_this_machine(address) {
            return Err(GateError::OwnListener);
        }
        Ok(())
    }

    pub(crate) const fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        id
    }

    fn close_where(&mut self, mut must_close: impl FnMut(&Open) -> bool) -> usize {
        let before = self.open.len();
        self.open.retain(|_, connection| {
            let close = must_close(connection);
            if close {
                connection.socket.close();
            }
            !close
        });
        before.saturating_sub(self.open.len())
    }
}

pub(crate) struct Shared {
    state: Mutex<State>,
    pub(crate) limiter: Limiter,
    resolver: Box<dyn Resolve>,
    store: Box<dyn StopStore>,
    /// Held while saving, so that the saved state always matches the last action.
    saving: Mutex<()>,
    /// Milliseconds at which open connections must be checked again, or `i64::MAX`.
    next_check: AtomicI64,
    next_check_changed: Arc<Notify>,
    _watcher: DropGuard,
}

impl Shared {
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn saving(&self) -> MutexGuard<'_, ()> {
        self.saving.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close_disallowed(&self, state: &mut State) -> usize {
        let now = Timestamp::now();
        let scope = Arc::clone(&state.scope);
        let closed = state.close_where(|connection| !connection.is_allowed(&scope, now));
        self.plan_next_check(state, now);
        closed
    }

    fn plan_next_check(&self, state: &State, now: Timestamp) {
        let next = if state.open.is_empty() {
            None
        } else {
            state.scope.next_check(now)
        };
        let next = next.map_or(i64::MAX, Timestamp::as_millis);
        if self.next_check.swap(next, Ordering::SeqCst) != next {
            self.next_check_changed.notify_one();
        }
    }

    /// Closes connections whose time has passed, if any could have. It is cheap enough to run
    /// before every read and write.
    pub(crate) fn enforce_time(&self) {
        if Timestamp::now().as_millis() >= self.next_check.load(Ordering::SeqCst) {
            self.close_disallowed(&mut self.state());
        }
    }

    /// Enforces time limits on connections that nobody reads or writes.
    async fn watch(shared: Weak<Self>, changed: Arc<Notify>) {
        loop {
            let Some(next) = shared.upgrade().map(|shared| {
                shared.enforce_time();
                shared.next_check.load(Ordering::SeqCst)
            }) else {
                return;
            };
            if next == i64::MAX {
                changed.notified().await;
            } else {
                let left = next.saturating_sub(Timestamp::now().as_millis());
                let left = Duration::from_millis(u64::try_from(left).unwrap_or(0));
                // Waking early or late is harmless, because the clock is read again.
                let _ = timeout(left.min(MAX_SLEEP), changed.notified()).await;
            }
        }
    }
}

/// Opens checked connections to targets, and closes them when they are no longer allowed.
///
/// It is safe to give to any tool. It cannot leave scope, change scope or resume:
///
/// ```compile_fail,E0599
/// # async fn tool(gate: rawbyte_gate::Gate, target: rawbyte_gate::Target) {
/// gate.browse(&target).await;
/// # }
/// ```
#[derive(Clone)]
pub struct Gate(pub(crate) Arc<Shared>);

impl Gate {
    /// Starts the gate inside a Tokio runtime. If the saved state says stopped, or cannot be read,
    /// the gate starts stopped.
    pub fn start(setup: Setup) -> Result<(Self, Control), NoRuntime> {
        let runtime = Handle::try_current().map_err(|_| NoRuntime)?;
        let start_state = StartState::read(setup.store.as_ref());
        let run = CancellationToken::new();
        if !start_state.is_running() {
            run.cancel();
        }
        let watcher = CancellationToken::new();
        let next_check_changed = Arc::new(Notify::new());
        let gate = Self(Arc::new(Shared {
            state: Mutex::new(State {
                scope: Arc::new(setup.scope),
                run,
                stops: 0,
                next_id: 0,
                open: HashMap::new(),
                own_ports: HashSet::new(),
                upstream: None,
            }),
            limiter: Limiter::new(setup.limits),
            resolver: setup.resolver,
            store: setup.store,
            saving: Mutex::new(()),
            next_check: AtomicI64::new(i64::MAX),
            next_check_changed: Arc::clone(&next_check_changed),
            _watcher: watcher.clone().drop_guard(),
        }));
        let watch = Shared::watch(Arc::downgrade(&gate.0), next_check_changed);
        runtime.spawn(async move { watcher.run_until_cancelled(watch).await });
        let control = Control {
            gate: gate.clone(),
            start_state,
        };
        Ok((gate, control))
    }

    /// Closes every connection, ends every attempt to open one, and refuses new ones. Anyone may
    /// stop.
    ///
    /// Sockets are closed before the state is saved, and data waiting in the system's send buffer
    /// is discarded.
    pub fn stop(&self) -> Stopped {
        let closed = {
            let mut state = self.0.state();
            state.run.cancel();
            state.stops = state.stops.wrapping_add(1);
            state.close_where(|_| true)
        };
        let _saving = self.0.saving();
        // A person may have resumed while this call waited, and that is then the last action.
        let saved = if self.is_stopped() {
            self.0.store.save(true)
        } else {
            Ok(())
        };
        Stopped { closed, saved }
    }

    /// Whether traffic is stopped.
    pub fn is_stopped(&self) -> bool {
        self.0.state().run.is_cancelled()
    }

    /// Number of open connections.
    pub fn open_connections(&self) -> usize {
        self.0.state().open.len()
    }

    /// Requests counted against the budget since the gate started.
    pub fn used_requests(&self) -> u64 {
        self.0.limiter.used()
    }

    /// Whether a proxy looks up names itself, which a person accepted. Show it next to the scope.
    pub fn has_reduced_checks(&self) -> bool {
        let state = self.0.state();
        state
            .upstream
            .as_ref()
            .is_some_and(|upstream| upstream.has_reduced_checks())
    }

    /// Opens a connection to a target in scope, after every check has passed.
    ///
    /// 1. Refuse if stopped, out of scope, outside testing hours or a banned kind of test.
    /// 2. Reserve rate, concurrency and budget.
    /// 3. Look up the name once and check every address. One bad address refuses them all.
    /// 4. Connect to a checked address, never to the name.
    /// 5. Check again, because everything may have changed while waiting.
    ///
    /// For HTTP, call [`GateStream::requests`] and announce every request on the connection.
    /// Dropping the returned future ends the attempt.
    pub async fn connect(&self, target: &Target, kind: TestKind) -> Result<GateStream, GateError> {
        self.open(ConnectionClass::Target, target, kind).await
    }

    async fn open(
        &self,
        class: ConnectionClass,
        target: &Target,
        kind: TestKind,
    ) -> Result<GateStream, GateError> {
        let run = {
            let state = self.0.state();
            state.check(class, target, kind)?;
            state.run.clone()
        };
        run.run_until_cancelled(self.attempt(&run, class, target, kind))
            .await
            .unwrap_or(Err(GateError::Stopped))
    }

    async fn attempt(
        &self,
        run: &CancellationToken,
        class: ConnectionClass,
        target: &Target,
        kind: TestKind,
    ) -> Result<GateStream, GateError> {
        let mut reserved = match class {
            ConnectionClass::Target => Some(self.reserve(&target.host)?),
            ConnectionClass::UserBrowsing => None,
        };
        let upstream = self.0.state().upstream.clone();
        let proxies = match upstream.as_deref() {
            Some(upstream) => self.find_proxy(upstream).await?,
            None => Vec::new(),
        };
        let addresses = self
            .find_addresses(class, target, upstream.as_deref())
            .await?;

        let mut last_error = GateError::Connect(io::ErrorKind::AddrNotAvailable.into());
        for (index, address) in addresses.into_iter().take(MAX_ATTEMPTS).enumerate() {
            if index > 0
                && let Some(reserved) = &mut reserved
            {
                self.pay_for_retry(reserved, &target.host).await?;
            }
            // Resuming replaces the state's own token, so this attempt has to look at its own.
            if run.is_cancelled() {
                return Err(GateError::Stopped);
            }
            self.0.state().check(class, target, kind)?;
            let reached = match (upstream.as_deref(), address) {
                (None, Some(address)) => {
                    let endpoint = SocketAddr::new(address, target.port);
                    dial(endpoint)
                        .await
                        .map(|dialed| (endpoint, dialed))
                        .map_err(GateError::Connect)
                }
                (Some(upstream), address) => tunnel(upstream, &proxies, target, address)
                    .await
                    .map_err(GateError::Upstream),
                // Only a proxy with reduced checks leaves out the address.
                (None, None) => Err(GateError::UpstreamChanged),
            };
            match reached {
                Ok((endpoint, dialed)) => {
                    let route = Route { address, endpoint };
                    let attempt = Attempt {
                        run,
                        class,
                        kind,
                        target,
                        route,
                        upstream: upstream.as_ref(),
                    };
                    return self.register(&attempt, dialed, reserved);
                }
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    fn reserve(&self, host: &Host) -> Result<Reserved, LimitError> {
        let now = Instant::now();
        let slot = self.0.limiter.open(host, now)?;
        let first = self.0.limiter.reserve(&[host], now)?;
        Ok(Reserved { first, slot })
    }

    /// Counts an attempt to a further address like any other request. It waits for its turn,
    /// because a refusal would make every name with two addresses fail.
    async fn pay_for_retry(&self, reserved: &mut Reserved, host: &Host) -> Result<(), LimitError> {
        reserved.first.release();
        let mut waits = 0..MAX_WAITS;
        loop {
            match self.0.limiter.reserve(&[host], Instant::now()) {
                Ok(permit) => {
                    reserved.first = permit;
                    return Ok(());
                }
                Err(LimitError::Rate(wait)) if waits.next().is_some() => {
                    tokio::time::sleep(wait).await;
                }
                Err(error) => return Err(error),
            }
        }
    }

    async fn find_proxy(&self, upstream: &Upstream) -> Result<Vec<SocketAddr>, GateError> {
        let found = self
            .lookup(&upstream.host)
            .await
            .map_err(GateError::Upstream)?;
        let state = self.0.state();
        for address in &found {
            state.check_own_listener(*address, upstream.port)?;
        }
        Ok(found
            .into_iter()
            .map(|address| SocketAddr::new(address, upstream.port))
            .collect())
    }

    /// Returns every address of the target, all checked, or a single `None` when a proxy with
    /// reduced checks looks up the name.
    async fn find_addresses(
        &self,
        class: ConnectionClass,
        target: &Target,
        upstream: Option<&Upstream>,
    ) -> Result<Vec<Option<IpAddr>>, GateError> {
        if target.host.name().is_some() && upstream.is_some_and(Upstream::has_reduced_checks) {
            // The name could lead back to this machine, so the port alone decides.
            if self.0.state().own_ports.contains(&target.port) {
                return Err(GateError::OwnListener);
            }
            return Ok(vec![None]);
        }
        let found = self.lookup(&target.host).await.map_err(GateError::Lookup)?;
        let state = self.0.state();
        for address in &found {
            state.check_address(class, target, *address)?;
        }
        Ok(found.into_iter().map(Some).collect())
    }

    pub(crate) async fn lookup(&self, host: &Host) -> io::Result<Vec<IpAddr>> {
        if let Some(address) = host.ip() {
            return Ok(vec![address]);
        }
        let name = host.name().unwrap_or_default();
        let found = timeout(LOOKUP_TIMEOUT, self.0.resolver.resolve(name))
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))?;
        let mut seen = HashSet::new();
        let found: Vec<IpAddr> = found
            .into_iter()
            .map(|address| address.to_canonical())
            .filter(|address| seen.insert(*address))
            .collect();
        if found.is_empty() {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(found)
    }

    /// Repeats every check and adds the connection in one step, so that a stop or a new scope
    /// either comes first and refuses it, or comes later and closes it.
    fn register(
        &self,
        attempt: &Attempt<'_>,
        dialed: Dialed,
        reserved: Option<Reserved>,
    ) -> Result<GateStream, GateError> {
        let &Attempt {
            run,
            class,
            kind,
            target,
            route,
            upstream,
        } = attempt;
        let mut state = self.0.state();
        if run.is_cancelled() {
            return Err(GateError::Stopped);
        }
        let same_upstream = match (upstream, &state.upstream) {
            (Some(used), Some(current)) => Arc::ptr_eq(used, current),
            (None, None) => true,
            _ => false,
        };
        if !same_upstream {
            return Err(GateError::UpstreamChanged);
        }
        state.check(class, target, kind)?;
        state.check_own_listener(route.endpoint.ip(), route.endpoint.port())?;
        match route.address {
            Some(address) => state.check_address(class, target, address)?,
            None if state.own_ports.contains(&target.port) => return Err(GateError::OwnListener),
            None => {}
        }
        let id = state.take_id();
        let socket = Arc::new(Socket::new(dialed));
        let running = Arc::new(AtomicUsize::new(0));
        let (first, slot) = reserved
            .map(|reserved| (reserved.first, reserved.slot))
            .unzip();
        state.open.insert(
            id,
            Open {
                class,
                kind,
                target: target.clone(),
                route,
                requests: HashMap::new(),
                running: Arc::clone(&running),
                first,
                socket: Arc::clone(&socket),
                _slot: slot,
            },
        );
        self.0.plan_next_check(&state, Timestamp::now());
        drop(state);
        // Requests travel readable here, so the gate can insist that each one is announced.
        let must_announce = class == ConnectionClass::Target && target.scheme == Scheme::Http;
        Ok(GateStream::new(
            self.clone(),
            id,
            class,
            route.address,
            socket,
            must_announce.then_some(running),
        ))
    }
}

struct Attempt<'a> {
    run: &'a CancellationToken,
    class: ConnectionClass,
    kind: TestKind,
    target: &'a Target,
    route: Route,
    upstream: Option<&'a Arc<Upstream>>,
}

async fn tunnel(
    upstream: &Upstream,
    proxies: &[SocketAddr],
    target: &Target,
    address: Option<IpAddr>,
) -> io::Result<(SocketAddr, Dialed)> {
    let destination = match (address, target.host.name()) {
        (Some(address), _) => Destination::Address(SocketAddr::new(address, target.port)),
        (None, Some(name)) => Destination::Name(name, target.port),
        (None, None) => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let mut last_error = io::Error::from(io::ErrorKind::AddrNotAvailable);
    for &proxy in proxies.iter().take(MAX_ATTEMPTS) {
        match dial(proxy).await {
            Ok(mut dialed) => {
                // Another proxy address is not tried after this point, because the target may
                // already have been contacted.
                let opened = open_tunnel(upstream.protocol, &mut dialed, destination);
                return timeout(TUNNEL_TIMEOUT, opened)
                    .await
                    .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
                    .map(|()| (proxy, dialed));
            }
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

/// The engine's own handle. It can leave scope and change the rules.
///
/// SECURITY: never give this to a tool, pack, script, Flow or agent, nor to a browser that one of
/// them controls. It cannot be cloned, so a review can follow where the single value goes. The
/// listener that receives a person's own browsing is the only component that calls
/// [`Control::browse`].
pub struct Control {
    gate: Gate,
    start_state: StartState,
}

impl Control {
    /// What the saved state said when the gate started.
    pub const fn start_state(&self) -> &StartState {
        &self.start_state
    }

    /// Opens a connection for a person's own browsing. It may leave scope and has no limits, but
    /// it obeys the stop switch and never reaches Rawbyte's own listeners.
    pub async fn browse(&self, target: &Target) -> Result<GateStream, GateError> {
        self.gate
            .open(ConnectionClass::UserBrowsing, target, TestKind::Manual)
            .await
    }

    /// Allows new connections again, after saving that decision.
    pub fn resume(&self, actor: &Actor) -> Result<(), ResumeError> {
        require_person(actor)?;
        let shared = &self.gate.0;
        let _saving = shared.saving();
        let stops = {
            let state = shared.state();
            if !state.run.is_cancelled() {
                return Ok(());
            }
            state.stops
        };
        shared.store.save(false).map_err(ResumeError::NotSaved)?;
        let mut state = shared.state();
        // Whoever pressed stop during the save is waiting to save it again.
        if state.stops != stops {
            return Err(ResumeError::StoppedAgain);
        }
        state.run = CancellationToken::new();
        Ok(())
    }

    /// Replaces the scope and closes connections it no longer allows. Returns how many.
    pub fn set_scope(&self, actor: &Actor, scope: Scope) -> Result<usize, NotAPerson> {
        require_person(actor)?;
        let shared = &self.gate.0;
        let mut state = shared.state();
        state.scope = Arc::new(scope);
        Ok(shared.close_disallowed(&mut state))
    }

    /// Replaces the limits. Requests that were already counted still count.
    pub fn set_limits(&self, actor: &Actor, limits: Limits) -> Result<(), NotAPerson> {
        require_person(actor)?;
        self.gate.0.limiter.set(limits);
        Ok(())
    }

    /// Sends all connections through this proxy, or directly. It closes every open connection,
    /// because each one took the old route. Returns how many.
    pub fn set_upstream(
        &self,
        actor: &Actor,
        upstream: Option<Upstream>,
    ) -> Result<usize, NotAPerson> {
        require_person(actor)?;
        let mut state = self.gate.0.state();
        state.upstream = upstream.map(Arc::new);
        Ok(state.close_where(|_| true))
    }

    /// Marks a local port as one of Rawbyte's listeners, which can never be a target, and closes
    /// connections to it. Call it before the listener accepts anything. Returns how many closed.
    pub fn protect_port(&self, port: u16) -> usize {
        let mut state = self.gate.0.state();
        state.own_ports.insert(port);
        state.close_where(|connection| connection.reaches_own_port(port))
    }

    /// Ends the protection of a port, after its listener has closed.
    pub fn release_port(&self, port: u16) {
        self.gate.0.state().own_ports.remove(&port);
    }
}

fn require_person(actor: &Actor) -> Result<(), NotAPerson> {
    if actor.is_person() {
        Ok(())
    } else {
        Err(NotAPerson)
    }
}
