//! The native boundary keeps session handles, exact plans, and trust capabilities out of JS.
use crate::actions::{Chosen, InputError};
#[cfg(target_os = "linux")]
use crate::askpass;
use crate::connect::keys::{self, ComputerKey, Keys};
use crate::connect::orca::{self, Pairing};
use crate::connect::route::{Route, Routes};
use crate::connect::{Endpoint, OtherDevice, Prepared, YardRef};
use crate::connections::{
    ConnectionStore, ConnectionSummary, ConsentedConnection, NavigationSelection, RemoveAssessment,
    TrustAssessment,
};
use crate::diagnostics::{Class, DiagnosticLog};
use crate::follow_ups::{self, FollowUp};
use crate::functions::{Function, Subyard, Unavailable};
use crate::history::{self, History};
use crate::hosts::KnownHosts;
use crate::local_fleet::{
    safe_id, safe_name, LocalFleetSnapshot, LocalYard, NativeError, OwnerInventory, YardKey,
    MAX_TEXT,
};
use crate::network::Network;
use crate::plan_facts::{ConfirmationRequest, PlanAssessment, Privilege};
use crate::protected;
use crate::protocol::*;
use crate::readiness::Readiness;
use crate::release::{Release, ReleaseId};
use crate::sessions::{self, Descriptor, Launch};
use crate::ssh::RpcMode;
use crate::transport::{self, Processes, RpcClient};
use crate::validation::name_yards;
use crate::vocabulary::ErrorCode;
use crate::{
    access::Access, integrations::Integrations, read_start::ReadStart, resources::Resources,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc, Arc, Condvar, Mutex, Weak,
};
use std::thread;
use std::time::{Duration, Instant};

mod shared_read;
pub use shared_read::AlsoAsk;

const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
/// The host compares many files for the history of its settings.
const HISTORY_TIMEOUT: Duration = Duration::from_secs(20);
/// It asks another server first and waits for that one.
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);
/// The environments take 4 seconds on a host with two processors, and longer beside other reads.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 15 });
const TIMEOUT: &str = "rpc_timeout";
/// The code for a session whose owner changed while it opened.
const REPLACED: &str = "session_replaced";
/// How often something is asked that a change of the owner made invalid.
const ATTEMPTS: usize = 3;
/// The code for a plan that is not certainly about what was chosen.
const NOT_CHOSEN: &str = "project_not_certain";
const VERIFY_PAUSE: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 500 });
const LATE: &str = "The host did not answer in time. Refresh to read this again.";
const MAX_SESSIONS: usize = 8;
/// The state of the event about a session that made room for another one.
pub const EVICTED: &str = "evicted";
const MAX_PLANS: usize = 16;
/// The first wait after a failed reconnect. It doubles up to the maximum.
const RECONNECT_BASE: Duration = Duration::from_secs(2);
const RECONNECT_MAX: Duration = Duration::from_secs(300);
/// A refused read replaces a session only from this age on: reads follow a reconnect by
/// themselves, so an owner that keeps refusing them is reconnected at most this often.
const RENEW_AGE: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(60)
};
/// How often a due renewal looks whether the operation of its session has ended.
const RENEW_RETRY: Duration = if cfg!(test) {
    Duration::from_millis(20)
} else {
    Duration::from_secs(1)
};
/// Longer than every bounded step of opening one session.
const OPENING_WAIT: Duration = Duration::from_secs(60);

pub fn product_version() -> &'static str {
    option_env!("VERANDA_PRODUCT_VERSION").unwrap_or(if cfg!(debug_assertions) {
        concat!(env!("CARGO_PKG_VERSION"), "-dev")
    } else {
        env!("CARGO_PKG_VERSION")
    })
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerandaEvent {
    pub connection_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yard: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Why an automatic reconnect or an operation failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<NativeError>,
    /// What the host still needs after an operation that succeeded.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub follow_ups: Vec<FollowUp>,
    /// Who said so, and when.
    #[serde(skip)]
    pub answer: Option<Answer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<LocalFleetSnapshot>,
}
/// The end of an operation as its host told it. Only a session that was opened later has a new login
/// and the release that is active now.
#[derive(Clone, Debug)]
pub struct Answer {
    pub host_id: String,
    pub at: Instant,
}
pub type Emit = Arc<dyn Fn(VerandaEvent) + Send + Sync>;

#[derive(Clone, Hash, PartialEq, Eq)]
struct SessionKey {
    connection: Option<String>,
    yard: Option<String>,
}
struct Session {
    rpc: RpcClient,
    _pin: Option<ConsentedConnection>,
    key: SessionKey,
    host_id: String,
    current_yard: String,
    /// The current yard's identity when this session opened; the owner process
    /// keeps serving that yard after a rename.
    yard_key: Option<YardKey>,
    initial_snapshot: Mutex<Option<InitialSnapshot>>,
    dirty: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    retired: Arc<AtomicBool>,
    /// When the monitor ends this session, which the owner refuses.
    renew_at: Mutex<Option<Instant>>,
    opened: Instant,
    last_used: Mutex<Instant>,
    refreshing: AtomicBool,
}
impl Session {
    fn answer(&self, at: Instant) -> Answer {
        Answer {
            host_id: self.host_id.clone(),
            at,
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // Dropping a cached session closes its RPC child deliberately. The
        // transport's cleanup notification is not a loss of a live session.
        self.retired.store(true, Ordering::Release);
    }
}
/// The inventory a session opened with, for the first read of it.
struct InitialSnapshot {
    epoch: u64,
    /// The operations that had ended before it was read.
    outcomes: u64,
    /// The changes of the owner that were known before it was read.
    changes: u64,
    fleet: LocalFleetSnapshot,
}
/// A plan to review, and where it can be executed.
pub enum Planned {
    Session(Box<OperationPlan>),
    Stream(Box<protected::Plan>),
}
struct HeldPlan {
    session: Arc<Session>,
    /// With the name of its yard.
    chosen: Option<(Option<String>, Chosen)>,
    command: String,
    argument_count: usize,
    plan: OperationPlan,
    expires: Instant,
    epoch: u64,
}
struct Running {
    session: Arc<Session>,
}

/// Ends one planning from another thread. Each plan needs a new one.
#[derive(Default)]
pub struct PlanCancel(Mutex<Planning>);
/// Whichever comes first decides under the lock: a cancellation or the end of the planning.
enum Planning {
    /// With the request that the owner has not answered, once it was sent.
    Waiting(Option<(Weak<Session>, String)>),
    Cancelled,
    Ended,
}
impl Default for Planning {
    fn default() -> Self {
        Self::Waiting(None)
    }
}
impl PlanCancel {
    /// Whether the planning is cancelled. After its end this does nothing and returns `false`: the
    /// execution of the plan has the same operation. Never waits for the owner; the planning stops
    /// waiting for its answer at once, also if the owner cannot be told.
    pub fn cancel(&self) -> bool {
        let mut state = self.state();
        if matches!(*state, Planning::Ended) {
            return false;
        }
        let before = std::mem::replace(&mut *state, Planning::Cancelled);
        drop(state);
        if let Planning::Waiting(Some((session, operation))) = before {
            if let Some(session) = session.upgrade() {
                session.rpc.abandon(&operation);
                let _ = session.rpc.cancel(&operation);
            }
        }
        true
    }
    /// Ends the planning, unless it was cancelled before.
    fn end(&self) -> Result<(), NativeError> {
        let mut state = self.state();
        if matches!(*state, Planning::Cancelled) {
            return Err(transport::cancelled());
        }
        *state = Planning::Ended;
        Ok(())
    }
    /// What a planning that failed reports.
    fn failed(&self, error: NativeError) -> NativeError {
        self.end().err().unwrap_or(error)
    }
    fn state(&self) -> std::sync::MutexGuard<'_, Planning> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// Queues the request under the lock, so that a cancellation cannot overtake it.
    fn begin(
        &self,
        session: &Arc<Session>,
        operation: &str,
        parameters: Value,
    ) -> Result<transport::Call, NativeError> {
        let mut state = self.state();
        if !matches!(*state, Planning::Waiting(None)) {
            return Err(transport::cancelled());
        }
        let call = session.rpc.begin("operation.plan", operation, parameters)?;
        *state = Planning::Waiting(Some((Arc::downgrade(session), operation.into())));
        Ok(call)
    }
}

/// Automatic reconnects of one connection after consecutive failures.
struct Backoff {
    failures: u32,
    /// When the monitor may try again; never, if absent.
    next: Option<Instant>,
}

/// One session being opened. Other callers wait for its result.
#[derive(Default)]
struct Opening {
    result: Mutex<Option<Result<(), NativeError>>>,
    done: Condvar,
}
impl Opening {
    fn wait(&self) -> Result<(), NativeError> {
        let result = self.result.lock().map_err(|_| unavailable())?;
        self.done
            .wait_timeout_while(result, OPENING_WAIT, |result| result.is_none())
            .map_err(|_| unavailable())?
            .0
            .clone()
            .unwrap_or_else(|| Err(capacity()))
    }
}
/// Publishes the result of an opening on every path, including a panic.
struct OpeningSlot<'a> {
    client: &'a Client,
    key: SessionKey,
    opening: Arc<Opening>,
    result: Result<(), NativeError>,
}
impl Drop for OpeningSlot<'_> {
    fn drop(&mut self) {
        if let Ok(mut openings) = self.client.opening.lock() {
            openings.remove(&self.key);
        }
        if let Ok(mut result) = self.opening.result.lock() {
            *result = Some(std::mem::replace(&mut self.result, Ok(())));
        }
        self.opening.done.notify_all();
    }
}

pub struct Client {
    store: Mutex<ConnectionStore>,
    sessions: Mutex<HashMap<SessionKey, Arc<Session>>>,
    read_scope: Mutex<Option<SessionKey>>,
    opening: Mutex<HashMap<SessionKey, Arc<Opening>>>,
    backoff: Mutex<HashMap<Option<String>, Backoff>>,
    /// When the settings or the release of an owner changed last by an operation of this client.
    renewals: Mutex<HashMap<Option<String>, Instant>>,
    /// How many changes of an owner its sessions reported, all of them together.
    changes: Arc<Mutex<HashMap<Option<String>, u64>>>,
    trust_epoch: AtomicU64,
    plans: Mutex<HashMap<String, HeldPlan>>,
    running: Mutex<HashMap<String, Running>>,
    /// Execution waiters, of sessions and of streams, that have not reported their outcome yet.
    waiters: Mutex<usize>,
    /// Counts ended operations: an inventory read before the last one is not used again.
    outcomes: AtomicU64,
    reported: Condvar,
    emit: Emit,
    wake: mpsc::SyncSender<()>,
    stopped: AtomicBool,
    launch_count: Arc<AtomicUsize>,
    processes: Processes,
    diagnostics: Arc<DiagnosticLog>,
    #[cfg(target_os = "linux")]
    passwords: std::sync::OnceLock<askpass::broker::Passwords>,
    /// Instead of the Subyard of this machine.
    #[cfg(test)]
    owner: std::sync::OnceLock<Box<TestOwner>>,
}

/// The command of a session for this yard.
#[cfg(test)]
type TestOwner = dyn Fn(Option<&str>) -> Command + Send + Sync;

/// A single provisional trust connection. Cancellation and registration share
/// one publication lock: once cancellation wins, no metadata can be registered.
/// Call cancel off the UI thread because it reaps the provisional SSH child.
#[derive(Default)]
pub struct ConnectionAttempt {
    state: Mutex<AttemptState>,
    processes: Processes,
}

#[derive(Default)]
enum AttemptState {
    #[default]
    Active,
    Cancelled,
    Finished,
}

impl ConnectionAttempt {
    pub fn cancel(&self) {
        if let Ok(mut state) = self.state.lock() {
            if matches!(*state, AttemptState::Active) {
                *state = AttemptState::Cancelled;
                self.processes.stop_accepting();
            }
        }
        self.processes.shutdown();
    }

    pub fn is_cancelled(&self) -> bool {
        self.state
            .lock()
            .map_or(true, |state| matches!(*state, AttemptState::Cancelled))
    }

    fn publish<T>(
        &self,
        change: impl FnOnce() -> Result<T, NativeError>,
    ) -> Result<T, NativeError> {
        let mut state = self.state.lock().map_err(|_| unavailable())?;
        if !matches!(*state, AttemptState::Active) {
            return Err(connection_cancelled());
        }
        let result = change();
        *state = AttemptState::Finished;
        result
    }
}

fn connection_cancelled() -> NativeError {
    NativeError::new(
        "cancelled",
        "The connection was cancelled. No server was added.",
    )
}

impl Client {
    pub fn new(root: PathBuf, emit: Emit) -> Arc<Self> {
        let (wake, receiver) = mpsc::sync_channel(1);
        let client = Arc::new(Self {
            diagnostics: DiagnosticLog::new(root.clone()),
            store: Mutex::new(ConnectionStore::new(root)),
            sessions: Mutex::new(HashMap::new()),
            read_scope: Mutex::new(None),
            opening: Mutex::new(HashMap::new()),
            backoff: Mutex::new(HashMap::new()),
            renewals: Mutex::default(),
            changes: Arc::default(),
            trust_epoch: AtomicU64::new(0),
            plans: Mutex::new(HashMap::new()),
            running: Mutex::new(HashMap::new()),
            waiters: Mutex::new(0),
            outcomes: AtomicU64::new(0),
            reported: Condvar::new(),
            emit,
            wake,
            stopped: AtomicBool::new(false),
            launch_count: Arc::new(AtomicUsize::new(0)),
            processes: Processes::default(),
            #[cfg(target_os = "linux")]
            passwords: std::sync::OnceLock::new(),
            #[cfg(test)]
            owner: std::sync::OnceLock::new(),
        });
        let weak = Arc::downgrade(&client);
        thread::spawn(move || monitor(weak, receiver));
        client
    }

    /// Lets sessions of this computer ask for the administrator password from now on. Call it
    /// once, before the first session, with the result of [`askpass::find`].
    #[cfg(target_os = "linux")]
    pub fn ask_passwords(&self, helper: Result<PathBuf, askpass::Problem>, ask: askpass::Ask) {
        let _ = self
            .passwords
            .set(askpass::broker::Passwords::new(helper, ask));
    }
    /// Why no session of this computer can ask for the password.
    #[cfg(target_os = "linux")]
    pub fn password_problem(&self) -> Option<askpass::Problem> {
        self.passwords.get()?.problem()
    }

    pub(crate) fn with_store<T>(
        &self,
        use_store: impl FnOnce(&mut ConnectionStore) -> Result<T, NativeError>,
    ) -> Result<T, NativeError> {
        use_store(&mut *self.store.lock().map_err(|_| unavailable())?)
    }
    pub fn connections(&self) -> Result<Vec<ConnectionSummary>, NativeError> {
        self.store.lock().map_err(|_| unavailable())?.list()
    }
    pub fn desktop_document(&self) -> Result<Vec<u8>, NativeError> {
        self.store
            .lock()
            .map_err(|_| unavailable())?
            .desktop_document()
    }
    pub fn save_desktop_document(&self, baseline: &[u8], bytes: &[u8]) -> Result<(), NativeError> {
        self.store
            .lock()
            .map_err(|_| unavailable())?
            .save_desktop_document(baseline, bytes)
    }
    pub fn navigation_selection(&self) -> Result<Option<NavigationSelection>, NativeError> {
        self.store
            .lock()
            .map_err(|_| unavailable())?
            .navigation_selection()
    }
    pub fn save_navigation_selection(
        &self,
        selection: &NavigationSelection,
    ) -> Result<(), NativeError> {
        self.store
            .lock()
            .map_err(|_| unavailable())?
            .save_navigation_selection(selection)
    }
    pub fn assess(
        &self,
        destination: &str,
        repair: Option<&str>,
    ) -> Result<Assessment, NativeError> {
        self.store
            .lock()
            .map_err(|_| unavailable())?
            .prepare_trust(destination, repair)
            .map(Assessment::from)
    }
    pub fn repair(&self, id: &str) -> Result<Assessment, NativeError> {
        let destination = self
            .connections()?
            .into_iter()
            .find(|record| record.id == id)
            .ok_or_else(unavailable)?
            .destination;
        self.assess(&destination, Some(id))
    }
    pub fn connect(
        &self,
        token: &str,
        confirmed: bool,
        fingerprint: &str,
    ) -> Result<ConnectionSummary, NativeError> {
        self.connect_attempt(token, confirmed, fingerprint, &ConnectionAttempt::default())
    }

    pub fn connect_attempt(
        &self,
        token: &str,
        confirmed: bool,
        fingerprint: &str,
        attempt: &ConnectionAttempt,
    ) -> Result<ConnectionSummary, NativeError> {
        if attempt.is_cancelled() {
            self.cancel_assessment(token)?;
            return Err(connection_cancelled());
        }
        if self.stopped.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        let pin = self
            .store
            .lock()
            .map_err(|_| unavailable())?
            .consented_ssh_command(token, confirmed, fingerprint)?;
        crate::ssh::require_agent()?;
        let rpc = RpcClient::open_tracked_attempt(
            pin.command(None)?,
            product_version(),
            Arc::new(|_| {}),
            Some(&self.processes),
            Some(&attempt.processes),
            Some(self.diagnostics.clone()),
        )?;
        let (read, answer) =
            ReadStart::before(|| rpc.call("owner.inventory", "", json!({}), QUERY_TIMEOUT));
        let inventory: OwnerInventory = rpc.decode(
            "owner.inventory",
            answer.map_err(|error| name_yards(&rpc, error))?,
        )?;
        let context: CurrentContext = rpc.decode(
            "context.get",
            rpc.call("context.get", "", json!({}), QUERY_TIMEOUT)?,
        )?;
        context.validate(None)?;
        let snapshot =
            inventory.into_snapshot(rpc.subyard.version().to_owned(), context.yard_name, read)?;
        rpc.close();
        if self.stopped.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        attempt.publish(|| {
            self.commit_trust(move |store| {
                let record = store.finalize_registration(pin, &snapshot.owner.id)?;
                Ok((record.clone(), record.id))
            })
        })
    }
    pub fn assess_removal(&self, id: &str) -> Result<Removal, NativeError> {
        self.store
            .lock()
            .map_err(|_| unavailable())?
            .prepare_remove(id)
            .map(Removal::from)
    }
    pub fn cancel_assessment(&self, token: &str) -> Result<(), NativeError> {
        if !transport::identity(token) {
            return Err(transport::invalid());
        }
        self.store.lock().map_err(|_| unavailable())?.cancel(token);
        Ok(())
    }
    pub fn remove(&self, token: &str, confirmed: bool) -> Result<(), NativeError> {
        self.commit_trust(|store| {
            let removed = store.remove(token, confirmed)?;
            Ok(((), removed.id))
        })
    }

    fn commit_trust<T>(
        &self,
        change: impl FnOnce(&mut ConnectionStore) -> Result<(T, String), NativeError>,
    ) -> Result<T, NativeError> {
        // Lock order is plans -> sessions -> store. Holding the publication lock
        // across commit and invalidation prevents an old opening from entering
        // the cache between a trust change and its generation increment.
        let mut plans = self.plans.lock().map_err(|_| unavailable())?;
        let mut sessions = self.sessions.lock().map_err(|_| unavailable())?;
        let mut retired = Vec::new();
        if self.stopped.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        let mut store = self.store.lock().map_err(|_| unavailable())?;
        let mutations = store.mutations();
        let change = change(&mut store);
        // A call that reached no saved-trust side effect, whether it succeeded
        // (an unchanged registration) or refused, leaves sessions, plans and the
        // trust epoch as they are.
        if store.mutations() == mutations {
            return change.map(|(result, _)| result);
        }
        self.trust_epoch.fetch_add(1, Ordering::AcqRel);
        // A rename can commit before a durability or verification check fails.
        // An ambiguous failed commit therefore invalidates remote trust too.
        let connection = change.as_ref().ok().map(|(_, id)| id.as_str());
        let affected = |id: Option<&str>| {
            id.is_some() && connection.is_none_or(|connection| id == Some(connection))
        };
        plans.retain(|_, held| !affected(held.session.key.connection.as_deref()));
        sessions.retain(|key, session| {
            if affected(key.connection.as_deref()) {
                session.rpc.retire();
                retired.push(session.clone());
                false
            } else {
                true
            }
        });
        if let Ok(mut backoff) = self.backoff.lock() {
            backoff.retain(|connection, _| !affected(connection.as_deref()));
        }
        drop(store);
        drop(sessions);
        drop(plans);
        for session in retired {
            close_session(session);
        }
        change.map(|(result, _)| result)
    }

    fn open_session(&self, key: &SessionKey) -> Result<Arc<Session>, NativeError> {
        validate_key(key)?;
        #[cfg(test)]
        if let Some(owner) = self.owner.get() {
            return self.launch_session(key, None, owner(key.yard.as_deref()));
        }
        let pin = match key.connection.as_deref() {
            Some(id) => Some(
                self.store
                    .lock()
                    .map_err(|_| unavailable())?
                    .registered_ssh_command(id)?,
            ),
            None if cfg!(target_os = "linux") => None,
            None => {
                return Err(NativeError::new(
                    "remote_only",
                    "Yards cannot run on this computer. Connect a server.",
                ));
            }
        };
        let command = if let Some(pin) = &pin {
            pin.command(key.yard.as_deref())?
        } else {
            self.local_command(key.yard.as_deref(), RpcMode::Session, "rpc.negotiate")?
        };
        if pin.is_some() {
            crate::ssh::require_agent()?;
        }
        #[cfg(target_os = "linux")]
        let mut command = command;
        #[cfg(target_os = "linux")]
        let ticket = self.name_helper(key, &mut command);
        let session = self.launch_session(key, pin, command)?;
        #[cfg(target_os = "linux")]
        if let Some(ticket) = ticket {
            ticket.serve(key.yard.clone(), &session.rpc);
        }
        Ok(session)
    }

    /// Only a session of this computer can ask. A server never hears of the helper.
    #[cfg(target_os = "linux")]
    fn name_helper(
        &self,
        key: &SessionKey,
        command: &mut Command,
    ) -> Option<askpass::broker::Ticket> {
        let asks = self.passwords.get().filter(|_| key.connection.is_none());
        asks?.prepare(command)
    }

    fn local_command(
        &self,
        yard: Option<&str>,
        mode: RpcMode,
        method: &str,
    ) -> Result<Command, NativeError> {
        local_command(yard, mode).inspect_err(|error| {
            self.diagnostics
                .record(Class::TransportUnavailable, method, &error.code, "")
        })
    }

    fn launch_session(
        &self,
        key: &SessionKey,
        pin: Option<ConsentedConnection>,
        command: Command,
    ) -> Result<Arc<Session>, NativeError> {
        // Its process may serve the context of this moment.
        let opened = Instant::now();
        let dirty = Arc::new(AtomicBool::new(false));
        let epoch = Arc::new(AtomicU64::new(0));
        let retired = Arc::new(AtomicBool::new(false));
        let callback_retired = retired.clone();
        let event_epoch = epoch.clone();
        let callback_dirty = dirty.clone();
        let emit = self.emit.clone();
        let event_key = key.clone();
        let wake = self.wake.clone();
        let changes = self.changes.clone();
        let last = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
        let mut rpc = RpcClient::open_tracked_attempt(
            command,
            product_version(),
            Arc::new(move |event| {
                if callback_retired.load(Ordering::Acquire) {
                    return;
                }
                let disconnected = event.event == "transport.disconnected";
                if disconnected || event.stale {
                    // A stale or lost view requires re-reviewing held plans.
                    event_epoch.fetch_add(1, Ordering::AcqRel);
                }
                if disconnected || event.stale || event.changed {
                    if let Ok(mut changes) = changes.lock() {
                        *changes.entry(event_key.connection.clone()).or_default() += 1;
                    }
                }
                // RPC request lifecycle events also accompany read queries, and so do the commands
                // that a read runs in a yard. They must not trigger another read, otherwise
                // inventory refresh polls itself.
                let relevant = disconnected
                    || event.stale
                    || event.operation_id.starts_with("operation-")
                    || event.changed;
                if !relevant {
                    return;
                }
                callback_dirty.store(true, Ordering::Release);
                let _ = wake.try_send(());
                let now = Instant::now();
                if let Ok(mut previous) = last.lock() {
                    if disconnected || now.duration_since(*previous) >= Duration::from_millis(100) {
                        *previous = now;
                        emit(VerandaEvent {
                            connection_id: event_key.connection.clone(),
                            yard: event_key.yard.clone(),
                            operation_id: (!event.operation_id.is_empty())
                                .then_some(event.operation_id),
                            state: if disconnected {
                                "disconnected"
                            } else if event.stale {
                                "stale"
                            } else {
                                "running"
                            }
                            .into(),
                            message: Some(if disconnected {
                                "The connection ended. The outcome of an operation that was running is not known.".into()
                            } else {
                                event.event
                            }),
                            error: None,
                            follow_ups: vec![],
                            answer: None,
                            snapshot: None,
                        });
                    }
                }
            }),
            Some(&self.processes),
            None,
            Some(self.diagnostics.clone()),
        )
        .map_err(|mut error| {
            if key.connection.is_none() {
                error.unavailable = error.unavailable.map(Unavailable::here);
            }
            error
        })?;
        if key.connection.is_none() {
            rpc.subyard.set_local();
        }
        let context: CurrentContext = rpc.decode(
            "context.get",
            rpc.call("context.get", "", json!({}), QUERY_TIMEOUT)?,
        )?;
        context.validate(key.yard.as_deref())?;
        let inventory_epoch = epoch.load(Ordering::Acquire);
        let outcomes = self.outcomes.load(Ordering::Acquire);
        let changes = self.changed(&key.connection);
        let (read, answer) =
            ReadStart::before(|| rpc.call("owner.inventory", "", json!({}), QUERY_TIMEOUT));
        let inventory: OwnerInventory = rpc.decode(
            "owner.inventory",
            answer.map_err(|error| name_yards(&rpc, error))?,
        )?;
        let snapshot = inventory.into_snapshot(
            rpc.subyard.version().to_owned(),
            context.yard_name.clone(),
            read,
        )?;
        if let Some(id) = &key.connection {
            let expected = self
                .connections()?
                .into_iter()
                .find(|record| &record.id == id)
                .ok_or_else(unavailable)?
                .host_id;
            if snapshot.owner.id != expected {
                return Err(NativeError::new(
                    "host_identity_changed",
                    "Another Subyard answers at this address. Remove the server and connect it again.",
                ));
            }
        }
        let session = Arc::new(Session {
            rpc,
            _pin: pin,
            key: key.clone(),
            host_id: snapshot.owner.id.clone(),
            yard_key: snapshot.owner.yard(&context.yard_name).map(LocalYard::key),
            initial_snapshot: Mutex::new(Some(InitialSnapshot {
                epoch: inventory_epoch,
                outcomes,
                changes,
                fleet: snapshot,
            })),
            current_yard: context.yard_name,
            dirty,
            epoch,
            retired,
            renew_at: Mutex::new(None),
            opened,
            last_used: Mutex::new(Instant::now()),
            refreshing: AtomicBool::new(false),
        });
        // Without live updates the owner is read on request and after each operation.
        if session.rpc.subyard.offers(Function::LiveUpdates).is_ok() {
            session.rpc.subscribe(&format!("events-{}", random_id()?))?;
        }
        Ok(session)
    }

    fn session(&self, key: SessionKey) -> Result<Arc<Session>, NativeError> {
        self.current_session(key, false)
    }
    /// Opens again what its owner changed under while it opened.
    fn current_session(
        &self,
        key: SessionKey,
        explicit: bool,
    ) -> Result<Arc<Session>, NativeError> {
        let open = || self.session_with_open(key.clone(), explicit, |key| self.open_session(key));
        let mut opened = open();
        for _ in 1..ATTEMPTS {
            if !opened.as_ref().is_err_and(|error| error.code == REPLACED) {
                break;
            }
            opened = open();
        }
        opened
    }

    // Keep sessions -> store ordering. A different app process can change saved
    // trust without advancing this client's in-memory trust epoch.
    fn validate_cached_session(
        &self,
        sessions: &mut HashMap<SessionKey, Arc<Session>>,
        session: &Arc<Session>,
    ) -> Result<(), NativeError> {
        let (result, retire) = match &session._pin {
            Some(pin) => {
                let result = self
                    .store
                    .lock()
                    .map_err(|_| unavailable())?
                    .validate_registered_session(pin);
                let retire = result.as_ref().is_err_and(retires_session);
                (result, retire)
            }
            None if session.key.connection.is_none() => (Ok(()), false),
            None => (Err(unavailable()), true),
        };
        if retire {
            session.epoch.fetch_add(1, Ordering::AcqRel);
            close_session(session.clone());
            sessions.retain(|_, cached| !Arc::ptr_eq(cached, session));
        }
        result
    }

    fn validate_session(&self, session: &Arc<Session>) -> Result<(), NativeError> {
        let mut sessions = self.sessions.lock().map_err(|_| unavailable())?;
        self.validate_cached_session(&mut sessions, session)
    }

    /// Whether what was reviewed on this session at `epoch` still holds: the session lives, and
    /// the client saw no change of its owner.
    fn still_reviewed(&self, session: &Session, epoch: u64) -> bool {
        !self.stopped.load(Ordering::Acquire)
            && !session.rpc.is_closed()
            && !session.rpc.take_stale()
            && epoch == session.epoch.load(Ordering::Acquire)
            && !self.outdated(session)
    }

    /// Whether the session was opened before the last change of its owner that no open session
    /// sees. Nothing new is asked in it; an operation that runs in it goes on.
    fn outdated(&self, session: &Session) -> bool {
        self.renewals.lock().is_ok_and(|renewals| {
            let changed = renewals.get(&session.key.connection);
            changed.is_some_and(|changed| session.opened <= *changed)
        })
    }

    /// Counts the changes of an owner. What was read while it grew can be over already.
    fn changed(&self, connection: &Option<String>) -> u64 {
        let changes = self.changes.lock();
        changes.map_or(0, |changes| changes.get(connection).copied().unwrap_or(0))
    }

    /// Asks the owner now whether the yard of this name still has what was chosen.
    fn look(
        &self,
        session: &Arc<Session>,
        yard: Option<&str>,
        chosen: &Chosen,
    ) -> Result<(), NativeError> {
        self.validate_session(session)?;
        let now = inventory(session).inspect_err(|error| self.read_refused(session, error))?;
        chosen
            .listed(yard, &now.owner)
            .map_err(|reason| NativeError::new(NOT_CHOSEN, reason.text()))
    }

    /// The last look before an execution. Something else can change on the owner meanwhile.
    /// After its plan was made: whether that is about nothing else than what was chosen, and that is
    /// still there. `changes` is from before the first look.
    fn planned_for(
        &self,
        session: &Arc<Session>,
        yard: Option<&str>,
        chosen: &Chosen,
        plan: &OperationPlan,
        changes: u64,
    ) -> Result<(), NativeError> {
        let mut steps = plan.steps.iter();
        if !steps.all(|step| chosen.names(&step.id, &step.target)) {
            let gone = InputError::ProjectGone.text();
            return Err(NativeError::new(NOT_CHOSEN, gone));
        }
        self.look(session, yard, chosen)?;
        let same = changes == self.changed(&session.key.connection);
        same.then_some(()).ok_or_else(moved)
    }
    fn look_again(
        &self,
        session: &Arc<Session>,
        yard: Option<&str>,
        chosen: &Chosen,
    ) -> Result<(), NativeError> {
        for _ in 0..ATTEMPTS {
            let changes = self.changed(&session.key.connection);
            self.look(session, yard, chosen)?;
            if changes == self.changed(&session.key.connection) {
                return Ok(());
            }
        }
        Err(moved())
    }

    fn invalidate_session(&self, session: &Arc<Session>) {
        session.epoch.fetch_add(1, Ordering::AcqRel);
        close_session(session.clone());
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.retain(|_, cached| !Arc::ptr_eq(cached, session));
        }
    }

    /// The owner refuses this session with `owner_context_changed`, usually because another
    /// Subyard release is active, so every session of its connection is to be opened again
    /// once it is older than `age`. The monitor does it. No plan is repeated. Sessions that
    /// were opened after the owner `answered` already have the new context.
    fn renew(&self, refused: &Session, answered: Instant, age: Duration) {
        // The same lock as for the publication of a session: one that opens now is seen there.
        let Ok(sessions) = self.sessions.lock() else {
            return;
        };
        if age.is_zero() {
            self.bound(refused, answered);
        }
        for session in sessions.values() {
            if session.key.connection != refused.key.connection || session.opened > answered {
                continue;
            }
            if let Ok(mut renewal) = session.renew_at.lock() {
                let at = session.opened + age;
                *renewal = Some(renewal.map_or(at, |earlier| earlier.min(at)));
            }
        }
        drop(sessions);
        let _ = self.wake.try_send(());
    }

    /// From now on no session of this connection is used that was open when the owner `answered`.
    fn bound(&self, refused: &Session, answered: Instant) {
        if let Ok(mut renewals) = self.renewals.lock() {
            let connection = refused.key.connection.clone();
            let changed = renewals.entry(connection).or_insert(answered);
            *changed = answered.max(*changed);
        }
    }

    fn read_refused(&self, session: &Session, error: &NativeError) {
        if context_changed(error) {
            self.renew(session, Instant::now(), RENEW_AGE);
        }
    }

    /// Ends a session whose renewal is due and that runs no operation. Returns when to look
    /// again, if a renewal stays pending.
    fn end_outdated(&self, session: &Arc<Session>) -> Option<Instant> {
        let at = (*session.renew_at.lock().ok()?)?;
        let now = Instant::now();
        if now < at {
            return Some(at);
        }
        {
            // An execute is queued under this lock, so none can start in between.
            let running = self.running.lock().ok()?;
            if session.rpc.executing()
                || running
                    .values()
                    .any(|operation| Arc::ptr_eq(&operation.session, session))
            {
                return Some(now + RENEW_RETRY);
            }
            // A deliberate end is not a lost connection.
            session.retired.store(true, Ordering::Release);
            session.epoch.fetch_add(1, Ordering::AcqRel);
            session.rpc.retire();
        }
        // The next round drops its plans and opens it again.
        let _ = self.wake.try_send(());
        let session = session.clone();
        thread::spawn(move || close_session(session));
        None
    }

    fn snapshot(&self, session: &Arc<Session>) -> Result<LocalFleetSnapshot, NativeError> {
        self.validate_session(session)?;
        let outcomes = self.outcomes.load(Ordering::Acquire);
        let result = snapshot(session, (outcomes, self.changed(&session.key.connection)))
            .inspect_err(|error| self.read_refused(session, error))?;
        self.validate_session(session)?;
        Ok(result)
    }

    fn initial_snapshot(&self, session: &Arc<Session>) -> Option<LocalFleetSnapshot> {
        self.validate_session(session).ok()?;
        let epoch = session.epoch.load(Ordering::Acquire);
        let snapshot = session
            .initial_snapshot
            .lock()
            .ok()?
            .as_ref()
            .filter(|initial| initial.epoch == epoch)?
            .fleet
            .clone();
        self.validate_session(session).ok()?;
        if session.rpc.is_closed()
            || session.retired.load(Ordering::Acquire)
            || session.epoch.load(Ordering::Acquire) != epoch
            || snapshot.owner.id != session.host_id
        {
            return None;
        }
        Some(decorate_snapshot(session, snapshot))
    }

    fn session_with_open(
        &self,
        key: SessionKey,
        mut explicit: bool,
        open: impl FnOnce(&SessionKey) -> Result<Arc<Session>, NativeError>,
    ) -> Result<Arc<Session>, NativeError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        validate_key(&key)?;
        let mut slot = loop {
            if let Some(session) = self.cached_session(&key)? {
                return Ok(session);
            }
            let opening = {
                let mut openings = self.opening.lock().map_err(|_| unavailable())?;
                match openings.get(&key) {
                    Some(opening) => opening.clone(),
                    None if openings.len() >= MAX_SESSIONS => return Err(capacity()),
                    None => {
                        let opening = Arc::new(Opening::default());
                        openings.insert(key.clone(), opening.clone());
                        break OpeningSlot {
                            client: self,
                            key: key.clone(),
                            opening,
                            result: Err(unavailable()),
                        };
                    }
                }
            };
            match opening.wait() {
                // That attempt began before the user asked, so it does not answer for
                // the state they asked about.
                Err(_) if explicit => {
                    explicit = false;
                    self.reset_reconnect(&key.connection);
                }
                result => result?,
            }
        };
        let result = self.open_cached(&key, open);
        slot.result = result.as_ref().map(|_| ()).map_err(Clone::clone);
        // That the owner changed meanwhile is no failure of the connection.
        let failure = result.as_ref().err().filter(|error| error.code != REPLACED);
        if !self.stopped.load(Ordering::Acquire) {
            self.opened(&key.connection, failure);
        }
        drop(slot);
        let session = result?;
        // Reopening an evicted scope restores its health even without a later
        // Incus event. Preserve the initial read for the requesting caller.
        if let Some(snapshot) = self.initial_snapshot(&session) {
            (self.emit)(state_event(&session, "connected", Some(snapshot)));
        }
        Ok(session)
    }

    /// Records an attempt to open a session of this connection. Failures that need
    /// the user stop automatic reconnects; others double the wait.
    fn opened(&self, connection: &Option<String>, error: Option<&NativeError>) {
        let Ok(mut backoff) = self.backoff.lock() else {
            return;
        };
        let Some(error) = error else {
            backoff.remove(connection);
            return;
        };
        let entry = backoff.entry(connection.clone()).or_insert(Backoff {
            failures: 0,
            next: Some(Instant::now()),
        });
        let now = Instant::now();
        entry.next = match error.code.as_str() {
            "ssh_authentication_failed" | "ssh_host_key_changed" => None,
            code if incompatible(code) => Some(now + Duration::from_secs(3600)),
            // Several scopes of one connection fail together; count them once.
            _ if entry.next.is_some_and(|next| next > now) => entry.next,
            _ => {
                let wait = RECONNECT_BASE
                    .saturating_mul(1 << entry.failures.min(16))
                    .min(RECONNECT_MAX);
                entry.failures += 1;
                Some(now + wait)
            }
        };
        drop(backoff);
        let _ = self.wake.try_send(());
    }

    /// When the monitor may reopen a lost session, or never if the user has to act.
    fn reconnect_at(&self, connection: &Option<String>) -> Option<Instant> {
        match self.backoff.lock().ok()?.get(connection) {
            Some(backoff) => backoff.next,
            None => Some(Instant::now()),
        }
    }

    fn reset_reconnect(&self, connection: &Option<String>) {
        if let Ok(mut backoff) = self.backoff.lock() {
            backoff.remove(connection);
        }
    }

    /// A live cached session for the scope.
    fn cached_session(&self, key: &SessionKey) -> Result<Option<Arc<Session>>, NativeError> {
        // Dropped after the lock.
        let _replaced;
        let mut sessions = self.sessions.lock().map_err(|_| unavailable())?;
        // Fleet and current-yard details share one immutable owner context.
        let owner = key.yard.as_ref().and_then(|yard| {
            sessions
                .get(&SessionKey {
                    connection: key.connection.clone(),
                    yard: None,
                })
                .filter(|session| session.current_yard == *yard)
        });
        let serves = |session: &&Arc<Session>| !session.rpc.is_closed() && !self.outdated(session);
        let Some(session) = owner
            .filter(serves)
            .or_else(|| sessions.get(key).filter(serves))
            .cloned()
        else {
            return Ok(None);
        };
        self.validate_cached_session(&mut sessions, &session)?;
        // The owner's session serves this yard, so its closed one is not reopened. A session
        // that closed just now keeps its entry: the monitor reopens it.
        _replaced = sessions
            .get(key)
            .is_some_and(|cached| {
                !Arc::ptr_eq(cached, &session) && cached.rpc.is_closed() && !session.rpc.is_closed()
            })
            .then(|| sessions.remove(key));
        *session.last_used.lock().map_err(|_| unavailable())? = Instant::now();
        Ok(Some(session))
    }

    fn open_cached(
        &self,
        key: &SessionKey,
        open: impl FnOnce(&SessionKey) -> Result<Arc<Session>, NativeError>,
    ) -> Result<Arc<Session>, NativeError> {
        // Another caller may have finished opening since the cache was read.
        if let Some(session) = self.cached_session(key)? {
            return Ok(session);
        }
        let (evicted, trust_epoch) = {
            let mut sessions = self.sessions.lock().map_err(|_| unavailable())?;
            let evicted = make_room(&mut sessions, key)?;
            (evicted, self.trust_epoch.load(Ordering::Acquire))
        };
        if let Some(evicted) = evicted {
            (self.emit)(state_event(&evicted, EVICTED, None));
        }
        let session = open(key)?;
        let mut sessions = self.sessions.lock().map_err(|_| unavailable())?;
        if self.stopped.load(Ordering::Acquire)
            || trust_epoch != self.trust_epoch.load(Ordering::Acquire)
        {
            session.rpc.close();
            return Err(unavailable());
        }
        self.validate_cached_session(&mut sessions, &session)?;
        // The host may have changed, or another session taken the room, while this one was opened.
        let evicted = if self.outdated(&session) {
            Err(NativeError::new(
                REPLACED,
                "The host changed while Veranda connected to it. Refresh to read it.",
            ))
        } else {
            make_room(&mut sessions, key)
        };
        let evicted = match evicted {
            Ok(evicted) => evicted,
            Err(error) => {
                drop(sessions);
                session.retired.store(true, Ordering::Release);
                close_session(session);
                return Err(error);
            }
        };
        let before = sessions.insert(key.clone(), session.clone());
        drop(sessions);
        if let Some(evicted) = evicted {
            (self.emit)(state_event(&evicted, EVICTED, None));
        }
        // The monitor sees it no more. An operation that runs in it keeps it until its end.
        if let Some(before) = before.filter(|before| !before.rpc.is_closed()) {
            self.end_outdated(&before);
        }
        // The monitor could not see it if it was lost before this.
        let _ = self.wake.try_send(());
        Ok(session)
    }

    /// Opt into retaining only the selected read scope and owner inventory sessions.
    /// Plans, running operations and in-flight reads retain their own session handles.
    pub fn retain_read_scope(
        &self,
        connection: Option<String>,
        yard: Option<String>,
    ) -> Result<(), NativeError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        let key = SessionKey { connection, yard };
        validate_key(&key)?;
        {
            // Use the cache lock for both publication and retention decisions.
            let _sessions = self.sessions.lock().map_err(|_| unavailable())?;
            *self.read_scope.lock().map_err(|_| unavailable())? = Some(key);
        }
        self.trim_read_sessions()?;
        let _ = self.wake.try_send(());
        Ok(())
    }

    pub(crate) fn trim_read_sessions(&self) -> Result<(), NativeError> {
        let retired = {
            let mut sessions = self.sessions.lock().map_err(|_| unavailable())?;
            let scope = self.read_scope.lock().map_err(|_| unavailable())?;
            let Some(scope) = scope.as_ref() else {
                return Ok(());
            };
            let keys: Vec<_> = sessions
                .iter()
                .filter(|(key, session)| {
                    key.yard.is_some() && *key != scope && Arc::strong_count(session) == 1
                })
                .map(|(key, _)| key.clone())
                .collect();
            keys.into_iter()
                .filter_map(|key| sessions.remove(&key))
                .collect::<Vec<_>>()
        };
        // Session drop deliberately retires and reaps the child outside the cache lock.
        drop(retired);
        Ok(())
    }

    pub fn fleet(&self, connection: Option<String>) -> Result<LocalFleetSnapshot, NativeError> {
        let key = SessionKey {
            connection,
            yard: None,
        };
        let session = self.session(key.clone())?;
        self.read_through(&session, || self.session(key))
    }
    /// A read whose session Veranda itself replaces meanwhile is made in the new one: nothing was
    /// lost, so there is no error to show.
    fn read_through(
        &self,
        session: &Arc<Session>,
        reopen: impl FnOnce() -> Result<Arc<Session>, NativeError>,
    ) -> Result<LocalFleetSnapshot, NativeError> {
        match self.owner_read(session) {
            Err(_) if session.retired.load(Ordering::Acquire) => self.owner_read(&reopen()?),
            read => read,
        }
    }
    fn owner_read(&self, session: &Arc<Session>) -> Result<LocalFleetSnapshot, NativeError> {
        let read = self.snapshot(session)?;
        self.retire_replaced_yards(&session.key.connection, &read)?;
        Ok(read)
    }
    /// A cached session whose yard name now belongs to another yard, or to
    /// none, must not serve that name again. Its held plans become stale.
    fn retire_replaced_yards(
        &self,
        connection: &Option<String>,
        snapshot: &LocalFleetSnapshot,
    ) -> Result<(), NativeError> {
        let retired: Vec<_> = {
            let mut sessions = self.sessions.lock().map_err(|_| unavailable())?;
            let keys: Vec<_> = sessions
                .iter()
                .filter(|(key, session)| {
                    key.connection == *connection
                        && session.yard_key
                            != snapshot
                                .owner
                                .yard(&session.current_yard)
                                .map(LocalYard::key)
                })
                .map(|(key, _)| key.clone())
                .collect();
            keys.iter().filter_map(|key| sessions.remove(key)).collect()
        };
        for session in &retired {
            session.epoch.fetch_add(1, Ordering::AcqRel);
        }
        // Dropping the last handle ends the child outside the cache lock. A running
        // operation holds one until it reports its outcome: it may itself be what
        // changed the yard, so a read does not cancel it.
        drop(retired);
        Ok(())
    }
    /// Whether a session with the owner of this connection is open.
    pub fn has_session(&self, connection: &Option<String>) -> bool {
        let key = SessionKey {
            connection: connection.clone(),
            yard: None,
        };
        let sessions = self.sessions.lock();
        sessions.is_ok_and(|open| open.get(&key).is_some_and(|open| !open.rpc.is_closed()))
    }
    /// Reads the inventory of a host that nobody has open. An open session is used if there is
    /// one; otherwise, with `open`, a session is opened for this one read and closed. It never
    /// enters the cache, so it takes no place from the sessions that the user needs. None if there
    /// is no session and none may be opened.
    pub fn peek(
        &self,
        connection: Option<String>,
        open: bool,
    ) -> Result<Option<LocalFleetSnapshot>, NativeError> {
        self.peek_with(connection, open, |key| self.open_session(key))
    }
    fn peek_with(
        &self,
        connection: Option<String>,
        open: bool,
        opens: impl FnOnce(&SessionKey) -> Result<Arc<Session>, NativeError>,
    ) -> Result<Option<LocalFleetSnapshot>, NativeError> {
        let running = || match self.stopped.load(Ordering::Acquire) {
            true => Err(unavailable()),
            false => Ok(()),
        };
        running()?;
        let key = SessionKey {
            connection,
            yard: None,
        };
        validate_key(&key)?;
        if let Some(session) = self.cached_session(&key)? {
            return self.owner_read(&session).map(Some);
        }
        if !open {
            return Ok(None);
        }
        let session = opens(&key)?;
        // Both ways ask the store whether this connection is still trusted with this key, so a
        // removal or a new key during the read discards it.
        let read = match self.initial_snapshot(&session) {
            Some(read) => Ok(read),
            None => self.snapshot(&session),
        };
        // Its end is not a lost connection.
        session.retired.store(true, Ordering::Release);
        close_session(session);
        running()?;
        read.map(Some)
    }
    /// A read the user asked for: it starts the automatic reconnects afresh and does
    /// not settle for the failure of an attempt that was already under way.
    pub fn refresh(&self, connection: Option<String>) -> Result<LocalFleetSnapshot, NativeError> {
        self.reset_reconnect(&connection);
        let key = SessionKey {
            connection,
            yard: None,
        };
        let session = self.current_session(key.clone(), true)?;
        self.read_through(&session, || self.session(key))
    }
    /// Reads a host once more after an operation, to see what it did. An answer that something
    /// made invalid on its way is asked for again; after that it is a failure. The page that is
    /// open has no part in it.
    pub fn verify(
        &self,
        connection: Option<String>,
        release: bool,
    ) -> Result<Verified, NativeError> {
        let key = SessionKey {
            connection,
            yard: None,
        };
        self.verify_with(release, || self.session(key.clone()))
    }
    fn verify_with(
        &self,
        release: bool,
        open: impl Fn() -> Result<Arc<Session>, NativeError>,
    ) -> Result<Verified, NativeError> {
        let again = |error: &NativeError| {
            let invalid = error.code == expired().code || error.code == REPLACED;
            invalid && !self.stopped.load(Ordering::Acquire)
        };
        let mut read = self.verify_in(open(), release);
        for _ in 1..ATTEMPTS {
            if !read.as_ref().is_err_and(again) {
                break;
            }
            thread::sleep(VERIFY_PAUSE);
            read = self.verify_in(open(), release);
        }
        read
    }
    fn verify_in(
        &self,
        session: Result<Arc<Session>, NativeError>,
        release: bool,
    ) -> Result<Verified, NativeError> {
        let session = session?;
        let epoch = session.epoch.load(Ordering::Acquire);
        let changes = self.changed(&session.key.connection);
        let read = self.owner_read(&session).and_then(|fleet| {
            let release = release.then(|| self.release_part(&session));
            let release = release.transpose()?;
            Ok(Verified { fleet, release })
        });
        let holds = || {
            changes == self.changed(&session.key.connection) && self.still_reviewed(&session, epoch)
        };
        // Whatever it was then, the session that replaces this one can tell.
        if session.rpc.is_closed() || read.is_ok() && !holds() {
            return Err(expired());
        }
        read
    }
    fn release_part(&self, session: &Session) -> Result<Part<Release>, NativeError> {
        self.long_part(
            session,
            Function::ReleaseState,
            "release.readiness",
            ("", ""),
            Release::accept,
        )
    }
    /// Reads one part of a page. The rest of the page does not depend on it, so a part that this
    /// owner does not offer or that could not be read is an answer too. The whole read fails only
    /// if the connection was lost or the owner answers for another yard or host: `identity` is the
    /// place of that name in the answer and the expected one.
    fn part<T: for<'de> Deserialize<'de>, V>(
        &self,
        session: &Session,
        function: Function,
        method: &str,
        identity: (&str, &str),
        accept: impl FnOnce(T) -> Result<V, NativeError>,
    ) -> Result<Part<V>, NativeError> {
        let question = (method, json!({}), QUERY_TIMEOUT);
        self.part_of(session, function, question, identity, accept)
    }
    /// The same with parameters, and with a time to wait for the answer.
    fn part_of<T: for<'de> Deserialize<'de>, V>(
        &self,
        session: &Session,
        function: Function,
        (method, params, limit): (&str, Value, Duration),
        identity: (&str, &str),
        accept: impl FnOnce(T) -> Result<V, NativeError>,
    ) -> Result<Part<V>, NativeError> {
        if let Err(unavailable) = session.rpc.subyard.offers(function) {
            return Ok(Part::Unavailable(unavailable));
        }
        let answer = match session.rpc.call(method, "", params, limit) {
            Ok(answer) => answer,
            Err(error) => {
                self.read_refused(session, &error);
                return if session.rpc.is_closed() {
                    Err(error)
                } else {
                    Ok(Part::Failed(error))
                };
            }
        };
        // Before the rest, which Veranda may be unable to read.
        let (place, expected) = identity;
        let named = answer.pointer(place).and_then(Value::as_str);
        if named.is_some_and(|name| name != expected) {
            return Err(transport::invalid());
        }
        let known = answer
            .get("schemaVersion")
            .is_none_or(|version| *version == json!(1));
        let decoded = session.rpc.decode::<T>(method, answer);
        // Another form is what a newer Subyard may send. A known form with a wrong value is not.
        if session.rpc.subyard.newer() && (!known || decoded.is_err()) {
            let answer = Unavailable::update_veranda();
            return Ok(Part::Unavailable(session.rpc.subyard.say(answer)));
        }
        Ok(decoded
            .and_then(accept)
            .map_or_else(Part::Failed, Part::Read))
    }
    /// The same for what the owner has to look up in a yard or in its own files. One answer that
    /// comes too late is asked for once more: the owner can be busy with other work.
    fn long_part<T: for<'de> Deserialize<'de>, V>(
        &self,
        session: &Session,
        function: Function,
        method: &str,
        identity: (&str, &str),
        accept: impl Fn(T) -> Result<V, NativeError>,
    ) -> Result<Part<V>, NativeError> {
        let read = || {
            let question = (method, json!({}), LOOKUP_TIMEOUT);
            self.part_of(session, function, question, identity, &accept)
        };
        let late = |part: &Part<V>| matches!(part, Part::Failed(error) if error.code == TIMEOUT);
        let first = read()?;
        let part = if late(&first) { read()? } else { first };
        Ok(if late(&part) {
            Part::Failed(NativeError::new(TIMEOUT, LATE))
        } else {
            part
        })
    }
    fn profiles_part(&self, session: &Session) -> Result<Part<Profiles>, NativeError> {
        let yard = &session.current_yard;
        self.long_part(
            session,
            Function::Profiles,
            "profile.list",
            ("/yardName", yard),
            |list: ProfileList| {
                list.validate(yard)?;
                Ok(Profiles {
                    profiles: list.profiles,
                    selection: list.selection,
                })
            },
        )
    }
    fn settings_part(&self, session: &Session) -> Result<Part<Vec<Setting>>, NativeError> {
        let yard = &session.current_yard;
        self.part(
            session,
            Function::Settings,
            "settings.list",
            ("/yardName", yard),
            |list: SettingsList| {
                list.validate(yard)?;
                Ok(list.settings)
            },
        )
    }
    pub fn yard(
        &self,
        connection: Option<String>,
        yard: String,
    ) -> Result<YardDetails, NativeError> {
        let session = self.session(SessionKey {
            connection,
            yard: Some(yard),
        })?;
        Ok(YardDetails {
            profiles: self.profiles_part(&session)?,
            settings: self.settings_part(&session)?,
            diagnostics: self.part(
                &session,
                Function::YardStatus,
                "yard.status",
                ("/context/yardName", &session.current_yard),
                |status: YardStatus| status.facts(),
            )?,
            subyard: session.rpc.subyard.clone(),
        })
    }
    /// What the page Apps of a yard shows. The host looks into the yard for it, so it is read only
    /// when that page opens or the user asks again.
    pub fn apps(&self, connection: Option<String>, yard: String) -> Result<YardApps, NativeError> {
        let session = self.session(SessionKey {
            connection,
            yard: Some(yard),
        })?;
        let yard = &session.current_yard;
        let (read, resources) = ReadStart::before(|| {
            self.part(
                &session,
                Function::Apps,
                "resource.list",
                ("/yardName", yard),
                |list: Resources| list.accept(yard),
            )
        });
        Ok(YardApps {
            host: session.host_id.clone(),
            subyard: session.rpc.subyard.clone(),
            connection: session.key.connection.clone(),
            yard: session.yard_key.clone(),
            read,
            resources: resources?,
            tools: self.part_of(
                &session,
                Function::ToolStatus,
                (
                    "integration.status",
                    // The answer for all tools.
                    json!({"id": ""}),
                    QUERY_TIMEOUT,
                ),
                ("/yard", yard),
                |tools: Integrations| tools.accept(yard),
            )?,
            access: self.part(
                &session,
                Function::Access,
                "access.list",
                ("/yard", yard),
                |access: Access| access.accept(yard),
            )?,
        })
    }
    /// The parts of a page that the owner has to look up first, so they can take seconds.
    pub fn slow_parts(
        &self,
        connection: Option<String>,
        yard: Option<String>,
    ) -> Result<SlowParts, NativeError> {
        let of_yard = yard.is_some();
        let session = self.session(SessionKey { connection, yard })?;
        let (read, readiness) = ReadStart::before(|| match of_yard {
            false => None,
            true => Some(self.part(
                &session,
                Function::YardChecks,
                "yard.readiness",
                ("", ""),
                Readiness::accept,
            )),
        });
        let readiness = readiness.transpose()?;
        let known_hosts = match of_yard {
            true => None,
            false => Some(self.part(
                &session,
                Function::KnownHosts,
                "host.list",
                ("/hostId", &session.host_id),
                KnownHosts::accept,
            )?),
        };
        let history = match of_yard {
            true => None,
            false => Some(self.history_part(&session, false)?),
        };
        Ok(SlowParts {
            read,
            readiness,
            known_hosts,
            history,
            release: match of_yard {
                true => None,
                false => Some(self.release_part(&session)?),
            },
            network: self.part(
                &session,
                Function::Network,
                "network.status",
                ("", ""),
                Network::accept,
            )?,
        })
    }
    /// The history of the shared settings after a look at the Git server. The host keeps nothing
    /// of that look.
    pub fn look_at_repository(
        &self,
        connection: Option<String>,
    ) -> Result<Part<History>, NativeError> {
        let session = self.session(SessionKey {
            connection,
            yard: None,
        })?;
        self.history_part(&session, true)
    }
    fn history_part(&self, session: &Session, ask: bool) -> Result<Part<History>, NativeError> {
        let page = |range: &str, ask: bool| {
            let params = json!({"range": range, "limit": history::LISTED, "refresh": ask});
            let limit = if ask { FETCH_TIMEOUT } else { HISTORY_TIMEOUT };
            self.part_of(
                session,
                Function::SettingsHistory,
                ("host.sync.history", params, limit),
                ("", ""),
                history::Page::accept,
            )
        };
        macro_rules! read {
            ($page:expr) => {
                match $page? {
                    Part::Read(page) => page,
                    Part::Unavailable(answer) => return Ok(Part::Unavailable(answer)),
                    Part::Failed(error) => return Ok(Part::Failed(error)),
                }
            };
        }
        let incoming = read!(page("incoming", ask));
        // Another look is of use only if the first one succeeded.
        let outgoing = match incoming.ahead {
            0 => None,
            _ => Some(read!(page("outgoing", ask && incoming.fetch == "fresh"))),
        };
        // The copy of the host is not on the Git server.
        let saved = read!(page("history", false));
        Ok(Part::Read(History::new(incoming, outgoing, saved)))
    }
    pub fn host(&self, connection: Option<String>) -> Result<HostDetails, NativeError> {
        let session = self.session(SessionKey {
            connection,
            yard: None,
        })?;
        let settings = self.settings_part(&session)?.map(|settings| {
            settings
                .into_iter()
                .filter(|setting| setting.scopes.iter().any(|scope| scope.as_str() == "host"))
                .collect()
        });
        let sync = self.part(
            &session,
            Function::Synchronization,
            "host.sync.status",
            ("/hostId", &session.host_id),
            |sync: HostSyncStatus| {
                sync.validate(&session.host_id)?;
                Ok(sync)
            },
        )?;
        let profiles = self.profiles_part(&session)?.map(|list| list.profiles);
        let subyard = session.rpc.subyard.clone();
        let mut diagnostics = vec![
            Fact {
                label: "Owner".into(),
                value: session.host_id.clone(),
            },
            Fact {
                label: "Subyard".into(),
                value: subyard.version().into(),
            },
        ];
        if let Err(unavailable) = subyard.offers(Function::LiveUpdates) {
            diagnostics.push(Fact {
                label: Function::LiveUpdates.name().into(),
                value: unavailable.text,
            });
        }
        Ok(HostDetails {
            profiles,
            settings,
            diagnostics,
            sync,
            subyard,
        })
    }

    pub fn plan(
        &self,
        connection: Option<String>,
        yard: Option<String>,
        command: String,
        arguments: Vec<String>,
    ) -> Result<OperationPlan, NativeError> {
        let cancel = PlanCancel::default();
        self.plan_until(connection, yard, (command, arguments, None), &cancel)
    }
    /// Plans and waits for at most `PLAN_LIMIT`. Another thread can end it with `cancel`. What was
    /// chosen for it is looked for before and after the plan, and again before it is executed.
    pub fn plan_until(
        &self,
        connection: Option<String>,
        yard: Option<String>,
        asked: Asked,
        cancel: &PlanCancel,
    ) -> Result<OperationPlan, NativeError> {
        self.plan_unless(connection, yard, asked, cancel)
            .map_err(|error| cancel.failed(error))
    }
    fn plan_unless(
        &self,
        connection: Option<String>,
        yard: Option<String>,
        (command, arguments, chosen): Asked,
        cancel: &PlanCancel,
    ) -> Result<OperationPlan, NativeError> {
        let target_yard = plan_target(&command, &arguments, yard.as_deref())?;
        let bootstrap = target_yard.is_some();
        let named = yard.clone();
        let session = self.session(SessionKey {
            connection,
            yard: if bootstrap { None } else { yard },
        })?;
        require_plan(&session.rpc, &command, &arguments, bootstrap)?;
        if session.rpc.take_stale() {
            let _ = self.snapshot(&session)?;
        }
        self.expire_plans();
        // Not held while the owner plans: that takes long, and other operations go on.
        if self.plans.lock().map_err(|_| unavailable())?.len() >= MAX_PLANS {
            return Err(capacity());
        }
        let changes = self.changed(&session.key.connection);
        if let Some(chosen) = &chosen {
            self.look(&session, named.as_deref(), chosen)?;
        }
        let operation_id = format!("operation-{}", random_id()?);
        let epoch = session.epoch.load(Ordering::Acquire);
        let parameters = plan_parameters(&command, &arguments, target_yard.as_deref());
        let raw = cancel
            .begin(&session, &operation_id, parameters)
            .and_then(|call| session.rpc.wait(call, transport::PLAN_LIMIT))
            .inspect_err(|error| {
                if context_changed(error) {
                    self.renew(&session, Instant::now(), Duration::ZERO);
                }
            })?;
        let (plan, expires) =
            match session
                .rpc
                .decode("operation.plan", raw)
                .and_then(|exact: ExactPlan| {
                    let cancellation = session.rpc.subyard.offers(Function::Cancellation).err();
                    exact.review(&operation_id, &command, session.rpc.ended(), cancellation)
                }) {
                Ok((mut plan, expires)) => {
                    let subyard = &session.rpc.subyard;
                    if subyard.offers(Function::PasswordNotice).is_err() {
                        plan.privilege = None;
                    }
                    let asks = if session.key.connection.is_none() {
                        Function::PasswordNotice
                    } else {
                        Function::RootPassword
                    };
                    plan.no_password = subyard.offers(asks).err();
                    (plan, expires)
                }
                Err(error) => {
                    let _ = session.rpc.discard(&operation_id);
                    return Err(error);
                }
            };
        if let Some(chosen) = &chosen {
            let still = self.planned_for(&session, named.as_deref(), chosen, &plan, changes);
            if let Err(error) = still {
                let _ = session.rpc.discard(&operation_id);
                return Err(error);
            }
        }
        // Whatever ends the session or its trust takes this lock or closes the session first.
        let mut plans = self.plans.lock().map_err(|_| unavailable())?;
        let admitted = if epoch != session.epoch.load(Ordering::Acquire)
            || session.rpc.is_closed()
            || self.outdated(&session)
        {
            Err(expired())
        } else if plans.len() >= MAX_PLANS {
            Err(capacity())
        } else {
            cancel.end()
        };
        if let Err(error) = admitted {
            let _ = session.rpc.discard(&operation_id);
            return Err(error);
        }
        plans.insert(
            plan.plan_id.clone(),
            HeldPlan {
                session,
                chosen: chosen.map(|chosen| (named, chosen)),
                command,
                argument_count: arguments.len(),
                plan: plan.clone(),
                expires,
                epoch,
            },
        );
        let _ = self.wake.try_send(());
        Ok(plan)
    }
    /// Plans an operation where its administrator password can be sent: for a server whose session
    /// lacks the rights on a stream, else in the session. Blocks. The first of the two ends the
    /// planning in the session, the second the one on the stream and later its execution.
    pub fn plan_authorized(
        self: &Arc<Self>,
        connection: Option<String>,
        yard: Option<String>,
        (command, arguments, chosen): Asked,
        (planning, cancel): (&PlanCancel, &protected::Cancel),
    ) -> Result<Planned, NativeError> {
        let request = protected::Request {
            kind: protected::Kind::RootPassword,
            connection,
            yard,
            command,
            arguments,
            chosen,
        };
        self.plan_or_stream(request, planning, |request| {
            self.plan_protected(request, cancel)
        })
    }
    fn plan_or_stream(
        &self,
        request: protected::Request,
        planning: &PlanCancel,
        stream: impl FnOnce(protected::Request) -> Result<protected::Plan, NativeError>,
    ) -> Result<Planned, NativeError> {
        let plan = self.plan_until(
            request.connection.clone(),
            request.yard.clone(),
            (
                request.command.clone(),
                request.arguments.clone(),
                request.chosen.clone(),
            ),
            planning,
        )?;
        let lacks_rights = plan.privilege.as_ref().is_some_and(|privilege| {
            privilege.root != RootUse::None
                && privilege.authorization != Some(RootAuthorization::Ready)
        });
        if request.connection.is_none() || !lacks_rights || plan.no_password.is_some() {
            return Ok(Planned::Session(Box::new(plan)));
        }
        // Only the plan of the stream is reviewed. This one expires if the owner is gone.
        let _ = self.discard(&plan.plan_id);
        stream(request).map(|plan| Planned::Stream(Box::new(plan)))
    }
    /// Plans one operation on a protected stream beside the session. The session proves the
    /// owner and its capabilities; the stream runs over the same registration. What was chosen is
    /// looked for as in `plan_until`. Blocks.
    pub fn plan_protected(
        self: &Arc<Self>,
        request: protected::Request,
        cancel: &protected::Cancel,
    ) -> Result<protected::Plan, NativeError> {
        let target = plan_target(
            &request.command,
            &request.arguments,
            request.yard.as_deref(),
        )?;
        let session = self.session(SessionKey {
            connection: request.connection.clone(),
            yard: if target.is_some() {
                None
            } else {
                request.yard.clone()
            },
        })?;
        session.rpc.require(request.kind.function())?;
        require_plan(
            &session.rpc,
            &request.command,
            &request.arguments,
            target.is_some(),
        )?;
        let mode = request.kind.mode();
        let command = match &session._pin {
            Some(bound) => {
                crate::ssh::require_agent()?;
                self.store
                    .lock()
                    .map_err(|_| unavailable())?
                    .registered_ssh_command_bound(bound)?
                    .rpc_command(session.key.yard.as_deref(), mode)?
            }
            None => self.local_command(session.key.yard.as_deref(), mode, "operation.plan")?,
        };
        self.plan_on_stream(session, command, request, target, cancel)
    }
    fn plan_on_stream(
        self: &Arc<Self>,
        session: Arc<Session>,
        command: Command,
        request: protected::Request,
        target: Option<String>,
        cancel: &protected::Cancel,
    ) -> Result<protected::Plan, NativeError> {
        let operation_id = format!("operation-{}", random_id()?);
        let (admitting, finishing) = (Arc::downgrade(self), Arc::downgrade(self));
        if session.rpc.take_stale() {
            let _ = self.snapshot(&session)?;
        }
        let changes = self.changed(&session.key.connection);
        if let Some(chosen) = &request.chosen {
            self.look(&session, request.yard.as_deref(), chosen)?;
        }
        let epoch = session.epoch.load(Ordering::Acquire);
        let (bound, planned) = (session.clone(), session.clone());
        let ran = request.command.clone();
        let argument_count = request.arguments.len();
        let chosen = request.chosen.clone().map(|chosen| (request.yard, chosen));
        let held = chosen.clone();
        let plan = protected::Opening {
            command,
            kind: request.kind,
            parameters: plan_parameters(&request.command, &request.arguments, target.as_deref()),
            operation_id: operation_id.clone(),
            processes: &self.processes,
            diagnostics: Some(self.diagnostics.clone()),
            limits: protected::LIMITS,
            admit: Box::new(move || {
                let client = admitting.upgrade().ok_or_else(unavailable)?;
                client.validate_session(&bound)?;
                if let Some((yard, chosen)) = &held {
                    client.look_again(&bound, yard.as_deref(), chosen)?;
                }
                if !client.still_reviewed(&bound, epoch) {
                    return Err(expired());
                }
                Ok(())
            }),
            // In the order of `execute_reviewed`: nobody is to hear of a new connection before the
            // end of the operation, and nobody asks for its result in an outdated session.
            finished: Box::new(move |follow_ups, error| {
                let answered = Instant::now();
                let outdated = error.is_some_and(execute_refused)
                    || follow_ups::renews(
                        &ran,
                        argument_count,
                        &follow_ups,
                        session.key.connection.is_some(),
                    );
                session.dirty.store(true, Ordering::Release);
                let client = finishing.upgrade();
                if let Some(client) = &client {
                    client.outcomes.fetch_add(1, Ordering::AcqRel);
                    if outdated {
                        client.bound(&session, answered);
                    }
                }
                let told = VerandaEvent {
                    follow_ups,
                    answer: Some(session.answer(answered)),
                    ..state_event(&session, "unknown", None)
                };
                let after = move || {
                    if let Some(client) = client {
                        if outdated {
                            client.renew(&session, answered, Duration::ZERO);
                        }
                        // As after an operation of a session: read everything of its owner again.
                        (client.emit)(state_event(&session, "stale", None));
                        let _ = client.wake.try_send(());
                    }
                };
                (told, Box::new(after))
            }),
        }
        .plan(cancel, |raw, ended| {
            review_plan(raw, &operation_id, &request.command, ended)
        })?;
        if let Some((yard, chosen)) = &chosen {
            self.planned_for(&planned, yard.as_deref(), chosen, plan.review(), changes)?;
        }
        if !self.still_reviewed(&planned, epoch) {
            return Err(expired());
        }
        Ok(plan)
    }
    /// Carries out a plan of a protected stream on a thread of its own, see [`protected::Plan::confirm`].
    /// [`Client::shutdown`] waits until its end was told, as for an operation of a session.
    pub fn confirm(
        self: &Arc<Self>,
        plan: Box<protected::Plan>,
        value: Option<protected::Secret>,
        told: impl FnOnce(protected::Told) + Send + 'static,
    ) {
        let waiter = self.waiter();
        thread::spawn(move || {
            plan.confirm(value, told);
            drop(waiter);
        });
    }
    fn waiter(self: &Arc<Self>) -> Waiter {
        if let Ok(mut waiters) = self.waiters.lock() {
            *waiters += 1;
        }
        Waiter(self.clone())
    }
    /// Drops the plans that can no longer be executed. Returns when the next one expires.
    fn expire_plans(&self) -> Option<Instant> {
        let mut dropped = vec![];
        let next = {
            let mut plans = self.plans.lock().ok()?;
            plans.retain(|_, held| {
                if Instant::now() < held.expires && !held.session.rpc.is_closed() {
                    return true;
                }
                let _ = held.session.rpc.discard(&held.plan.operation_id);
                if held.plan.session_ended() {
                    dropped.push(VerandaEvent {
                        operation_id: Some(held.plan.operation_id.clone()),
                        ..state_event(&held.session, "plan_dropped", None)
                    });
                }
                false
            });
            plans.values().map(|held| held.expires).min()
        };
        // Only notices: the review asks its plan. The receiver may call this client.
        for event in dropped {
            (self.emit)(event);
        }
        next
    }
    pub fn execute(
        self: &Arc<Self>,
        id: &str,
        digest: &str,
        confirmed: bool,
    ) -> Result<Started, NativeError> {
        self.execute_with_submission(id, digest, confirmed)
            .map_err(ExecutionNotSubmitted::into_error)
    }
    pub fn execute_with_submission(
        self: &Arc<Self>,
        id: &str,
        digest: &str,
        confirmed: bool,
    ) -> Result<Started, ExecutionNotSubmitted> {
        // Every error in execute_reviewed precedes successful RpcClient::begin
        // admission. RpcClient::send returns Err only if no request was queued;
        // all subsequent failures are reported by the execution waiter as events.
        let result = self
            .execute_reviewed(id, digest, confirmed)
            .map_err(|error| ExecutionNotSubmitted { error });
        let _ = self.wake.try_send(());
        result
    }
    fn execute_reviewed(
        self: &Arc<Self>,
        id: &str,
        digest: &str,
        confirmed: bool,
    ) -> Result<Started, NativeError> {
        if !confirmed {
            return Err(NativeError::new(
                "confirmation_required",
                "Review and confirm the plan before it is carried out.",
            ));
        }
        // Validate before consuming the review, so a retryable store failure
        // keeps the plan; the plan is consumed only by the execute attempt.
        let (session, chosen) = self
            .plans
            .lock()
            .map_err(|_| unavailable())?
            .get(id)
            .map(|held| (held.session.clone(), held.chosen.clone()))
            .ok_or_else(expired)?;
        if let Err(error) = self.validate_session(&session) {
            if session.rpc.is_closed() {
                self.expire_plans();
            }
            return Err(error);
        }
        if let Some((yard, chosen)) = chosen {
            if let Err(error) = self.look_again(&session, yard.as_deref(), &chosen) {
                let _ = self.discard(id);
                return Err(error);
            }
        }
        let held = {
            let mut plans = self.plans.lock().map_err(|_| unavailable())?;
            match plans.get(id) {
                Some(held) if Arc::ptr_eq(&held.session, &session) => plans.remove(id),
                _ => None,
            }
        }
        .ok_or_else(expired)?;
        if held.plan.digest != digest
            || Instant::now() >= held.expires
            || !self.still_reviewed(&held.session, held.epoch)
        {
            let _ = held.session.rpc.discard(&held.plan.operation_id);
            return Err(expired());
        }
        let operation_id = held.plan.operation_id.clone();
        let call = {
            let mut running = self.running.lock().map_err(|_| unavailable())?;
            if running.len() >= MAX_PLANS {
                let _ = held.session.rpc.discard(&operation_id);
                return Err(capacity());
            }
            // Queue execute while cancellation is locked out, so cancel cannot
            // overtake a just-started operation on the ordered writer channel.
            let call = held.session.rpc.begin(
                "operation.execute",
                &operation_id,
                json!({"digest":held.plan.digest,"confirmed":true}),
            )?;
            running.insert(
                operation_id.clone(),
                Running {
                    session: held.session.clone(),
                },
            );
            call
        };
        let client = self.clone();
        let waiter = self.waiter();
        thread::spawn(move || {
            let result = held.session.rpc.wait(call, Duration::from_secs(3600));
            let answered = Instant::now();
            let server = held.session.key.connection.is_some();
            let refused = result.as_ref().err().is_some_and(execute_refused);
            let (mut follow_ups, mut failure) = (vec![], None);
            let (state, message) = match result {
                Ok(value) => match validate_execution(&value, &held.plan.operation_id) {
                    Ok(()) => {
                        follow_ups = follow_ups::parse(&value);
                        ("completed", "The host confirmed the result.".to_string())
                    }
                    Err(error) => ("unknown", error.message),
                },
                Err(error) if error.code == "cancelled" => ("cancelled", error.message),
                Err(error)
                    if matches!(
                        error.code.as_str(),
                        "disconnected" | "rpc_timeout" | "invalid_response"
                    ) =>
                {
                    ("unknown", error.message)
                }
                Err(error) => {
                    let message = error.detail();
                    failure = Some(error);
                    ("failed", message)
                }
            };
            // Even a failed operation may have changed the settings or active release.
            let outdated = refused
                || follow_ups::renews(&held.command, held.argument_count, &follow_ups, server);
            if let Ok(mut running) = client.running.lock() {
                running.remove(&held.plan.operation_id);
            }
            client.outcomes.fetch_add(1, Ordering::AcqRel);
            // Before anybody hears of the end and asks for its result. The session itself ends only
            // afterwards: nobody is to hear of a new connection before the end of the operation.
            if outdated {
                client.bound(&held.session, answered);
            }
            (client.emit)(VerandaEvent {
                connection_id: held.session.key.connection.clone(),
                yard: held.session.key.yard.clone(),
                operation_id: Some(held.plan.operation_id),
                state: state.into(),
                message: Some(message),
                error: failure,
                follow_ups,
                answer: Some(held.session.answer(answered)),
                snapshot: None,
            });
            if outdated {
                client.renew(&held.session, answered, Duration::ZERO);
            }
            // It may have changed anything of its owner, and this session can be out of the
            // cache by now, so this does not depend on another read of it.
            (client.emit)(state_event(&held.session, "stale", None));
            drop(waiter);
            held.session.dirty.store(true, Ordering::Release);
            drop(held.session);
            let _ = client.wake.try_send(());
        });
        Ok(Started { operation_id })
    }
    pub fn discard(&self, id: &str) -> Result<(), NativeError> {
        let held = self
            .plans
            .lock()
            .map_err(|_| unavailable())?
            .remove(id)
            .ok_or_else(expired)?;
        let result = held.session.rpc.call(
            "operation.discard",
            &held.plan.operation_id,
            json!({}),
            QUERY_TIMEOUT,
        );
        drop(held);
        let _ = self.wake.try_send(());
        result.map(|_| ())
    }
    pub fn cancel(&self, operation_id: &str) -> Result<(), NativeError> {
        let running = self.running.lock().map_err(|_| unavailable())?;
        let operation = running.get(operation_id).ok_or_else(expired)?;
        operation.session.rpc.cancel(operation_id)?;
        Ok(())
    }
    pub fn launch(
        &self,
        connection: Option<String>,
        yard: Option<String>,
        project: Option<String>,
        kind: String,
    ) -> Result<Launch, NativeError> {
        let (session, descriptor) = self.session_descriptor(connection, yard, project, &kind)?;
        let editor_id = editor_profile(&session, &kind)?.unwrap_or_default();
        let mut store = self.store.lock().map_err(|_| unavailable())?;
        if session.rpc.is_closed() {
            return Err(unavailable());
        }
        let pin = session
            ._pin
            .as_ref()
            .map(|bound| store.registered_ssh_command_bound(bound))
            .transpose();
        let pin = match pin {
            Ok(pin) => pin,
            Err(error) => {
                drop(store);
                if retires_session(&error) {
                    self.invalidate_session(&session);
                }
                return Err(error);
            }
        };
        sessions::launch(
            descriptor,
            pin,
            &mut store,
            self.launch_count.clone(),
            &editor_id,
        )
    }
    pub fn shell_command(
        &self,
        connection: Option<String>,
        yard: Option<String>,
        project: Option<String>,
    ) -> Result<Launch, NativeError> {
        let (session, descriptor) =
            self.session_descriptor(connection.clone(), yard, project, "shell")?;
        let store = self.store.lock().map_err(|_| unavailable())?;
        if session.rpc.is_closed() {
            return Err(unavailable());
        }
        let pin = session
            ._pin
            .as_ref()
            .map(|bound| store.registered_ssh_command_bound(bound))
            .transpose();
        let pin = match pin {
            Ok(pin) => pin,
            Err(error) => {
                drop(store);
                if retires_session(&error) {
                    self.invalidate_session(&session);
                }
                return Err(error);
            }
        };
        sessions::shell_command(descriptor, pin)
    }
    fn session_descriptor(
        &self,
        connection: Option<String>,
        yard: Option<String>,
        project: Option<String>,
        kind: &str,
    ) -> Result<(Arc<Session>, Descriptor), NativeError> {
        if !matches!(kind, "shell" | "vscode" | "resources")
            || project
                .as_ref()
                .is_some_and(|project| !safe_id(project, MAX_TEXT))
            || (yard.is_none() && project.is_some())
        {
            return Err(transport::invalid());
        }
        let host_scope = yard.is_none();
        let session = self.session(SessionKey {
            connection: connection.clone(),
            yard,
        })?;
        session.rpc.require(Function::Sessions)?;
        let prepared = session.rpc.call("session.prepare", "", json!({"kind":kind,"scope":if host_scope { "host" } else { "yard" },"projectId":project.as_deref().unwrap_or("")}), QUERY_TIMEOUT).inspect_err(|error| {
            if context_changed(error) {
                self.renew(&session, Instant::now(), Duration::ZERO);
            }
        })?;
        let descriptor: Descriptor = session.rpc.decode("session.prepare", prepared)?;
        descriptor.validate(kind, &session.current_yard, host_scope, project.as_deref())?;
        Ok((session, descriptor))
    }
    /// The files of Veranda for the apps of this computer. Reading them needs no connection.
    pub fn routes(&self) -> Result<Routes, NativeError> {
        let store = self.store.lock().map_err(|_| unavailable())?;
        Ok(Routes::new(store.apps_directory()))
    }
    /// The SSH keys that this computer can offer to a yard.
    pub fn computer_keys(&self) -> Result<Keys, NativeError> {
        Ok(Keys::find(self.routes()?.directory()))
    }
    /// Makes a key that only Veranda uses. Call it only when the user asks for one.
    pub fn create_computer_key(&self) -> Result<ComputerKey, NativeError> {
        keys::create(self.routes()?.directory())
    }
    /// Plans to let a key into a yard. `public` is that of a [`ComputerKey`] or of [`keys::pasted`].
    pub fn plan_access_add(
        &self,
        connection: Option<String>,
        yard: String,
        public: &str,
        label: &str,
    ) -> Result<OperationPlan, NativeError> {
        crate::ssh::validate_key(public)?;
        if keys::label(label) != label {
            return Err(NativeError::new(
                "access_label_invalid",
                "Use 1 to 64 letters, digits, dots, dashes, underscores or @ for the name of the computer.",
            ));
        }
        let arguments = ["add", "--key", public, "--label", label];
        self.plan_access(connection, yard, &arguments)
    }
    /// Plans to take the access of one computer away. Open connections may stay until they end.
    pub fn plan_access_revoke(
        &self,
        connection: Option<String>,
        yard: String,
        fingerprint: &str,
    ) -> Result<OperationPlan, NativeError> {
        if !crate::ssh::valid_fingerprint(fingerprint) {
            return Err(transport::invalid());
        }
        self.plan_access(connection, yard, &["revoke", fingerprint])
    }
    fn plan_access(
        &self,
        connection: Option<String>,
        yard: String,
        arguments: &[&str],
    ) -> Result<OperationPlan, NativeError> {
        let session = self.session(SessionKey {
            connection: connection.clone(),
            yard: Some(yard.clone()),
        })?;
        session.rpc.require(Function::Access)?;
        let arguments = arguments.iter().map(|word| (*word).into()).collect();
        self.plan(connection, Some(yard), "access".into(), arguments)
    }
    /// Asks the host for the SSH address and key of the yard and writes the way to it. The answer
    /// comes over the pinned connection to that host, so the user is not asked about the key.
    pub fn prepare_route(
        &self,
        connection: Option<String>,
        yard: String,
        key: &ComputerKey,
    ) -> Result<Route, NativeError> {
        let (session, endpoint) = self.yard_endpoint(connection, yard)?;
        let yard = self.yard_ref(&session)?;
        let through = match &session._pin {
            Some(bound) => {
                let store = self.store.lock().map_err(|_| unavailable())?;
                Some(store.registered_ssh_command_bound(bound)?.through()?)
            }
            None => None,
        };
        self.routes()?.put(&yard, &endpoint, key, through)
    }
    /// What the user enters on a phone or another computer. Changes nothing.
    pub fn other_device(
        &self,
        connection: Option<String>,
        yard: String,
    ) -> Result<OtherDevice, NativeError> {
        let (session, endpoint) = self.yard_endpoint(connection, yard)?;
        let through = session.key.connection.as_ref().map(|id| {
            let known = self.connections()?.into_iter();
            known
                .filter(|connection| connection.id == *id)
                .map(|connection| connection.destination)
                .next()
                .ok_or_else(unavailable)
        });
        Ok(OtherDevice {
            through: through.transpose()?,
            endpoint,
        })
    }
    fn yard_endpoint(
        &self,
        connection: Option<String>,
        yard: String,
    ) -> Result<(Arc<Session>, Endpoint), NativeError> {
        let session = self.session(SessionKey {
            connection,
            yard: Some(yard),
        })?;
        session.rpc.require(Function::YardConnection)?;
        let parameters = json!({"kind":"ssh","scope":"yard"});
        let prepared = session
            .rpc
            .call("session.prepare", "", parameters, QUERY_TIMEOUT)
            .inspect_err(|error| {
                if context_changed(error) {
                    self.renew(&session, Instant::now(), Duration::ZERO);
                }
            })?;
        let prepared: Prepared = session.rpc.decode("session.prepare", prepared)?;
        let endpoint = prepared.accept(&session.current_yard)?;
        Ok((session, endpoint))
    }
    /// The yard of a session, as its host lists it now. The host must be the one that the
    /// connection was registered for.
    fn yard_ref(&self, session: &Arc<Session>) -> Result<YardRef, NativeError> {
        let snapshot = self.snapshot(session)?;
        let yard = snapshot.owner.yard(&session.current_yard);
        yard.filter(|yard| Some(yard.key()) == session.yard_key)
            .map(|yard| YardRef::new(&snapshot.owner, yard))
            .ok_or_else(|| {
                NativeError::new(
                    "yard_unavailable",
                    "This yard is not in the list of its host. Refresh and try again.",
                )
            })
    }
    /// Plans a new pairing link, for Orca on this computer or for the clipboard. The confirmation has to
    /// show [`orca::ENDS`] too.
    pub fn plan_pairing(
        self: &Arc<Self>,
        connection: Option<String>,
        yard: String,
        pairing: &Pairing,
        cancel: &protected::Cancel,
    ) -> Result<orca::Plan, NativeError> {
        pairing.require()?;
        let session = self.session(SessionKey {
            connection: connection.clone(),
            yard: Some(yard.clone()),
        })?;
        let target = self.yard_ref(&session)?;
        let plan = self.plan_protected(
            protected::Request {
                kind: protected::Kind::PairingLink,
                connection,
                yard: Some(yard),
                command: pairing.command.clone(),
                arguments: vec![pairing.verb.clone()],
                chosen: None,
            },
            cancel,
        )?;
        Ok(orca::Plan {
            plan: Box::new(plan),
            target: orca::Target {
                yard: target,
                routes: self.routes()?,
            },
        })
    }
    /// Whether an owner still runs an operation of this client. Never waits for one.
    pub fn executing(&self) -> bool {
        self.processes.executing()
    }
    /// Ends every session. A running operation is cancelled and given time to report
    /// its outcome, which is emitted before this returns.
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
        self.processes.stop_accepting();
        #[cfg(target_os = "linux")]
        if let Some(asks) = self.passwords.get() {
            asks.quiet();
        }
        let sessions: Vec<_> = self.sessions.lock().map_or_else(
            |_| Vec::new(),
            |mut sessions| sessions.drain().map(|(_, session)| session).collect(),
        );
        // Retire first, so that cached engines and those already unwinding end side by
        // side within one bound.
        for session in &sessions {
            session.rpc.retire();
        }
        self.processes.shutdown();
        for session in &sessions {
            session.rpc.close();
        }
        #[cfg(target_os = "linux")]
        if let Some(asks) = self.passwords.get() {
            asks.stop();
        }
        // Every transport has ended, so each waiter reports without further waiting.
        if let Ok(waiters) = self.waiters.lock() {
            let _ = self
                .reported
                .wait_timeout_while(waiters, QUERY_TIMEOUT, |waiters| *waiters > 0);
        }
        if let Ok(mut plans) = self.plans.lock() {
            plans.clear();
        }
    }
}
/// Counted from before its operation is sent until everybody has heard of the end.
struct Waiter(Arc<Client>);
impl Drop for Waiter {
    fn drop(&mut self) {
        if let Ok(mut waiters) = self.0.waiters.lock() {
            *waiters -= 1;
        }
        self.0.reported.notify_all();
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn monitor(weak: Weak<Client>, receiver: mpsc::Receiver<()>) {
    loop {
        let Some(client) = weak.upgrade() else { break };
        if client.stopped.load(Ordering::Acquire) {
            break;
        }
        let mut deadline = client.expire_plans();
        if client.trim_read_sessions().is_err() {
            break;
        }
        // One that is held counts as in use and cannot make room, so only one is held at a time.
        let sessions: Vec<_> = match client.sessions.lock() {
            Ok(sessions) => sessions.values().map(Arc::downgrade).collect(),
            Err(_) => break,
        };
        let mut started = false;
        for session in sessions.iter().filter_map(Weak::upgrade) {
            if !session.rpc.is_closed() {
                if let Some(next) = client.end_outdated(&session) {
                    deadline = Some(deadline.map_or(next, |value| value.min(next)));
                }
            }
            if session.refreshing.load(Ordering::Acquire) {
                continue;
            }
            let closed = session.rpc.is_closed();
            if closed {
                let Some(next) = client.reconnect_at(&session.key.connection) else {
                    continue;
                };
                if Instant::now() < next {
                    deadline = Some(deadline.map_or(next, |value| value.min(next)));
                    continue;
                }
            }
            if session.refreshing.load(Ordering::Acquire)
                || (!closed && !session.dirty.load(Ordering::Acquire))
            {
                continue;
            }
            if session.refreshing.swap(true, Ordering::AcqRel) {
                continue;
            }
            session.dirty.store(false, Ordering::Release);
            started = true;
            let client = client.clone();
            thread::spawn(move || {
                if closed {
                    (client.emit)(state_event(&session, "reconnecting", None));
                    match client
                        .session(session.key.clone())
                        .and_then(|next| client.snapshot(&next).map(|read| (next, read)))
                    {
                        Ok((next, read)) => {
                            (client.emit)(state_event(&next, "connected", Some(read)))
                        }
                        Err(error) => {
                            let mut event = state_event(
                                &session,
                                if incompatible(&error.code) {
                                    "incompatible"
                                } else {
                                    "disconnected"
                                },
                                None,
                            );
                            event.message = Some(error.message.clone());
                            event.error = Some(error);
                            (client.emit)(event);
                        }
                    }
                } else {
                    // No owner polling when idle. Coalesce events into one authoritative read.
                    match client.snapshot(&session) {
                        Ok(read) => (client.emit)(state_event(&session, "connected", Some(read))),
                        Err(_) => (client.emit)(state_event(&session, "stale", None)),
                    }
                }
                session.refreshing.store(false, Ordering::Release);
                drop(session);
                let _ = client.wake.try_send(());
            });
        }
        drop(client);
        if started {
            thread::sleep(Duration::from_millis(100));
        }
        let result = match deadline {
            Some(deadline) => receiver
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|error| matches!(error, mpsc::RecvTimeoutError::Disconnected)),
            None => receiver.recv().map_err(|_| true),
        };
        if matches!(result, Err(true)) {
            break;
        }
    }
}
fn moved() -> NativeError {
    NativeError::new(
        NOT_CHOSEN,
        "The host changed while the project was looked for. Nothing was removed. Ask again.",
    )
}
fn state_event(
    session: &Session,
    state: &str,
    snapshot: Option<LocalFleetSnapshot>,
) -> VerandaEvent {
    VerandaEvent {
        connection_id: session.key.connection.clone(),
        yard: session.key.yard.clone(),
        operation_id: None,
        state: state.into(),
        message: None,
        error: None,
        follow_ups: vec![],
        answer: None,
        snapshot,
    }
}
fn inventory(session: &Session) -> Result<LocalFleetSnapshot, NativeError> {
    let (read, inventory) =
        ReadStart::before(|| query::<OwnerInventory>(session, "owner.inventory"));
    let inventory = inventory.map_err(|error| name_yards(&session.rpc, error))?;
    let snapshot = inventory.into_snapshot(
        session.rpc.subyard.version().to_owned(),
        session.current_yard.clone(),
        read,
    )?;
    if snapshot.owner.id != session.host_id {
        return Err(transport::invalid());
    }
    Ok(snapshot)
}
/// `known` are the operations that ended and the changes of the owner until now.
fn snapshot(session: &Session, known: (u64, u64)) -> Result<LocalFleetSnapshot, NativeError> {
    // Inventory is a complete authoritative snapshot; event payloads never become owner state.
    let epoch = session.epoch.load(Ordering::Acquire);
    let initial = session
        .initial_snapshot
        .lock()
        .map_err(|_| unavailable())?
        .take();
    let current = |initial: &InitialSnapshot| {
        initial.epoch == epoch && (initial.outcomes, initial.changes) == known
    };
    let snapshot = match initial.filter(current) {
        Some(initial) => initial.fleet,
        None => inventory(session)?,
    };
    if snapshot.owner.id != session.host_id {
        return Err(transport::invalid());
    }
    if epoch != session.epoch.load(Ordering::Acquire) {
        session.dirty.store(true, Ordering::Release);
        return Err(expired());
    }
    session.rpc.take_stale();
    Ok(decorate_snapshot(session, snapshot))
}
/// Only a remote VS Code window uses an app-local profile.
fn editor_profile(session: &Session, kind: &str) -> Result<Option<String>, NativeError> {
    if kind != "vscode" || session._pin.is_none() {
        return Ok(None);
    }
    let yard = session.yard_key.as_ref().ok_or_else(|| {
        NativeError::new(
            "yard_unavailable",
            "The host does not list this yard. Refresh and try again.",
        )
    })?;
    Ok(Some(editor_id(session.key.connection.as_deref(), yard)))
}
/// The connection pins its owner host. The infix keeps a yard named like an ID
/// apart from that ID.
fn editor_id(connection: Option<&str>, yard: &YardKey) -> String {
    let connection = connection.unwrap_or("local");
    match yard {
        YardKey::Id(id) => format!("{connection}-id-{id}"),
        YardKey::Name(name) => format!("{connection}-name-{name}"),
    }
}
fn decorate_snapshot(session: &Session, mut snapshot: LocalFleetSnapshot) -> LocalFleetSnapshot {
    snapshot.connection_id = session.key.connection.clone();
    snapshot.subyard = session.rpc.subyard.clone();
    snapshot.veranda_version = Some(product_version().into());
    snapshot.session_began = Some(session.opened);
    snapshot
}
fn query<T: for<'de> Deserialize<'de>>(session: &Session, method: &str) -> Result<T, NativeError> {
    session.rpc.decode(
        method,
        session.rpc.call(method, "", json!({}), QUERY_TIMEOUT)?,
    )
}
#[cfg(test)]
fn decode<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, NativeError> {
    serde_json::from_value(value).map_err(|_| transport::invalid())
}
fn validate_key(key: &SessionKey) -> Result<(), NativeError> {
    if key
        .connection
        .as_ref()
        .is_some_and(|id| !transport::identity(id))
        || key.yard.as_ref().is_some_and(|yard| !safe_name(yard))
    {
        Err(transport::invalid())
    } else {
        Ok(())
    }
}
/// The plan of a protected stream.
pub(crate) fn review_plan(
    raw: Value,
    operation: &str,
    command: &str,
    session: transport::Ended,
) -> Result<(OperationPlan, Instant), NativeError> {
    serde_json::from_value::<ExactPlan>(raw)
        .map_err(|_| transport::invalid())?
        // The end of its input cancels a stream, which no owner can lack.
        .review(operation, command, session, None)
}
pub(crate) fn local_command(yard: Option<&str>, mode: RpcMode) -> Result<Command, NativeError> {
    let mut command = Command::new(crate::engine::local()?);
    if let Some(yard) = yard {
        command.args(["-Y", yard]);
    }
    command.args(["rpc", mode.flag()]);
    Ok(command)
}
/// Checks what is sent to plan and returns the new yard that an owner session creates.
/// Command authorization and target assessment remain authoritative on the owner.
fn plan_target(
    command: &str,
    arguments: &[String],
    yard: Option<&str>,
) -> Result<Option<String>, NativeError> {
    if !transport::identity(command)
        || arguments.len() > 64
        || arguments
            .iter()
            .any(|argument| !value_text(argument, 8192, true))
    {
        return Err(transport::invalid());
    }
    let bootstrap = command == "init" && arguments.len() == 2 && arguments[0] == "--profile";
    let target = yard.filter(|_| bootstrap);
    if target.is_some_and(|yard| yard == "default" || !safe_name(yard)) {
        return Err(transport::invalid());
    }
    Ok(target.map(str::to_owned))
}
/// The functions that a plan uses, in a session or on a stream.
fn require_plan(
    rpc: &RpcClient,
    command: &str,
    arguments: &[String],
    bootstrap: bool,
) -> Result<(), NativeError> {
    for function in Function::of_request(command, arguments) {
        rpc.require(function)?;
    }
    if bootstrap {
        rpc.require(Function::YardCreation)?;
    }
    Ok(())
}
fn plan_parameters(command: &str, arguments: &[String], target: Option<&str>) -> Value {
    let mut parameters =
        json!({"command":command,"arguments":arguments,"exact":true,"stepSchema":1});
    if let Some(yard) = target {
        parameters["targetYard"] = json!(yard);
    }
    parameters
}
fn random_id() -> Result<String, NativeError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| unavailable())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
pub(crate) fn text(value: &str, limit: usize) -> bool {
    value.len() <= limit && !value.chars().any(|character| character.is_control())
}
fn value_text(value: &str, limit: usize, multiline: bool) -> bool {
    value.len() <= limit
        && !value
            .chars()
            .any(|character| character.is_control() && !(multiline && character == '\n'))
}
fn list_text(value: &str) -> bool {
    value.len() <= 8192
        && !value
            .chars()
            .any(|character| character.is_control() && !character.is_whitespace())
}
pub(crate) fn required(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && text(value, limit)
}
/// Only a changed registration invalidates a session's bound trust. Other
/// store failures, such as a busy lock, leave the session open for retry.
fn retires_session(error: &NativeError) -> bool {
    error.code == "connection_changed"
}
// A plan can be stale because its session opened with settings that no longer apply.
fn execute_refused(error: &NativeError) -> bool {
    context_changed(error) || error.code == ErrorCode::PlanStale.as_str()
}
fn context_changed(error: &NativeError) -> bool {
    error.code == ErrorCode::OwnerContextChanged.as_str()
}
fn incompatible(code: &str) -> bool {
    matches!(
        code,
        "incompatible_engine" | "host_identity_changed" | "capability_missing"
    )
}
/// Takes the session that was not used for the longest time out of a full cache. One that is in
/// use stays.
fn make_room(
    sessions: &mut HashMap<SessionKey, Arc<Session>>,
    key: &SessionKey,
) -> Result<Option<Arc<Session>>, NativeError> {
    if sessions.len() < MAX_SESSIONS || sessions.contains_key(key) {
        return Ok(None);
    }
    let used = |session: &Session| {
        let time = session.last_used.lock().map(|time| *time);
        time.unwrap_or_else(|_| Instant::now())
    };
    let oldest = sessions
        .iter()
        .filter(|(_, session)| Arc::strong_count(session) == 1)
        .min_by_key(|(_, session)| used(session))
        .map(|(key, _)| key.clone())
        .ok_or_else(capacity)?;
    Ok(sessions.remove(&oldest))
}
/// Ends a session that left the cache. An operation it still runs is unwound in the
/// background; `Processes` keeps its child, so shutdown waits for it.
fn close_session(session: Arc<Session>) {
    session.rpc.retire();
    if session.rpc.executing() {
        thread::spawn(move || session.rpc.close());
    } else {
        session.rpc.close();
    }
}
fn unavailable() -> NativeError {
    NativeError::new(
        "native_unavailable",
        "Veranda lost track of its connections. Close it and open it again.",
    )
}
fn capacity() -> NativeError {
    NativeError::new(
        "request_capacity",
        "Finish or discard an existing plan before opening more connections or operations.",
    )
}
pub(crate) fn expired() -> NativeError {
    NativeError::new(
        "plan_stale",
        "The plan is no longer valid. Refresh, then review a new one.",
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assessment {
    assessment_id: String,
    destination: String,
    fingerprint: String,
    previous_fingerprint: Option<String>,
    confirmation: String,
    consequences: Vec<String>,
}
impl From<TrustAssessment> for Assessment {
    fn from(value: TrustAssessment) -> Self {
        Self {
            assessment_id: value.token,
            destination: value.destination,
            fingerprint: value.fingerprint,
            previous_fingerprint: value.previous_fingerprint,
            confirmation: value.confirmation_policy,
            consequences: value.consequences,
        }
    }
}
impl Assessment {
    pub fn id(&self) -> &str {
        &self.assessment_id
    }
    pub fn destination(&self) -> &str {
        &self.destination
    }
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub fn previous_fingerprint(&self) -> Option<&str> {
        self.previous_fingerprint.as_deref()
    }
    pub fn confirmation(&self) -> &str {
        &self.confirmation
    }
    pub fn consequences(&self) -> &[String] {
        &self.consequences
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    assessment_id: String,
    connection: ConnectionSummary,
    confirmation: String,
    consequences: Vec<String>,
}
impl From<RemoveAssessment> for Removal {
    fn from(value: RemoveAssessment) -> Self {
        Self {
            assessment_id: value.token,
            connection: value.connection,
            confirmation: value.confirmation_policy,
            consequences: value.consequences,
        }
    }
}
impl Removal {
    pub fn id(&self) -> &str {
        &self.assessment_id
    }
    pub fn connection(&self) -> &ConnectionSummary {
        &self.connection
    }
    pub fn consequences(&self) -> &[String] {
        &self.consequences
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurrentContext {
    yard_name: String,
}
impl CurrentContext {
    fn validate(&self, requested: Option<&str>) -> Result<(), NativeError> {
        if !safe_name(&self.yard_name) || requested.is_some_and(|yard| yard != self.yard_name) {
            return Err(NativeError::new(
                "invalid_response",
                "The host answered for another yard. Refresh and try again.",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Provenance {
    scope: String,
    role: String,
    status: ProvenanceStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
}
// Go nil slices encode as null. A custom deserializer permits null, while
// deliberately omitting serde(default) keeps absent wire fields an error.
fn nullable_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}
#[derive(Deserialize, Serialize)]
pub struct Selection {
    value: String,
    #[serde(deserialize_with = "nullable_vec")]
    requested: Vec<String>,
    #[serde(deserialize_with = "nullable_vec")]
    effective: Vec<String>,
    present: bool,
    #[serde(deserialize_with = "nullable_vec")]
    provenance: Vec<Provenance>,
}
/// One settings level that decides about a profile. The last one wins.
#[derive(Deserialize, Serialize)]
pub struct ProfileLevel {
    action: SelectionAction,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    role: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    name: String,
    /// Empty for a profile no level names.
    #[serde(default)]
    provenance: Vec<ProfileLevel>,
    #[serde(default)]
    has_yard_preset: bool,
    descriptor_version: Option<DescriptorVersion>,
    selected: bool,
    requested: bool,
    effective: bool,
    reason: String,
    source_group: String,
    provisionable: bool,
    provision_scope: ProvisionScope,
    eligible: bool,
    eligibility: Eligibility,
    convergence: Convergence,
    diagnostic: Option<ProfileDiagnostic>,
    #[serde(deserialize_with = "nullable_vec")]
    resources: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileList {
    schema_version: u32,
    yard_name: String,
    selection: Selection,
    #[serde(deserialize_with = "nullable_vec")]
    profiles: Vec<Profile>,
}
impl ProfileList {
    fn validate(&self, yard: &str) -> Result<(), NativeError> {
        if self.schema_version != 1
            || self.yard_name != yard
            || self.profiles.len() > MAX_ARRAY_ITEMS
            || !list_text(&self.selection.value)
            || [&self.selection.requested, &self.selection.effective]
                .iter()
                .any(|names| {
                    names.len() > MAX_ARRAY_ITEMS
                        || names.join(" ").len() > 8192
                        || names.iter().any(|name| !safe_name(name))
                })
            || !profile_provenance_valid(&self.selection.provenance)
            || self.profiles.iter().any(|profile| {
                !safe_name(&profile.name)
                    || !list_text(&profile.reason)
                    || !list_text(&profile.source_group)
                    || profile
                        .diagnostic
                        .as_ref()
                        .is_some_and(|value| !transport::identity(value.as_str()))
                    || !required(profile.provision_scope.as_str(), 64)
                    || !required(profile.eligibility.as_str(), 128)
                    || !required(profile.convergence.as_str(), 128)
                    || profile.provenance.len() > MAX_ARRAY_ITEMS
                    || profile.provenance.iter().any(|level| {
                        !required(level.action.as_str(), 8192)
                            || !text(&level.scope, 8192)
                            || !text(&level.role, 8192)
                    })
                    || profile.resources.len() > MAX_ARRAY_ITEMS
                    || profile
                        .resources
                        .iter()
                        .any(|resource| !transport::identity(resource))
            })
        {
            Err(transport::invalid())
        } else {
            Ok(())
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setting {
    name: String,
    kind: SettingKind,
    #[serde(rename = "type")]
    value_type: SettingType,
    default: Option<String>,
    value: Option<String>,
    value_available: bool,
    aliases: Vec<String>,
    scopes: Vec<SettingScope>,
    syncable: bool,
    merge: String,
    application: SettingApplication,
    owner: String,
    summary: Option<String>,
    #[serde(rename = "enum")]
    choices: Vec<String>,
    minimum: i64,
    maximum: i64,
    optional: bool,
    editable: bool,
    provenance: Vec<Provenance>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsList {
    schema_version: u32,
    yard_name: String,
    settings: Vec<Setting>,
}
impl SettingsList {
    fn validate(&self, yard: &str) -> Result<(), NativeError> {
        if self.schema_version != 1
            || self.yard_name != yard
            || self.settings.len() > MAX_ARRAY_ITEMS
            || self.settings.iter().any(|setting| {
                !transport::identity(&setting.name)
                    || setting
                        .summary
                        .as_ref()
                        .is_some_and(|line| !text(line, 8192))
                    || !required(setting.kind.as_str(), 64)
                    || !required(setting.value_type.as_str(), 64)
                    || setting
                        .value
                        .as_ref()
                        .is_some_and(|value| !setting.text_valid(value))
                    || setting
                        .default
                        .as_ref()
                        .is_some_and(|value| !setting.text_valid(value))
                    || setting.provenance.len() > MAX_ARRAY_ITEMS
                    || setting.provenance.iter().any(|value| {
                        !provenance_metadata_valid(value)
                            || value
                                .value
                                .as_ref()
                                .is_some_and(|value| !setting.text_valid(value))
                    })
                    || setting.scopes.len() > MAX_ARRAY_ITEMS
                    || setting
                        .scopes
                        .iter()
                        .any(|value| !transport::identity(value.as_str()))
                    || setting.aliases.len() > MAX_ARRAY_ITEMS
                    || setting
                        .aliases
                        .iter()
                        .any(|value| !transport::identity(value))
                    || [
                        setting.merge.as_str(),
                        setting.application.as_str(),
                        setting.owner.as_str(),
                    ]
                    .iter()
                    .any(|value| !text(value, 512))
                    || (!setting.value_available
                        && (setting.value.is_some()
                            || setting.provenance.iter().any(|value| value.value.is_some())))
                    || setting.choices.len() > MAX_ARRAY_ITEMS
                    || setting.choices.iter().any(|value| !text(value, 8192))
            })
        {
            Err(transport::invalid())
        } else {
            Ok(())
        }
    }
}
impl Setting {
    fn text_valid(&self, value: &str) -> bool {
        if matches!(self.value_type, SettingType::Unknown(_)) {
            return value_text(value, 8192, true);
        }
        match self.value_type.as_str() {
            "multiline" => value_text(value, 8192, true),
            // Native list types accept whitespace between entries. The owner
            // validates their structure before applying any edited value.
            "link-list" | "mount-list" | "name-list" => list_text(value),
            _ => text(value, 8192),
        }
    }
}
fn provenance_metadata_valid(value: &Provenance) -> bool {
    required(&value.scope, 64) && required(&value.role, 64) && required(value.status.as_str(), 64)
}
fn profile_provenance_valid(values: &[Provenance]) -> bool {
    values.len() <= MAX_ARRAY_ITEMS
        && values.iter().all(|value| {
            provenance_metadata_valid(value)
                && value.value.as_ref().is_none_or(|value| list_text(value))
        })
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct YardStatus {
    state: String,
    #[serde(default)]
    start_state: String,
    #[serde(default)]
    waiting_for_addresses: Vec<String>,
    initialized: String,
    incus_autostart: String,
    ssh_configured: bool,
    project_count: u64,
    desired: String,
    context: StatusContext,
    #[serde(default)]
    ip: String,
    #[serde(default)]
    services: String,
    #[serde(default)]
    vscode: String,
    mounts: Option<Vec<String>>,
    facts: StatusFacts,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusContext {
    dev_user: String,
}
#[derive(Deserialize)]
struct StatusFacts {
    security: String,
    space: String,
}
impl YardStatus {
    fn facts(&self) -> Result<Vec<Fact>, NativeError> {
        if !required(&self.state, 128)
            || !text(&self.start_state, 128)
            || !text(&self.initialized, 128)
            || !text(&self.incus_autostart, 128)
            || self.waiting_for_addresses.len() > MAX_ARRAY_ITEMS
            || self
                .waiting_for_addresses
                .iter()
                .any(|value| !transport::identity(value))
            || [
                &self.desired,
                &self.context.dev_user,
                &self.ip,
                &self.services,
                &self.vscode,
                &self.facts.security,
                &self.facts.space,
            ]
            .iter()
            .any(|value| !text(value, 1024))
            || self.mounts.as_ref().is_some_and(|values| {
                values.len() > MAX_ARRAY_ITEMS
                    || values.iter().any(|value| !transport::identity(value))
            })
        {
            return Err(transport::invalid());
        }
        Ok(vec![
            Fact {
                label: "State".into(),
                value: self.state.clone(),
            },
            Fact {
                label: "Startup".into(),
                value: self.start_state.clone(),
            },
            Fact {
                label: "Initialized".into(),
                value: self.initialized.to_string(),
            },
            Fact {
                label: "Waiting for addresses".into(),
                value: self.waiting_for_addresses.join(", "),
            },
            Fact {
                label: "Incus autostart".into(),
                value: self.incus_autostart.clone(),
            },
            Fact {
                label: "SSH configured".into(),
                value: self.ssh_configured.to_string(),
            },
            Fact {
                label: "Projects".into(),
                value: self.project_count.to_string(),
            },
            Fact {
                label: "Desired power".into(),
                value: self.desired.clone(),
            },
            Fact {
                label: "Dev user".into(),
                value: self.context.dev_user.clone(),
            },
            Fact {
                label: "IP".into(),
                value: self.ip.clone(),
            },
            Fact {
                label: "Services".into(),
                value: self.services.clone(),
            },
            Fact {
                label: "VS Code".into(),
                value: self.vscode.clone(),
            },
            Fact {
                label: "Mounts".into(),
                value: self.mounts.as_deref().unwrap_or_default().join(", "),
            },
            Fact {
                label: "Security".into(),
                value: self.facts.security.clone(),
            },
            Fact {
                label: "Storage".into(),
                value: self.facts.space.clone(),
            },
        ])
    }
}
#[derive(Serialize)]
pub struct Fact {
    label: String,
    value: String,
}
/// One part of a page, read on its own.
pub enum Part<T> {
    Read(T),
    /// The owner does not offer it.
    Unavailable(Unavailable),
    /// The owner offers it, but this read failed.
    Failed(NativeError),
}
impl<T> Part<T> {
    fn map<V>(self, change: impl FnOnce(T) -> V) -> Part<V> {
        match self {
            Self::Read(value) => Part::Read(change(value)),
            Self::Unavailable(unavailable) => Part::Unavailable(unavailable),
            Self::Failed(error) => Part::Failed(error),
        }
    }
    /// The value, or what the page says in its place.
    pub fn value(&self) -> Result<&T, String> {
        match self {
            Self::Read(value) => Ok(value),
            Self::Unavailable(unavailable) => Err(unavailable.text.clone()),
            Self::Failed(error) => Err(error.plain()),
        }
    }
}
pub struct Profiles {
    pub profiles: Vec<Profile>,
    pub selection: Selection,
}
pub struct YardApps {
    pub host: String,
    pub subyard: Subyard,
    /// Whose answer this is; the user may have selected another yard since the request.
    pub connection: Option<String>,
    pub yard: Option<YardKey>,
    /// When the read began: what changed later may be missing.
    pub read: ReadStart,
    pub resources: Part<Resources>,
    pub tools: Part<Integrations>,
    pub access: Part<Access>,
}
pub struct YardDetails {
    profiles: Part<Profiles>,
    settings: Part<Vec<Setting>>,
    diagnostics: Part<Vec<Fact>>,
    subyard: Subyard,
}
/// What [`Client::slow_parts`] read.
pub struct SlowParts {
    pub read: ReadStart,
    /// Only for a yard.
    pub readiness: Option<Part<Readiness>>,
    pub network: Part<Network>,
    /// Only for a host.
    pub known_hosts: Option<Part<KnownHosts>>,
    pub history: Option<Part<History>>,
    pub release: Option<Part<Release>>,
}
/// The command and arguments of a plan, and what was chosen for it if they only name that.
pub type Asked = (String, Vec<String>, Option<Chosen>);
/// What a host shows after an operation.
pub struct Verified {
    pub fleet: LocalFleetSnapshot,
    /// Whether its Subyard is complete, if that was asked for.
    pub release: Option<Part<Release>>,
}
impl SlowParts {
    /// All parts could not be read for the same reason.
    pub fn failed(yard: bool, error: &NativeError) -> Self {
        Self {
            read: ReadStart::before(|| ()).0,
            readiness: yard.then(|| Part::Failed(error.clone())),
            network: Part::Failed(error.clone()),
            known_hosts: (!yard).then(|| Part::Failed(error.clone())),
            history: (!yard).then(|| Part::Failed(error.clone())),
            release: (!yard).then(|| Part::Failed(error.clone())),
        }
    }
}
pub struct HostDetails {
    profiles: Part<Vec<Profile>>,
    settings: Part<Vec<Setting>>,
    diagnostics: Vec<Fact>,
    sync: Part<HostSyncStatus>,
    subyard: Subyard,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncGit {
    branch: String,
    upstream: String,
    head: String,
    relation: String,
    worktree: String,
    remote: String,
    staged: u64,
    unstaged: u64,
    untracked: u64,
    conflicts: u64,
    ahead: u64,
    behind: u64,
    last_fetch: String,
    available: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPeer {
    name: String,
    role: String,
    manual_only: bool,
    trusted: bool,
    last_attempt: i64,
    last_success: i64,
    consecutive_failures: u64,
    next_retry: i64,
    failed: bool,
}
#[derive(Deserialize, Serialize)]
pub struct SyncCredentials {
    state: CredentialState,
    records: u64,
    conflicts: u64,
    peers: Vec<SyncPeer>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSyncStatus {
    schema_version: u32,
    host_id: String,
    host_id_pending: bool,
    automation: Automation,
    offline: bool,
    registration: SyncRegistration,
    recovery_required: bool,
    generation: u64,
    applied_commit: String,
    git: Option<SyncGit>,
    credentials: SyncCredentials,
}
impl HostSyncStatus {
    fn validate(&self, host: &str) -> Result<(), NativeError> {
        if self.schema_version != 1
            || self.host_id != host
            || !transport::identity(&self.host_id)
            || !self.offline
            || !required(self.automation.as_str(), 128)
            || !required(self.registration.as_str(), 128)
            || !text(&self.applied_commit, 128)
            || self.credentials.peers.len() > MAX_ARRAY_ITEMS
            || !transport::identity(self.credentials.state.as_str())
            || self
                .credentials
                .peers
                .iter()
                .any(|peer| !required(&peer.name, 128) || !required(&peer.role, 128))
            || self.git.as_ref().is_some_and(|git| {
                [
                    &git.branch,
                    &git.upstream,
                    &git.head,
                    &git.relation,
                    &git.worktree,
                    &git.remote,
                    &git.last_fetch,
                ]
                .iter()
                .any(|value| !text(value, 1024))
            })
        {
            Err(transport::invalid())
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    id: String,
    target: String,
    observed: String,
    desired: String,
    decision: String,
    #[serde(default)]
    preconditions: Vec<String>,
    #[serde(default)]
    depends_on: Vec<String>,
    verify: String,
    consequence: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnerPlan {
    operation_id: String,
    command: String,
    effect: String,
    confirmation: String,
    target: PlanTarget,
    #[serde(default)]
    consequences: Vec<String>,
    steps: Vec<Step>,
    confirmed: bool,
    #[serde(default, deserialize_with = "crate::plan_facts::if_understood")]
    privilege: Option<Privilege>,
    /// In a form that Veranda cannot read it says nothing. It never rejects the plan.
    #[serde(default)]
    assessment: Value,
    #[serde(default, deserialize_with = "crate::plan_facts::if_understood")]
    confirmation_request: Option<ConfirmationRequest>,
}
impl OwnerPlan {
    fn assessment(&self) -> Option<PlanAssessment> {
        serde_json::from_value(self.assessment.clone()).ok()
    }
    /// `None` only without an assessment. One that does not say it is unknown.
    fn recovery(&self) -> Option<PlanRecovery> {
        let recovery = self.assessment["recovery"].as_str().unwrap_or_default();
        (!self.assessment.is_null()).then(|| recovery.into())
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExactPlan {
    schema: u32,
    step_schema: u32,
    plan: OwnerPlan,
    digest: String,
    expires_at: String,
}
impl ExactPlan {
    /// The validated plan to show and when it can no longer be executed.
    fn review(
        self,
        operation: &str,
        command: &str,
        session: transport::Ended,
        cancellation: Option<Unavailable>,
    ) -> Result<(OperationPlan, Instant), NativeError> {
        self.validate(operation, command)?;
        let owner_expiry = time::OffsetDateTime::parse(
            &self.expires_at,
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(|_| transport::invalid())?;
        let remaining = owner_expiry - time::OffsetDateTime::now_utc();
        if !remaining.is_positive() {
            return Err(expired());
        }
        let expires = Instant::now()
            + Duration::try_from(remaining)
                .map_err(|_| transport::invalid())?
                .min(Duration::from_secs(300));
        let (assessment, recovery) = (self.plan.assessment(), self.plan.recovery());
        let plan = OperationPlan {
            plan_id: random_id()?,
            digest: self.digest,
            operation_id: self.plan.operation_id,
            summary: self.plan.command,
            confirmation: self.plan.confirmation,
            consequences: self.plan.consequences,
            expires_at: self.expires_at,
            deadline: expires,
            steps: self.plan.steps,
            target: self.plan.target,
            privilege: self.plan.privilege,
            assessment,
            recovery,
            confirmation_request: self.plan.confirmation_request,
            session,
            cancellation,
            no_password: None,
        };
        Ok((plan, expires))
    }
    fn validate(&self, operation: &str, command: &str) -> Result<(), NativeError> {
        if self.schema != 1
            || self.step_schema != 1
            || self.plan.operation_id != operation
            || self.plan.command != command
            || self.plan.effect != "mutate"
            || (self.plan.confirmed && self.plan.confirmation != "never")
            || !matches!(
                self.plan.confirmation.as_str(),
                "never" | "prompt-default-yes" | "prompt-default-no"
            )
            || !required(self.plan.target.as_str(), 128)
            || self.digest.len() != 64
            || !self
                .digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || time::OffsetDateTime::parse(
                &self.expires_at,
                &time::format_description::well_known::Rfc3339,
            )
            .is_err()
            || self.plan.steps.is_empty()
            || self.plan.steps.len() > MAX_ARRAY_ITEMS
            || self.plan.consequences.len() > MAX_ARRAY_ITEMS
            || !self.plan.privilege.as_ref().is_none_or(Privilege::valid)
            || self
                .plan
                .consequences
                .iter()
                .any(|value| !required(value, 8192))
            || self
                .plan
                .assessment()
                .is_some_and(|assessment| !assessment.valid())
            || self
                .plan
                .confirmation_request
                .as_ref()
                .is_some_and(|request| !request.valid())
        {
            return Err(transport::invalid());
        }
        let mut seen = HashSet::new();
        for step in &self.plan.steps {
            if [
                &step.id,
                &step.target,
                &step.observed,
                &step.desired,
                &step.verify,
            ]
            .iter()
            .any(|value| !required(value, 512))
                || !matches!(step.decision.as_str(), "apply" | "skip" | "conditional")
                || step.preconditions.len() > MAX_ARRAY_ITEMS
                || step.preconditions.iter().any(|value| !required(value, 512))
                || step.depends_on.len() > MAX_ARRAY_ITEMS
                || step.depends_on.iter().any(|value| !seen.contains(value))
                || step
                    .consequence
                    .as_ref()
                    .is_some_and(|value| !required(value, 512))
                || !seen.insert(step.id.clone())
            {
                return Err(transport::invalid());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationPlan {
    pub plan_id: String,
    pub digest: String,
    pub operation_id: String,
    summary: String,
    confirmation: String,
    consequences: Vec<String>,
    expires_at: String,
    #[serde(skip)]
    deadline: Instant,
    steps: Vec<Step>,
    target: PlanTarget,
    privilege: Option<Privilege>,
    assessment: Option<PlanAssessment>,
    recovery: Option<PlanRecovery>,
    confirmation_request: Option<ConfirmationRequest>,
    #[serde(skip)]
    session: transport::Ended,
    /// Why the operation cannot be cancelled: another session of the owner can differ.
    #[serde(skip)]
    cancellation: Option<Unavailable>,
    #[serde(skip)]
    no_password: Option<Unavailable>,
}
/// Returned only before an execute request is admitted to the ordered RPC writer.
/// Once admitted, an uncertain owner/transport outcome arrives as an Unknown event.
#[derive(Debug)]
pub struct ExecutionNotSubmitted {
    error: NativeError,
}

/// Transient store failures that leave an unsubmitted execution's review intact.
/// Use only with a proven not-submitted result (or before calling Execute).
/// Retrying still revalidates registration, digest, expiry and session state.
pub fn retryable_not_submitted(error: &NativeError) -> bool {
    matches!(
        error.code.as_str(),
        "connection_store_busy" | "connection_store_io"
    )
}

impl ExecutionNotSubmitted {
    pub fn error(&self) -> &NativeError {
        &self.error
    }
    pub fn into_error(self) -> NativeError {
        self.error
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    operation_id: String,
}
pub(crate) fn validate_execution(value: &Value, operation: &str) -> Result<(), NativeError> {
    if value.pointer("/plan/operationId").and_then(Value::as_str) != Some(operation)
        || value.pointer("/plan/confirmed").and_then(Value::as_bool) != Some(true)
        || value.pointer("/result/status").and_then(Value::as_str) != Some("ok")
    {
        Err(transport::invalid())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture(name: &str) -> Value {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../contract/yard-rpc/v1/fixtures")
            .join(format!("{name}.json"));
        serde_json::from_slice::<Value>(&std::fs::read(file).unwrap()).unwrap()["result"].clone()
    }
    #[test]
    fn shared_query_results_match_native_boundary() {
        decode::<ProfileList>(fixture("profile-list"))
            .unwrap()
            .validate("default")
            .unwrap();
        decode::<SettingsList>(fixture("settings-list"))
            .unwrap()
            .validate("default")
            .unwrap();
        decode::<HostSyncStatus>(fixture("host-sync-status"))
            .unwrap()
            .validate("example-owner")
            .unwrap();
        decode::<ExactPlan>(fixture("operation-exact"))
            .unwrap()
            .validate("selection-1", "config")
            .unwrap();
        decode::<CurrentContext>(fixture("context"))
            .unwrap()
            .validate(None)
            .unwrap();
        decode::<OwnerInventory>(fixture("owner-inventory"))
            .unwrap()
            .into_snapshot(
                "0.41.0".into(),
                "default".into(),
                crate::read_start::ReadStart::before(|| ()).0,
            )
            .unwrap();
        validate_execution(&fixture("operation-execute"), "selection-1").unwrap();
        assert!(follow_ups::parse(&fixture("operation-execute")).is_empty());
        validate_execution(&fixture("operation-execute-follow-ups"), "update-1").unwrap();
        let profiles = decode::<ProfileList>(fixture("profile-list"))
            .unwrap()
            .profiles;
        let levels: Vec<_> = profiles[0]
            .provenance()
            .iter()
            .map(|level| (level.action().as_str(), level.scope()))
            .collect();
        assert_eq!(levels, [("add", "shared"), ("list", "yard")]);
        assert!(profiles[1].provenance().is_empty());
        assert!(!decode::<YardStatus>(fixture("yard-status"))
            .unwrap()
            .facts()
            .unwrap()
            .is_empty());
    }
    #[test]
    fn profile_selection_preserves_owner_list_whitespace() {
        let mut value = fixture("profile-list");
        for selection in [
            "core\ntools",
            "core\r\n\ttools",
            "core\u{000b}\u{000c}\u{0085}tools",
        ] {
            value["selection"]["value"] = json!(selection);
            value["selection"]["provenance"][0]["value"] = json!(selection);
            decode::<ProfileList>(value.clone())
                .unwrap()
                .validate("default")
                .unwrap();
        }
        for selection in ["core\0tools", "core\u{001b}tools"] {
            value["selection"]["value"] = json!(selection);
            assert!(decode::<ProfileList>(value.clone())
                .unwrap()
                .validate("default")
                .is_err());
            value["selection"]["value"] = json!("core tools");
            value["selection"]["provenance"][0]["value"] = json!(selection);
            assert!(decode::<ProfileList>(value.clone())
                .unwrap()
                .validate("default")
                .is_err());
        }
    }
    #[test]
    fn exact_plan_requires_complete_bound_acyclic_steps() {
        let mut value = fixture("operation-exact");
        decode::<ExactPlan>(value.clone())
            .unwrap()
            .validate("selection-1", "config")
            .unwrap();
        assert!(decode::<ExactPlan>(value.clone())
            .unwrap()
            .validate("another-operation", "config")
            .is_err());
        value["plan"]["steps"][0]["dependsOn"] = json!(["config.write"]);
        assert!(decode::<ExactPlan>(value)
            .unwrap()
            .validate("selection-1", "config")
            .is_err());
    }
    #[test]
    fn mismatched_schemas_and_owner_identity_fail_closed() {
        let mut value = fixture("profile-list");
        value["schemaVersion"] = json!(2);
        assert!(decode::<ProfileList>(value)
            .unwrap()
            .validate("default")
            .is_err());
        assert!(decode::<HostSyncStatus>(fixture("host-sync-status"))
            .unwrap()
            .validate("different-owner")
            .is_err());
    }
    #[test]
    fn owner_execution_must_be_confirmed_and_verified() {
        assert!(validate_execution(
            &json!({"plan":{"operationId":"one","confirmed":true},"result":{"status":"ok"}}),
            "one"
        )
        .is_ok());
        assert!(validate_execution(
            &json!({"plan":{"operationId":"one","confirmed":true},"result":{"status":"running"}}),
            "one"
        )
        .is_err());
    }
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod client_tests;

#[cfg(test)]
#[path = "compatibility_tests.rs"]
mod compatibility_tests;

// Read-only presentation access to native validated DTOs.
impl Provenance {
    pub fn scope(&self) -> &str {
        &self.scope
    }
    pub fn role(&self) -> &str {
        &self.role
    }
    pub fn status(&self) -> &str {
        self.status.label()
    }
    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }
}
impl ProfileLevel {
    pub fn action(&self) -> &SelectionAction {
        &self.action
    }
    pub fn scope(&self) -> &str {
        &self.scope
    }
    pub fn role(&self) -> &str {
        &self.role
    }
}
impl Selection {
    pub fn requested(&self) -> &[String] {
        &self.requested
    }
    pub fn effective(&self) -> &[String] {
        &self.effective
    }
    pub fn present(&self) -> bool {
        self.present
    }
    pub fn value(&self) -> &str {
        &self.value
    }
    pub fn provenance(&self) -> &[Provenance] {
        &self.provenance
    }
}
impl Profile {
    pub fn provenance(&self) -> &[ProfileLevel] {
        &self.provenance
    }
    pub fn descriptor_version(&self) -> Option<&str> {
        self.descriptor_version
            .as_ref()
            .map(DescriptorVersion::label)
    }
    pub fn requested(&self) -> bool {
        self.requested
    }
    pub fn effective(&self) -> bool {
        self.effective
    }
    pub fn reason(&self) -> &str {
        &self.reason
    }
    pub fn source_group(&self) -> &str {
        &self.source_group
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn has_yard_preset(&self) -> bool {
        self.has_yard_preset
    }
    pub fn selected(&self) -> bool {
        self.selected
    }
    pub fn provisionable(&self) -> bool {
        self.provisionable
    }
    pub fn provision_scope(&self) -> &str {
        self.provision_scope.label()
    }
    pub fn eligible(&self) -> bool {
        self.eligible
    }
    pub fn eligibility(&self) -> &str {
        self.eligibility.label()
    }
    pub fn convergence(&self) -> &str {
        self.convergence.label()
    }
    pub fn diagnostic(&self) -> Option<&str> {
        self.diagnostic.as_ref().map(ProfileDiagnostic::label)
    }
    pub fn resources(&self) -> &[String] {
        &self.resources
    }
}
impl Setting {
    pub fn name(&self) -> &str {
        &self.name
    }
    /// What it does, in the words of the owner.
    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }
    pub fn kind(&self) -> &str {
        self.kind.label()
    }
    pub fn value_type(&self) -> &str {
        self.value_type.label()
    }
    pub fn default(&self) -> Option<&str> {
        self.default.as_deref()
    }
    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }
    pub fn value_available(&self) -> bool {
        self.value_available
    }
    pub fn scopes(&self) -> Vec<&str> {
        self.scopes.iter().map(SettingScope::label).collect()
    }
    pub fn application(&self) -> &str {
        self.application.label()
    }
    pub fn owner(&self) -> &str {
        &self.owner
    }
    pub fn choices(&self) -> &[String] {
        &self.choices
    }
    pub fn minimum(&self) -> i64 {
        self.minimum
    }
    pub fn maximum(&self) -> i64 {
        self.maximum
    }
    pub fn optional(&self) -> bool {
        self.optional
    }
    /// Whether it can be kept in the shared settings.
    pub fn syncable(&self) -> bool {
        self.syncable
    }
    pub fn editable(&self) -> bool {
        self.editable
    }
    pub fn provenance(&self) -> &[Provenance] {
        &self.provenance
    }
}
impl Fact {
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn value(&self) -> &str {
        &self.value
    }
}
impl YardDetails {
    pub fn profiles(&self) -> &Part<Profiles> {
        &self.profiles
    }
    pub fn settings(&self) -> &Part<Vec<Setting>> {
        &self.settings
    }
    pub fn diagnostics(&self) -> &Part<Vec<Fact>> {
        &self.diagnostics
    }
    pub fn subyard(&self) -> &Subyard {
        &self.subyard
    }
}
impl HostDetails {
    /// Only for the presets of a new yard.
    pub fn profiles(&self) -> &Part<Vec<Profile>> {
        &self.profiles
    }
    pub fn settings(&self) -> &Part<Vec<Setting>> {
        &self.settings
    }
    pub fn diagnostics(&self) -> &[Fact] {
        &self.diagnostics
    }
    pub fn sync(&self) -> &Part<HostSyncStatus> {
        &self.sync
    }
    pub fn subyard(&self) -> &Subyard {
        &self.subyard
    }
}
impl HostSyncStatus {
    pub fn automation(&self) -> &str {
        self.automation.label()
    }
    pub fn offline(&self) -> bool {
        self.offline
    }
    pub fn host_id(&self) -> &str {
        &self.host_id
    }
    pub fn registration(&self) -> &str {
        self.registration.label()
    }
    pub fn host_id_pending(&self) -> bool {
        self.host_id_pending
    }
    pub fn recovery_required(&self) -> bool {
        self.recovery_required
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn applied_commit(&self) -> &str {
        &self.applied_commit
    }
    pub fn git(&self) -> Option<&SyncGit> {
        self.git.as_ref()
    }
    pub fn credentials(&self) -> &SyncCredentials {
        &self.credentials
    }
}
impl SyncGit {
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn upstream(&self) -> &str {
        &self.upstream
    }
    pub fn head(&self) -> &str {
        &self.head
    }
    pub fn relation(&self) -> &str {
        &self.relation
    }
    pub fn worktree(&self) -> &str {
        &self.worktree
    }
    pub fn remote(&self) -> &str {
        &self.remote
    }
    pub fn available(&self) -> bool {
        self.available
    }
    pub fn staged(&self) -> u64 {
        self.staged
    }
    pub fn unstaged(&self) -> u64 {
        self.unstaged
    }
    pub fn untracked(&self) -> u64 {
        self.untracked
    }
    pub fn conflicts(&self) -> u64 {
        self.conflicts
    }
    pub fn ahead(&self) -> u64 {
        self.ahead
    }
    pub fn behind(&self) -> u64 {
        self.behind
    }
    pub fn last_fetch(&self) -> &str {
        &self.last_fetch
    }
}
impl SyncCredentials {
    pub fn state(&self) -> &str {
        self.state.label()
    }
    pub fn records(&self) -> u64 {
        self.records
    }
    pub fn conflicts(&self) -> u64 {
        self.conflicts
    }
    pub fn peers(&self) -> &[SyncPeer] {
        &self.peers
    }
}
impl SyncPeer {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn role(&self) -> &str {
        &self.role
    }
    pub fn manual_only(&self) -> bool {
        self.manual_only
    }
    pub fn trusted(&self) -> bool {
        self.trusted
    }
    pub fn last_attempt(&self) -> i64 {
        self.last_attempt
    }
    pub fn last_success(&self) -> i64 {
        self.last_success
    }
    pub fn consecutive_failures(&self) -> u64 {
        self.consecutive_failures
    }
    pub fn next_retry(&self) -> i64 {
        self.next_retry
    }
    pub fn failed(&self) -> bool {
        self.failed
    }
}
impl Step {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn target(&self) -> &str {
        &self.target
    }
    pub fn observed(&self) -> &str {
        &self.observed
    }
    pub fn desired(&self) -> &str {
        &self.desired
    }
    pub fn decision(&self) -> &str {
        &self.decision
    }
    pub fn preconditions(&self) -> &[String] {
        &self.preconditions
    }
    pub fn depends_on(&self) -> &[String] {
        &self.depends_on
    }
    pub fn verify(&self) -> &str {
        &self.verify
    }
    pub fn consequence(&self) -> Option<&str> {
        self.consequence.as_deref()
    }
}
impl OperationPlan {
    /// The session that made this plan ended, so it can no longer be executed.
    pub fn session_ended(&self) -> bool {
        self.session.get()
    }
    /// Why the session that runs this plan cannot cancel it.
    pub fn cancellation(&self) -> Option<&Unavailable> {
        self.cancellation.as_ref()
    }
    /// Why no administrator password can reach this host, whatever the plan needs.
    pub fn no_password(&self) -> Option<&Unavailable> {
        self.no_password.as_ref()
    }
    pub fn target(&self) -> &str {
        self.target.label()
    }
    pub fn summary(&self) -> &str {
        &self.summary
    }
    pub fn confirmation(&self) -> &str {
        &self.confirmation
    }
    /// Whether it can be undone. `None` if the owner did not assess the plan at all.
    pub fn recovery(&self) -> Option<&PlanRecovery> {
        self.recovery.as_ref()
    }
    pub fn consequences(&self) -> &[String] {
        &self.consequences
    }
    pub fn expires_at(&self) -> &str {
        &self.expires_at
    }
    /// Until when the plan can be executed, taken when it arrived. A longer time of the owner is
    /// cut.
    pub fn deadline(&self) -> Instant {
        self.deadline
    }
    /// Whether it uses root on the host; `None` if the plan does not say.
    pub fn privilege(&self) -> Option<&Privilege> {
        self.privilege.as_ref()
    }
    pub fn assessment(&self) -> Option<&PlanAssessment> {
        self.assessment.as_ref()
    }
    /// What the owner asks before the plan runs.
    pub fn confirmation_request(&self) -> Option<&ConfirmationRequest> {
        self.confirmation_request.as_ref()
    }
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
    /// The release of Subyard that it makes active, if it names one.
    pub fn release(&self) -> Option<ReleaseId> {
        ReleaseId::of_plan(&self.steps)
    }
}
impl Started {
    pub fn operation_id(&self) -> &str {
        &self.operation_id
    }
}
