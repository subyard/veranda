use crate::follow_ups::Marks;
use crate::linking::{self, Job, Target, To};
use crate::model::{Basis, Link};
use crate::password::Obstacle;
use crate::probe::{Probe, Request};
use crate::shared::Question;
use crate::state::{AppState, Scope, StateKey};
use async_channel::{Receiver, Sender};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use veranda_lib::actions::Chosen;
use veranda_lib::askpass::{self, Reply};
use veranda_lib::client::{
    retryable_not_submitted, Assessment, Client, ConnectionAttempt, HostDetails, OperationPlan,
    Part, PlanCancel, Planned, Removal, Setting, SlowParts, VerandaEvent, Verified, YardDetails,
    EVICTED,
};
use veranda_lib::connect::orca::{self, Orca, Paired, Pairing};
use veranda_lib::connections::{ConnectionSummary, NavigationSelection};
use veranda_lib::follow_ups::FollowUp;
use veranda_lib::functions::Subyard;
use veranda_lib::history::History;
use veranda_lib::local_fleet::{LocalFleetSnapshot, NativeError};
use veranda_lib::protected::{self, Outcome, Told};
use veranda_lib::shared::state::{HostKey, HostRead};

/// The connection of an owner and its first read.
type OwnerRead = (Option<String>, Result<LocalFleetSnapshot, NativeError>);

pub enum Update {
    AppResult(u64, Box<Result<veranda_lib::client::YardApps, NativeError>>),
    Installed(veranda_lib::installed::Installed),
    Apps(
        Basis,
        u64,
        Box<Result<veranda_lib::client::YardApps, NativeError>>,
    ),
    Initialized {
        connections: Vec<ConnectionSummary>,
        selection: Option<Box<NavigationSelection>>,
        local: Box<Result<LocalFleetSnapshot, NativeError>>,
        remote: Option<Box<OwnerRead>>,
        preference_error: Option<NativeError>,
        state: Result<AppState, NativeError>,
    },
    Fleet {
        generation: u64,
        connection: Option<String>,
        /// The explicit request that this read answers.
        request: Option<Request>,
        invalidation: u64,
        result: Result<LocalFleetSnapshot, NativeError>,
    },
    /// The inventory of a host that was not open when it was asked for.
    Loaded {
        /// The session that answered stays open, so that a change is heard of.
        session: bool,
        load: Load,
        /// Nothing was reported from there since the read began.
        current: bool,
        result: Result<LocalFleetSnapshot, NativeError>,
    },
    /// One host of the shared settings.
    Shared {
        host: HostKey,
        number: u64,
        result: Result<Box<HostRead>, NativeError>,
    },
    Saved {
        selection: NavigationSelection,
        result: Result<(), NativeError>,
    },
    Reviewed {
        id: u64,
        result: Result<Assessment, NativeError>,
    },
    Connected {
        id: u64,
        result: Result<ConnectionSummary, NativeError>,
    },
    Cancelled {
        id: u64,
    },
    RemovalAssessed {
        connection: String,
        result: Result<Removal, NativeError>,
    },
    RemovalDeclined,
    Removed {
        connection: String,
        result: Result<(), NativeError>,
    },
    Details {
        basis: Basis,
        result: Result<Details, NativeError>,
    },
    /// The parts that take longer, some time after the details that they belong to.
    Slow {
        basis: Basis,
        parts: Box<SlowParts>,
    },
    /// The history of the settings after a look at the Git server.
    Looked {
        basis: Basis,
        history: Part<History>,
    },
    StateSaved {
        revision: u64,
        result: Result<(), NativeError>,
    },
    /// What the host shows after the operation of this request.
    Verified {
        request: u64,
        result: Result<Box<Verified>, NativeError>,
    },
    Planned {
        request: u64,
        result: Result<Planned, NativeError>,
    },
    /// The yard of the pairing link that this request plans. It comes before the plan.
    Linkable {
        request: u64,
        target: Box<orca::Target>,
    },
    /// What a job on this computer found or did.
    Linked {
        serial: u64,
        answer: Box<linking::Answer>,
    },
    /// No link was asked for: this operation was never sent.
    NotLinked {
        id: String,
        error: NativeError,
    },
    /// What Orca of this computer did with the link of this operation.
    Paired {
        id: String,
        paired: Box<Paired>,
    },
    /// The link for another device.
    PairingLink(protected::Secret),
    /// This computer asks for the administrator password, or does not any more.
    Password(askpass::Event),
    /// The stream of this operation ended before its password was sent.
    StreamLost(String),
    Executed {
        request: u64,
        result: Result<String, NotSubmitted>,
    },
    Discarded {
        request: u64,
        result: Result<(), NativeError>,
    },
    OperationCancelled {
        request: u64,
        result: Result<(), NativeError>,
    },
    Launched {
        generation: u64,
        scope: Scope,
        copy: bool,
        result: Result<String, NativeError>,
    },
    Events,
    Closed,
}

/// Ends the planning of one operation, and its execution if it is on a stream of its own.
#[derive(Default)]
pub struct Planning {
    session: PlanCancel,
    stream: protected::Cancel,
}
impl Planning {
    /// Never waits for the host.
    pub fn cancel(&self) {
        self.session.cancel();
        self.stream.cancel();
    }
}

/// Concrete pre-admission failure, including failed local intent persistence.
pub struct NotSubmitted(pub NativeError);

pub enum Details {
    Host(Box<HostDetails>),
    Yard(Box<YardDetails>),
}
impl Details {
    pub fn subyard(&self) -> &Subyard {
        match self {
            Self::Host(details) => details.subyard(),
            Self::Yard(details) => details.subyard(),
        }
    }
    pub fn settings(&self) -> &Part<Vec<Setting>> {
        match self {
            Self::Host(details) => details.settings(),
            Self::Yard(details) => details.settings(),
        }
    }
}

/// What a plan is asked for.
pub struct PlanRequest {
    pub request: u64,
    pub scope: Scope,
    pub command: String,
    pub arguments: Vec<String>,
    /// What was chosen, if the request has only its name.
    pub chosen: Option<Chosen>,
    /// On a stream that takes the administrator password, whatever the plan says of it.
    pub enter: bool,
    /// The plan is one for a link.
    pub pairing: Option<Pairing>,
}

pub enum OwnerCommand {
    /// Saves the intent of a plan on a stream, which is sent after that.
    Intend {
        request: u64,
        operation_id: String,
        state: AppState,
    },
    Execute {
        request: u64,
        plan: Box<OperationPlan>,
        state: AppState,
    },
    Discard {
        request: u64,
        plan_id: String,
    },
    Cancel {
        request: u64,
        operation_id: String,
    },
    Launch {
        generation: u64,
        scope: Scope,
        project: Option<String>,
        kind: String,
        copy: bool,
    },
}

/// What an owner says of an operation.
pub struct Heard {
    pub event: VerandaEvent,
    /// It proves that nothing was started. Only a stream does: a session says the same words of a
    /// step in the middle.
    pub unchanged: bool,
}
impl From<VerandaEvent> for Heard {
    fn from(event: VerandaEvent) -> Self {
        Self {
            event,
            unchanged: false,
        }
    }
}

fn record_operation(events: &mut HashMap<String, Heard>, id: String, heard: Heard) {
    let terminal = |state: &str| matches!(state, "completed" | "failed" | "cancelled" | "unknown");
    if events
        .get(&id)
        .is_some_and(|old| terminal(&old.event.state))
    {
        return;
    }
    if events.len() == 32 && !events.contains_key(&id) {
        if !terminal(&heard.event.state) {
            return;
        }
        // Authoritative completion must survive a storm of progress hints.
        if let Some(old) = events
            .iter()
            .find(|(_, old)| !terminal(&old.event.state))
            .map(|(id, _)| id.clone())
        {
            events.remove(&old);
        } else {
            return;
        }
    }
    events.insert(id, heard);
}

/// Outcomes that arrived while the window was closing. Any other operation stays
/// recorded as unknown, which is what it was saved as before it was submitted.
fn save_outcomes(
    native: &Client,
    mut baseline: Result<Vec<u8>, NativeError>,
    events: HashMap<String, Heard>,
    left: &[Remainder],
) -> Result<(), NativeError> {
    let bytes = baseline.as_ref().map_err(Clone::clone)?;
    let mut state = AppState::decode(bytes)?;
    for (id, heard) in &events {
        state.outcome(id, &heard.event.state);
    }
    for left in left {
        state.keep(left, &Marks::read());
    }
    if state.encode()? == *bytes {
        return Ok(());
    }
    save_state(native, &mut baseline, &state)
}

fn save_state(
    native: &Client,
    baseline: &mut Result<Vec<u8>, NativeError>,
    state: &AppState,
) -> Result<(), NativeError> {
    let expected = baseline.as_ref().map_err(Clone::clone)?;
    let bytes = state.encode()?;
    match native.save_desktop_document(expected, &bytes) {
        Ok(()) => {
            *baseline = Ok(bytes);
            Ok(())
        }
        Err(error) => {
            // Keep the comparison baseline for a retry. If the store did change
            // (a concurrent edit, or an io error reported after the replace
            // landed), the retry fails the compare-and-save check with a
            // non-retryable error and the plan is discarded, so a retry offer
            // can be wrong but never submits twice.
            if !retryable_not_submitted(&error) {
                *baseline = Err(error.clone());
            }
            Err(error)
        }
    }
}

/// Callbacks are hints, never ordered inventory. A hint invalidates every read
/// started before it, even when callback delivery lags a newer native snapshot.
#[derive(Default)]
pub(crate) struct Invalidations {
    hints: HashMap<Option<String>, Hint>,
    links: HashMap<Option<String>, Link>,
    /// What operations left to do, of sessions and of protected streams.
    left: Vec<Remainder>,
}

/// What one operation left to do on its host.
pub struct Remainder {
    pub host: StateKey,
    pub follow_ups: Vec<FollowUp>,
    pub ended: Instant,
}

#[derive(Default)]
struct Hint {
    version: u64,
    dirty: bool,
    available: bool,
    last_available: u64,
    failed: Option<(u64, NativeError)>,
    /// How often something of this host was asked for. An answer to an earlier question is obsolete.
    asked: u64,
}

impl Invalidations {
    pub(crate) fn hint(&mut self, connection: Option<String>, available: bool) {
        let entry = self.hints.entry(connection).or_default();
        entry.version = entry
            .version
            .checked_add(1)
            .expect("invalidation counter exhausted");
        entry.dirty = true;
        entry.available |= available;
        if available {
            entry.last_available = entry.version;
        }
    }

    pub(crate) fn version(&self, connection: &Option<String>) -> u64 {
        self.hints.get(connection).map_or(0, |entry| entry.version)
    }

    /// A read begins. It says itself whether it left a session, so only one that is dropped from
    /// now on counts.
    fn started(&mut self, connection: &Option<String>) -> u64 {
        if self.links.get(connection) == Some(&Link::Dropped) {
            self.links.remove(connection);
        }
        self.version(connection)
    }

    pub(crate) fn finished(&mut self, connection: &Option<String>, error: Option<&NativeError>) {
        let entry = self.hints.entry(connection.clone()).or_default();
        entry.failed = error.map(|error| (entry.version, error.clone()));
    }

    /// The window asks for an inventory or a page. Returns the mark of this question.
    fn asks(&mut self, connection: &Option<String>) -> (u64, u64) {
        let entry = self.hints.entry(connection.clone()).or_default();
        entry.asked += 1;
        (entry.version, entry.asked)
    }

    /// A page was read. It says nothing about the host if something was asked for or changed since.
    fn page_finished(
        &mut self,
        connection: &Option<String>,
        mark: (u64, u64),
        error: Option<&NativeError>,
    ) {
        let entry = self.hints.get(connection);
        if entry.is_some_and(|entry| (entry.version, entry.asked) == mark) {
            self.finished(connection, error);
        }
    }

    /// Why this host is not read by itself: it failed, and nothing says that it is there again.
    fn closed(&self, connection: &Option<String>, explicit: bool) -> Option<&NativeError> {
        let entry = self.hints.get(connection).filter(|_| !explicit)?;
        let (failed, error) = entry.failed.as_ref()?;
        (entry.last_available <= *failed).then_some(error)
    }

    pub(crate) fn permits_read(&self, connection: &Option<String>, explicit: bool) -> bool {
        self.closed(connection, explicit).is_none()
    }

    fn take(&mut self) -> Vec<(Option<String>, bool)> {
        self.hints
            .iter_mut()
            .filter_map(|(connection, entry)| {
                if std::mem::take(&mut entry.dirty) {
                    Some((connection.clone(), std::mem::take(&mut entry.available)))
                } else {
                    None
                }
            })
            .collect()
    }
}

#[derive(Default)]
struct Pending {
    read: Option<(u64, Option<String>, Option<String>, bool)>,
    /// Belongs to `read` if that is explicit.
    request: Request,
    /// With the mark of the question.
    details: Option<(Basis, (u64, u64))>,
    state: Option<(u64, AppState)>,
    owner: Option<OwnerCommand>,
    save: Option<NavigationSelection>,
    trust: Option<TrustCommand>,
    cancellation: Option<u64>,
    stopped: bool,
}

/// Reads parts of a page on a thread of its own, so that they do not hold up what the user does
/// next. Only the last page that was asked for counts.
#[derive(Default)]
struct SlowQueue(Mutex<Wanted>);
type Read = Box<dyn FnOnce(Basis, &Sender<Update>) + Send>;
#[derive(Default)]
struct Wanted {
    page: Option<(Basis, Read)>,
    /// The objects that are being read. A slow answer of one that was left holds up no other.
    reading: Vec<Scope>,
    stopped: bool,
}
/// How many objects are read at once by one queue. Each read ends after its time limit.
const SLOW_LIMIT: usize = 4;
impl Wanted {
    /// The page that can be read now; an object is never read twice at a time.
    fn next(&mut self) -> Option<(Basis, Read)> {
        let (page, _) = self.page.as_ref().filter(|_| !self.stopped)?;
        if self.reading.len() >= SLOW_LIMIT || self.reading.contains(page.scope()) {
            return None;
        }
        self.reading.push(page.scope().clone());
        self.page.take()
    }
}
impl SlowQueue {
    fn ask(
        self: &Arc<Self>,
        basis: Basis,
        read: impl FnOnce(Basis, &Sender<Update>) + Send + 'static,
        replies: &Sender<Update>,
    ) {
        let next = {
            let mut wanted = self.0.lock().unwrap();
            wanted.page = Some((basis, Box::new(read)));
            wanted.next()
        };
        if let Some(next) = next {
            let (queue, replies) = (self.clone(), replies.clone());
            thread::spawn(move || queue.run(next, &replies));
        }
    }
    fn stop(&self) {
        self.0.lock().unwrap().stopped = true;
    }
    /// Reads until nothing is wanted that could be read here.
    fn run(&self, first: (Basis, Read), replies: &Sender<Update>) {
        let mut next = Some(first);
        while let Some((basis, read)) = next {
            let scope = basis.scope().clone();
            read(basis, replies);
            let mut wanted = self.0.lock().unwrap();
            wanted.reading.retain(|other| *other != scope);
            next = wanted.next();
        }
    }
}
fn read_slowly(
    queue: &Arc<SlowQueue>,
    native: &Arc<Client>,
    basis: Basis,
    replies: &Sender<Update>,
) {
    let native = native.clone();
    // Nobody listens any more once the window is closed; the queues are stopped then.
    let read = move |basis, replies: &Sender<Update>| {
        let _ = replies.send_blocking(slow_parts(&native, basis));
    };
    queue.ask(basis, read, replies);
}
fn read_page(native: &Client, basis: &Basis) -> Result<Details, NativeError> {
    let Scope { connection, yard } = basis.scope().clone();
    match yard {
        Some(yard) => native
            .yard(connection, yard)
            .map(|details| Details::Yard(Box::new(details))),
        None => native
            .host(connection)
            .map(|details| Details::Host(Box::new(details))),
    }
}
fn slow_parts(native: &Client, basis: Basis) -> Update {
    let Scope { connection, yard } = basis.scope().clone();
    let of_yard = yard.is_some();
    let parts = native
        .slow_parts(connection, yard)
        .unwrap_or_else(|error| SlowParts::failed(of_yard, &error));
    Update::Slow {
        basis,
        parts: Box::new(parts),
    }
}
fn look(native: &Client, basis: Basis) -> Update {
    let history = native
        .look_at_repository(basis.scope().connection.clone())
        .unwrap_or_else(Part::Failed);
    Update::Looked { basis, history }
}

/// One host to read in the background.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Load {
    pub connection: Option<String>,
    /// `Host::visits` when it was asked for. The host was open since then if it differs.
    pub visit: u64,
    /// Whether a connection may be opened for it. Otherwise only an open one is used.
    pub open: bool,
}

/// What can be read of a host in the background.
trait Asked: Clone + Send + 'static {
    fn host(&self) -> &Option<String>;
    /// The same was asked for once more before it was read.
    fn renew(&mut self, newer: Self);
    /// The answer without an attempt.
    fn refused(self, error: NativeError) -> Update;
}
impl Asked for Load {
    fn host(&self) -> &Option<String> {
        &self.connection
    }
    fn renew(&mut self, newer: Self) {
        self.visit = newer.visit;
        self.open |= newer.open;
    }
    fn refused(self, error: NativeError) -> Update {
        Update::Loaded {
            load: self,
            session: false,
            current: true,
            result: Err(error),
        }
    }
}
impl Asked for Question {
    fn host(&self) -> &Option<String> {
        &self.host.0
    }
    /// Only the answer to the last question counts.
    fn renew(&mut self, newer: Self) {
        *self = newer;
    }
    fn refused(self, error: NativeError) -> Update {
        Update::Shared {
            host: self.host,
            number: self.number,
            result: Err(error),
        }
    }
}

/// How many hosts are read at once, apart from the one that is open.
const LOAD_LIMIT: usize = 4;

/// Reads hosts in the background on threads that exist only while there is something to read. A
/// host that fails is not tried again by itself.
struct Loader<L = Load>(Mutex<Loads<L>>);
struct Loads<L = Load> {
    /// Each host at most once.
    queue: VecDeque<L>,
    reading: HashSet<Option<String>>,
    threads: usize,
    stopped: bool,
}
impl<L> Default for Loader<L> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}
impl<L> Default for Loads<L> {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            reading: HashSet::new(),
            threads: 0,
            stopped: false,
        }
    }
}
impl<L: Asked> Loads<L> {
    fn ask(&mut self, load: L) {
        let mut queue = self.queue.iter_mut();
        match queue.find(|queued| queued.host() == load.host()) {
            Some(queued) => queued.renew(load),
            None => self.queue.push_back(load),
        }
    }
    /// The next host that is not being read now.
    fn next(&mut self) -> Option<L> {
        if self.stopped {
            return None;
        }
        let free = |load: &L| !self.reading.contains(load.host());
        let place = self.queue.iter().position(free)?;
        let load = self.queue.remove(place)?;
        self.reading.insert(load.host().clone());
        Some(load)
    }
    /// Takes out what waits for these hosts.
    fn without(&mut self, hosts: &[Option<String>]) -> Vec<L> {
        let mut queue = self.queue.drain(..);
        let (refused, rest) = queue.by_ref().partition(|load| hosts.contains(load.host()));
        drop(queue);
        self.queue = rest;
        refused.into()
    }
}
impl<L: Asked> Loader<L> {
    fn ask(
        self: &Arc<Self>,
        loads: Vec<L>,
        read: impl Fn(&L) -> Option<Update> + Clone + Send + 'static,
        needs_agent: impl Fn(&L) -> bool + Clone + Send + 'static,
        replies: &Sender<Update>,
    ) {
        let mut state = self.0.lock().unwrap();
        if state.stopped {
            return;
        }
        loads.into_iter().for_each(|load| state.ask(load));
        while state.threads < LOAD_LIMIT && state.threads < state.queue.len() + state.reading.len()
        {
            state.threads += 1;
            let (loader, read, replies) = (self.clone(), read.clone(), replies.clone());
            let needs_agent = needs_agent.clone();
            thread::spawn(move || loader.run(read, needs_agent, &replies));
        }
    }
    fn run(
        &self,
        read: impl Fn(&L) -> Option<Update>,
        needs_agent: impl Fn(&L) -> bool,
        replies: &Sender<Update>,
    ) {
        loop {
            let load = {
                let mut state = self.0.lock().unwrap();
                let Some(load) = state.next() else {
                    state.threads -= 1;
                    return;
                };
                load
            };
            let update = read(&load);
            let mut refused = vec![];
            let error = update.as_ref().and_then(no_agent);
            let mut waiting: Vec<L> = vec![];
            {
                let mut state = self.0.lock().unwrap();
                state.reading.remove(load.host());
                if error.is_some() {
                    waiting.extend(state.queue.iter().cloned());
                }
            }
            if let Some(error) = error {
                // Asked without the lock, for which the window waits when it adds something.
                waiting.retain(&needs_agent);
                let hosts: Vec<_> = waiting.iter().map(|load| load.host().clone()).collect();
                let loads = self.0.lock().unwrap().without(&hosts).into_iter();
                refused.extend(loads.map(|load| load.refused(error.clone())));
            }
            for update in update.into_iter().chain(refused) {
                // Nobody listens any more once the window is closed; the queue is stopped then.
                let _ = replies.send_blocking(update);
            }
        }
    }
    fn stop(&self) {
        let mut state = self.0.lock().unwrap();
        state.stopped = true;
        state.queue.clear();
    }
}
/// Whether a session has to be opened for this read, which takes a key from the agent.
fn needs_agent(native: &Client, load: &Load) -> bool {
    load.open && load.connection.is_some() && !native.has_session(&load.connection)
}
/// Every other server without a session fails for the same reason, and each attempt could ask the
/// user something.
fn no_agent(update: &Update) -> Option<NativeError> {
    match update {
        Update::Loaded {
            result: Err(error), ..
        }
        | Update::Shared {
            result: Err(error), ..
        } => (error.code == "ssh_agent_unavailable").then(|| error.clone()),
        _ => None,
    }
}
/// The part of the client that reads a host in the background.
trait Peek {
    fn peek(
        &self,
        connection: Option<String>,
        open: bool,
    ) -> Result<Option<LocalFleetSnapshot>, NativeError>;
    fn has_session(&self, connection: &Option<String>) -> bool;
}
impl Peek for Client {
    fn peek(
        &self,
        connection: Option<String>,
        open: bool,
    ) -> Result<Option<LocalFleetSnapshot>, NativeError> {
        Client::peek(self, connection, open)
    }
    fn has_session(&self, connection: &Option<String>) -> bool {
        Client::has_session(self, connection)
    }
}
/// The client is never asked under the lock of `events`: it closes sessions under its own lock and
/// waits there until their last event was received.
fn load(native: &impl Peek, events: &Mutex<Invalidations>, load: &Load) -> Option<Update> {
    let connection = &load.connection;
    let (version, permitted) = {
        let events = events.lock().unwrap();
        // The gate of a read that an event asks for: a host that keeps failing makes no loop.
        let permitted = events.permits_read(connection, load.open);
        (events.version(connection), permitted)
    };
    if !permitted {
        return None;
    }
    let result = native
        .peek(connection.clone(), load.open)
        // Without an open connection what was read last stays, marked as it is.
        .transpose()?;
    let session = native.has_session(connection);
    let mut events = events.lock().unwrap();
    events.finished(connection, result.as_ref().err());
    Some(Update::Loaded {
        load: load.clone(),
        session,
        current: events.version(connection) == version,
        result,
    })
}

enum TrustCommand {
    AssessRemoval {
        connection: String,
    },
    /// Removes the reviewed connection, or keeps it when the user declined.
    Remove {
        connection: String,
        token: String,
        confirmed: bool,
    },
    Assess {
        id: u64,
        destination: String,
        repair: Option<String>,
        attempt: Arc<ConnectionAttempt>,
    },
    Connect {
        id: u64,
        review: Assessment,
        attempt: Arc<ConnectionAttempt>,
    },
}

impl Pending {
    fn queue_cancel(&mut self, id: u64) {
        // A late old reaper is a separate control message, never a replacement
        // for a newer assessment/connection. Only one GUI flow can be active.
        self.cancellation = Some(self.cancellation.map_or(id, |queued| queued.max(id)));
    }
    fn read(
        &mut self,
        generation: u64,
        connection: Option<String>,
        yard: Option<String>,
        explicit: bool,
    ) {
        if self.read.as_ref().is_some_and(
            |(old_generation, old_connection, old_yard, old_explicit)| {
                *old_generation == generation
                    && *old_connection == connection
                    && *old_yard == yard
                    && *old_explicit
                    && !explicit
            },
        ) {
            return;
        }
        self.read = Some((generation, connection, yard, explicit));
    }
}

#[derive(Default)]
struct ReviewedToken(Option<(u64, String)>);

impl ReviewedToken {
    fn replace(&mut self, id: u64, token: Option<String>) -> Option<String> {
        let previous = self.0.take().map(|(_, token)| token);
        self.0 = token.map(|token| (id, token));
        previous
    }

    fn take_for(&mut self, id: u64) -> Option<String> {
        if self.0.as_ref().is_some_and(|(owner, _)| *owner == id) {
            self.0.take().map(|(_, token)| token)
        } else {
            None
        }
    }

    fn consume_review(&mut self, id: u64, token: &str) -> bool {
        if self
            .0
            .as_ref()
            .is_some_and(|(owner, reviewed)| *owner == id && reviewed == token)
        {
            self.0 = None;
            true
        } else {
            false
        }
    }
}

/// Whether a confirmed request was sent. Its thread and the window that closes decide that together.
#[derive(Default)]
pub struct Sent(std::sync::OnceLock<bool>);
impl Sent {
    /// False if the window has closed before.
    fn now(&self) -> bool {
        *self.0.get_or_init(|| true)
    }
    /// From now on it is not sent. False if it was.
    pub fn never(&self) -> bool {
        !*self.0.get_or_init(|| false)
    }
}

fn receive_event(
    events: &Mutex<Invalidations>,
    operations: &Mutex<HashMap<String, Heard>>,
    probe: &Probe,
    heard: impl Into<Heard>,
) {
    let Heard { event, unchanged } = heard.into();
    let nothing = unchanged || event.follow_ups.is_empty();
    if let (Some(answer), false) = (event.answer.clone(), nothing) {
        if let Ok(mut events) = events.lock() {
            events.left.push(Remainder {
                host: StateKey {
                    connection: event.connection_id.clone(),
                    host: answer.host_id,
                    yard: None,
                },
                follow_ups: event.follow_ups.clone(),
                ended: answer.at,
            });
        }
    }
    if let Some(id) = &event.operation_id {
        if let Ok(mut operations) = operations.lock() {
            record_operation(&mut operations, id.clone(), Heard { event, unchanged });
        }
    } else if let Ok(mut pending) = events.lock() {
        if event.state == EVICTED {
            // What was read last is as old as before, so nothing is read again.
            if event.yard.is_none() {
                pending.links.insert(event.connection_id, Link::Dropped);
            }
            return;
        }
        probe.event_received(&event);
        // Snapshot values are never authoritative Worker results.
        if event.yard.is_none() {
            let link = match event.error {
                Some(error) => Some(Link::Failed(error)),
                None if event.state == "reconnecting" => Some(Link::Reconnecting),
                None => None,
            };
            match link {
                Some(link) => pending.links.insert(event.connection_id.clone(), link),
                None => pending.links.remove(&event.connection_id),
            };
        }
        pending.hint(event.connection_id, event.snapshot.is_some());
    }
}
/// [`receive_event`] adds what is left to do first and the end after it. This takes them the other way
/// round, so that no end is handed out before what it left to do.
fn take_operations(
    events: &Mutex<Invalidations>,
    operations: &Mutex<HashMap<String, Heard>>,
    keep: impl FnOnce(Vec<Remainder>),
) -> Vec<Heard> {
    let ended = std::mem::take(&mut *operations.lock().unwrap());
    let left = events
        .lock()
        .map(|mut events| std::mem::take(&mut events.left));
    keep(left.unwrap_or_default());
    ended.into_values().collect()
}
/// One current read, preference write and trust command, independent of click/event frequency.
/// The worker sleeps on the condition variable; no idle timer or polling loop.
pub struct Worker {
    pending: Arc<(Mutex<Pending>, Condvar)>,
    events: Arc<Mutex<Invalidations>>,
    client: Arc<Client>,
    updates: Sender<Update>,
    /// Ends with the last saved desktop document.
    thread: Option<JoinHandle<Result<Vec<u8>, NativeError>>>,
    /// For the parts of a page. The owner looks some of them up in the yard, which can take long.
    pages: Arc<SlowQueue>,
    /// For its slow parts, and for a look at the Git server.
    slow: Arc<SlowQueue>,
    /// It waits for a server that is not one of the hosts, so nothing else waits behind it.
    looks: Arc<SlowQueue>,
    apps: Arc<SlowQueue>,
    loader: Arc<Loader>,
    /// It asks Git servers as well, so it holds up no inventory.
    shared: Arc<Loader<Question>>,
    cancellation: Option<JoinHandle<()>>,
    operation_events: Arc<Mutex<HashMap<String, Heard>>>,
    probe: Probe,
}

impl Worker {
    pub fn start(root: PathBuf, probe: Probe) -> (Self, Receiver<Update>) {
        let (updates, receiver) = async_channel::bounded(8);
        let events = Arc::new(Mutex::new(Invalidations::default()));
        let event_map = events.clone();
        let notifications = updates.clone();
        let operation_events = Arc::new(Mutex::new(HashMap::<String, Heard>::new()));
        let operations = operation_events.clone();
        let events_probe = probe.clone();
        let emit = Arc::new(move |event| {
            receive_event(&event_map, &operations, &events_probe, event);
            let _ = notifications.try_send(Update::Events);
        });
        let client = Client::new(root, emit);
        #[cfg(target_os = "linux")]
        {
            // The window takes every update until the client has shut down, so this never stays
            // blocked. An event that nobody takes answers that nobody does.
            let questions = updates.clone();
            let ask = move |event| {
                let _ = questions.send_blocking(Update::Password(event));
            };
            client.ask_passwords(askpass::find(), Arc::new(ask));
        }
        let pending = Arc::new((Mutex::new(Pending::default()), Condvar::new()));
        let requests = pending.clone();
        let native = client.clone();
        let replies = updates.clone();
        let invalidations = events.clone();
        let slow = Arc::new(SlowQueue::default());
        let pages = Arc::new(SlowQueue::default());
        let parts = pages.clone();
        let thread = thread::spawn(move || {
            let mut document = native.desktop_document();
            let state = document
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|bytes| AppState::decode(bytes));
            if let Err(error) = &state {
                document = Err(error.clone());
            }
            let connections = native.connections();
            let selection = native.navigation_selection();
            let preference_error = connections
                .as_ref()
                .err()
                .cloned()
                .or_else(|| selection.as_ref().err().cloned());
            let connections = connections.unwrap_or_default();
            let selection = selection.unwrap_or(None);
            let local = native.fleet(None);
            invalidations
                .lock()
                .unwrap()
                .finished(&None, local.as_ref().err());
            let remote = selection
                .as_ref()
                .and_then(|selection| selection.connection_id.as_ref())
                .filter(|id| connections.iter().any(|connection| &connection.id == *id))
                .map(|id| {
                    let connection = Some(id.clone());
                    let result = native.fleet(connection.clone());
                    invalidations
                        .lock()
                        .unwrap()
                        .finished(&connection, result.as_ref().err());
                    (connection, result)
                });
            if replies
                .send_blocking(Update::Initialized {
                    connections,
                    selection: selection.map(Box::new),
                    local: Box::new(local),
                    remote: remote.map(Box::new),
                    preference_error,
                    state,
                })
                .is_err()
            {
                return document;
            }
            let mut review_token = ReviewedToken::default();
            loop {
                let (read, save, trust, cancellation, details, state, owner) = {
                    let (lock, wake) = &*requests;
                    let mut pending = lock.lock().unwrap();
                    while !pending.stopped
                        && pending.read.is_none()
                        && pending.save.is_none()
                        && pending.trust.is_none()
                        && pending.cancellation.is_none()
                        && pending.details.is_none()
                        && pending.state.is_none()
                        && pending.owner.is_none()
                    {
                        pending = wake.wait(pending).unwrap();
                    }
                    if pending.stopped {
                        let owner = pending.owner.take();
                        if let Some((revision, mut state)) = pending.state.take() {
                            if let Some(OwnerCommand::Execute { plan, .. }) = &owner {
                                state.not_submitted(&plan.operation_id, &NotSubmitted(closed()));
                            }
                            if let Some(OwnerCommand::Intend { operation_id, .. }) = &owner {
                                state.not_submitted(operation_id, &NotSubmitted(closed()));
                            }
                            drop(pending);
                            let result = save_state(&native, &mut document, &state);
                            let _ = replies.send_blocking(Update::StateSaved { revision, result });
                        }
                        break;
                    }
                    (
                        pending.read.take().map(|read| (read, pending.request)),
                        pending.save.take(),
                        pending.trust.take(),
                        pending.cancellation.take(),
                        pending.details.take(),
                        pending.state.take(),
                        pending.owner.take(),
                    )
                };
                if let Some((revision, state)) = state {
                    let result = save_state(&native, &mut document, &state);
                    if replies
                        .send_blocking(Update::StateSaved { revision, result })
                        .is_err()
                    {
                        break;
                    }
                }
                if let Some(owner) = owner {
                    let update = match owner {
                        OwnerCommand::Intend {
                            request,
                            operation_id,
                            state,
                        } => {
                            let saved = save_state(&native, &mut document, &state);
                            if let Err(error) = &saved {
                                let _ = replies.send_blocking(Update::StateSaved {
                                    revision: 0,
                                    result: Err(error.clone()),
                                });
                            } else if requests.0.lock().unwrap().stopped {
                                // The window closes and sends nothing any more.
                                let mut state = state;
                                state.not_submitted(&operation_id, &NotSubmitted(closed()));
                                let _ = save_state(&native, &mut document, &state);
                            }
                            Update::Executed {
                                request,
                                result: saved.map(|()| operation_id).map_err(NotSubmitted),
                            }
                        }
                        OwnerCommand::Execute {
                            request,
                            plan,
                            state,
                        } => {
                            let saved = save_state(&native, &mut document, &state);
                            if let Err(error) = &saved {
                                let _ = replies.send_blocking(Update::StateSaved {
                                    revision: 0,
                                    result: Err(error.clone()),
                                });
                            }
                            let result = saved.map_err(NotSubmitted).and_then(|()| {
                                native
                                    .execute_with_submission(&plan.plan_id, &plan.digest, true)
                                    .map(|started| started.operation_id().to_owned())
                                    .map_err(|error| NotSubmitted(error.into_error()))
                            });
                            if let Err(proof) = &result {
                                // The window no longer applies replies once it is closing.
                                if requests.0.lock().unwrap().stopped {
                                    let mut state = state;
                                    state.not_submitted(&plan.operation_id, proof);
                                    let _ = save_state(&native, &mut document, &state);
                                }
                            }
                            if result
                                .as_ref()
                                .is_err_and(|proof| !retryable_not_submitted(&proof.0))
                            {
                                let _ = native.discard(&plan.plan_id);
                            }
                            Update::Executed { request, result }
                        }
                        OwnerCommand::Discard { request, plan_id } => Update::Discarded {
                            request,
                            result: native.discard(&plan_id),
                        },
                        OwnerCommand::Cancel {
                            request,
                            operation_id,
                        } => Update::OperationCancelled {
                            request,
                            result: native.cancel(&operation_id),
                        },
                        OwnerCommand::Launch {
                            generation,
                            scope,
                            project,
                            kind,
                            copy,
                        } => {
                            let result = if copy {
                                native.shell_command(
                                    scope.connection.clone(),
                                    scope.yard.clone(),
                                    project,
                                )
                            } else {
                                native.launch(
                                    scope.connection.clone(),
                                    scope.yard.clone(),
                                    project,
                                    kind,
                                )
                            };
                            Update::Launched {
                                generation,
                                scope,
                                copy,
                                result: result.map(|launch| launch.command().to_owned()),
                            }
                        }
                    };
                    if replies.send_blocking(update).is_err() {
                        break;
                    }
                }
                if let Some(id) = cancellation {
                    if let Some(token) = review_token.take_for(id) {
                        let _ = native.cancel_assessment(&token);
                    }
                    if replies.send_blocking(Update::Cancelled { id }).is_err() {
                        break;
                    }
                }
                if let Some(trust) = trust {
                    let update = match trust {
                        TrustCommand::AssessRemoval { connection } => {
                            let result = native.assess_removal(&connection);
                            Update::RemovalAssessed { connection, result }
                        }
                        TrustCommand::Remove {
                            token,
                            confirmed: false,
                            ..
                        } => {
                            let _ = native.cancel_assessment(&token);
                            Update::RemovalDeclined
                        }
                        TrustCommand::Remove {
                            connection, token, ..
                        } => {
                            let result = native.remove(&token, true);
                            Update::Removed { connection, result }
                        }
                        TrustCommand::Assess {
                            id,
                            destination,
                            repair,
                            attempt,
                        } => {
                            if let Some(token) = review_token.replace(id, None) {
                                let _ = native.cancel_assessment(&token);
                            }
                            let result = if attempt.is_cancelled() {
                                Err(cancelled())
                            } else {
                                native.assess(&destination, repair.as_deref())
                            };
                            let result = if attempt.is_cancelled() {
                                if let Ok(review) = &result {
                                    let _ = native.cancel_assessment(review.id());
                                }
                                Err(cancelled())
                            } else {
                                result
                            };
                            review_token.replace(
                                id,
                                result.as_ref().ok().map(|review| review.id().to_owned()),
                            );
                            Update::Reviewed { id, result }
                        }
                        TrustCommand::Connect {
                            id,
                            review,
                            attempt,
                        } => {
                            let result = if review_token.consume_review(id, review.id()) {
                                native.connect_attempt(
                                    review.id(),
                                    true,
                                    review.fingerprint(),
                                    &attempt,
                                )
                            } else {
                                Err(NativeError::new(
                                    "stale_assessment",
                                    "This review of a connection is over. Start again.",
                                ))
                            };
                            let result = if result.is_err() && attempt.is_cancelled() {
                                Err(cancelled())
                            } else {
                                result
                            };
                            Update::Connected { id, result }
                        }
                    };
                    if replies.send_blocking(update).is_err() {
                        break;
                    }
                }
                let closed = read.as_ref().and_then(|((_, connection, _, explicit), _)| {
                    let events = invalidations.lock().unwrap();
                    events.closed(connection, *explicit).cloned()
                });
                if let Some(((generation, connection, yard, explicit), request)) = read {
                    let invalidation = invalidations.lock().unwrap().started(&connection);
                    // The window waits for an end of what was admitted, also if it is not read.
                    let refused = closed.is_some();
                    let result = closed.map_or(Ok(()), Err).and_then(|()| {
                        native
                            .retain_read_scope(connection.clone(), yard)
                            .and_then(|()| {
                                if explicit {
                                    native.refresh(connection.clone())
                                } else {
                                    native.fleet(connection.clone())
                                }
                            })
                    });
                    if !refused {
                        let mut events = invalidations.lock().unwrap();
                        events.finished(&connection, result.as_ref().err());
                    }
                    if replies
                        .send_blocking(Update::Fleet {
                            generation,
                            connection,
                            request: explicit.then_some(request),
                            invalidation,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                if let Some((basis, mark)) = details {
                    let Scope { connection, yard } = basis.scope().clone();
                    // The read says it as well if this could not be done.
                    let _ = native.retain_read_scope(connection, yard);
                    let (native, invalidations) = (native.clone(), invalidations.clone());
                    let read = move |basis: Basis, replies: &Sender<Update>| {
                        let result = read_page(&native, &basis);
                        let mut events = invalidations.lock().unwrap();
                        let connection = &basis.scope().connection;
                        events.page_finished(connection, mark, result.as_ref().err());
                        drop(events);
                        let _ = replies.send_blocking(Update::Details { basis, result });
                    };
                    parts.ask(basis, read, &replies);
                }
                if let Some(selection) = save {
                    let result = native.save_navigation_selection(&selection);
                    if replies
                        .send_blocking(Update::Saved { selection, result })
                        .is_err()
                    {
                        break;
                    }
                }
            }
            if let Some((_, token)) = review_token.0 {
                let _ = native.cancel_assessment(&token);
            }
            document
        });
        (
            Self {
                pending,
                events,
                client,
                updates,
                thread: Some(thread),
                pages,
                slow,
                looks: Arc::default(),
                apps: Arc::default(),
                loader: Arc::default(),
                shared: Arc::default(),
                cancellation: None,
                operation_events,
                probe,
            },
            receiver,
        )
    }

    pub fn assess(
        &self,
        id: u64,
        destination: String,
        repair: Option<String>,
        attempt: Arc<ConnectionAttempt>,
    ) {
        self.trust(TrustCommand::Assess {
            id,
            destination,
            repair,
            attempt,
        });
    }

    pub fn connect(&self, id: u64, review: Assessment, attempt: Arc<ConnectionAttempt>) {
        self.trust(TrustCommand::Connect {
            id,
            review,
            attempt,
        });
    }

    pub fn assess_removal(&self, connection: String) {
        self.trust(TrustCommand::AssessRemoval { connection });
    }

    pub fn remove(&self, connection: String, token: String, confirmed: bool) {
        self.trust(TrustCommand::Remove {
            connection,
            token,
            confirmed,
        });
    }

    pub fn cancel(&mut self, id: u64, attempt: Arc<ConnectionAttempt>) {
        // At most one cancellation can be live: GTK keeps the flow busy until
        // its Cancelled reply. Reaping never runs on the GTK thread.
        // The previous thread has already queued its final reply before GTK
        // can start another flow. Drop its handle without a main-thread wait.
        self.cancellation.take();
        let pending = self.pending.clone();
        self.cancellation = Some(thread::spawn(move || {
            attempt.cancel();
            let (lock, wake) = &*pending;
            let mut pending = lock.lock().unwrap();
            if !pending.stopped {
                pending.queue_cancel(id);
                wake.notify_one();
            }
        }));
    }

    fn trust(&self, command: TrustCommand) {
        let (lock, wake) = &*self.pending;
        let mut pending = lock.lock().unwrap();
        if !pending.stopped {
            pending.trust = Some(command);
            wake.notify_one();
        }
    }

    pub fn read(
        &self,
        generation: u64,
        connection: Option<String>,
        yard: Option<String>,
        explicit: bool,
    ) -> bool {
        let request = explicit.then(|| self.probe.read_started(&connection));
        let admitted = {
            let mut events = self.events.lock().unwrap();
            let admitted = events.permits_read(&connection, explicit);
            if admitted {
                events.asks(&connection);
            }
            admitted
        };
        if !admitted {
            self.probe.read_discarded(&connection, request);
            return false;
        }
        let (lock, wake) = &*self.pending;
        let mut pending = lock.lock().unwrap();
        if !pending.stopped {
            pending.read(generation, connection, yard, explicit);
            pending.request = request.unwrap_or(pending.request);
            wake.notify_one();
            return true;
        }
        self.probe.read_discarded(&connection, request);
        false
    }

    /// Reads hosts that are not open. Each one is answered by `Update::Loaded`, except where only
    /// an open connection may be used and there is none.
    pub fn load(&self, loads: Vec<Load>) {
        let (native, events) = (self.client.clone(), self.events.clone());
        let read = move |wanted: &Load| load(&*native, &events, wanted);
        let native = self.client.clone();
        let needs = move |wanted: &Load| needs_agent(&native, wanted);
        self.loader.ask(loads, read, needs, &self.updates);
    }

    /// Reads hosts for the shared settings. Each one is answered by `Update::Shared`.
    pub fn shared(&self, questions: Vec<Question>) {
        let native = self.client.clone();
        let read = move |asked: &Question| {
            let result = native.shared_host(asked.host.0.clone(), asked.ask);
            Some(Update::Shared {
                host: asked.host.clone(),
                number: asked.number,
                result: result.map(Box::new),
            })
        };
        let native = self.client.clone();
        let needs =
            move |asked: &Question| asked.host.0.is_some() && !native.has_session(&asked.host.0);
        self.shared.ask(questions, read, needs, &self.updates);
    }

    /// Asks only for the slow parts of a page again.
    pub fn slow_parts(&self, basis: Basis) {
        read_slowly(&self.slow, &self.client, basis, &self.updates);
    }
    /// Asks the Git server for the history of the settings of a host.
    pub fn look_at_repository(&self, basis: Basis) {
        let native = self.client.clone();
        let read = move |basis, replies: &Sender<Update>| {
            let _ = replies.send_blocking(look(&native, basis));
        };
        self.looks.ask(basis, read, &self.updates);
    }
    pub fn detect_apps(&self) {
        let replies = self.updates.clone();
        thread::spawn(move || {
            let _ = replies.send_blocking(Update::Installed(
                veranda_lib::installed::Installed::detect(),
            ));
        });
    }
    pub fn verify_apps(&self, request: u64, scope: Scope) {
        let (native, replies) = (self.client.clone(), self.updates.clone());
        thread::spawn(move || {
            if let Some(yard) = scope.yard {
                let apps = native.apps(scope.connection, yard);
                let _ = replies.send_blocking(Update::AppResult(request, Box::new(apps)));
            }
        });
    }
    pub fn apps(&self, basis: Basis, serial: u64) {
        let native = self.client.clone();
        self.apps.ask(
            basis,
            move |basis, replies| {
                let scope = basis.scope();
                if let Some(yard) = scope.yard.clone() {
                    let answer = native.apps(scope.connection.clone(), yard);
                    let _ = replies.send_blocking(Update::Apps(basis, serial, Box::new(answer)));
                }
            },
            &self.updates,
        );
    }
    pub fn details(&self, basis: Basis) {
        let mark = self.events.lock().unwrap().asks(&basis.scope().connection);
        let (lock, wake) = &*self.pending;
        let mut pending = lock.lock().unwrap();
        if !pending.stopped {
            pending.details = Some((basis, mark));
            wake.notify_one();
        }
    }
    pub fn save_state(&self, revision: u64, state: AppState) {
        let (lock, wake) = &*self.pending;
        let mut pending = lock.lock().unwrap();
        if !pending.stopped {
            pending.state = Some((revision, state));
            wake.notify_one();
        }
    }
    /// Asks for a plan on a thread of its own: that can take most of a minute, and what is read
    /// meanwhile does not wait for it. The thread ends with the plan, its cancellation or the
    /// shutdown of the client.
    pub fn plan(&self, ask: PlanRequest, cancel: Arc<Planning>) -> bool {
        if self.pending.0.lock().unwrap().stopped {
            return false;
        }
        let (native, replies) = (self.client.clone(), self.updates.clone());
        thread::spawn(move || {
            let request = ask.request;
            let result = match &ask.pairing {
                Some(pairing) => {
                    let Scope { connection, yard } = ask.scope;
                    let yard = yard.unwrap_or_default();
                    native
                        .plan_pairing(connection, yard, pairing, &cancel.stream)
                        .map(|made| {
                            let target = Box::new(made.target);
                            let _ = replies.send_blocking(Update::Linkable { request, target });
                            Planned::Stream(made.plan)
                        })
                }
                None => plan(&native, ask, &cancel),
            };
            // Nobody listens any more once the window is closed.
            let _ = replies.send_blocking(Update::Planned { request, result });
        });
        true
    }
    /// Reads the host once more after the operation of this request, on a thread of its own and
    /// whatever page is open. It always answers: see `Client::verify`.
    pub fn verify(&self, request: u64, connection: Option<String>, release: bool) {
        let (native, replies) = (self.client.clone(), self.updates.clone());
        thread::spawn(move || {
            let result = native.verify(connection, release).map(Box::new);
            let _ = replies.send_blocking(Update::Verified { request, result });
        });
    }
    pub fn owner(&self, command: OwnerCommand) -> bool {
        let (lock, wake) = &*self.pending;
        let mut pending = lock.lock().unwrap();
        if pending.stopped || pending.owner.is_some() {
            return false;
        }
        pending.owner = Some(command);
        wake.notify_one();
        true
    }
    /// The operations that said something since the last call. What they left to do is given to `keep`
    /// before that.
    pub fn take_operations(&self, keep: impl FnOnce(Vec<Remainder>)) -> Vec<Heard> {
        take_operations(&self.events, &self.operation_events, keep)
    }
    pub fn save(&self, selection: NavigationSelection) {
        let (lock, wake) = &*self.pending;
        let mut pending = lock.lock().unwrap();
        if !pending.stopped {
            pending.save = Some(selection);
            wake.notify_one();
        }
    }

    pub fn take_events(&self) -> Vec<(Option<String>, bool)> {
        self.events
            .lock()
            .map(|mut events| events.take())
            .unwrap_or_default()
    }

    /// The latest automatic reconnect state of each owner that changed.
    pub fn take_links(&self) -> Vec<(Option<String>, Link)> {
        self.events
            .lock()
            .map(|mut events| events.links.drain().collect())
            .unwrap_or_default()
    }

    /// What stands in the way of asking for the administrator password of this computer now.
    pub fn password_obstacle(&self) -> Obstacle {
        #[cfg(target_os = "linux")]
        return Obstacle::new(self.client.password_problem());
        #[cfg(not(target_os = "linux"))]
        Obstacle::default()
    }
    /// Sends the plan of a stream. If it takes a password, it is sent with the answer to the reply
    /// that comes back; dropping that leaves the server as it is. Its outcome comes as the one of
    /// any other operation. The intent was saved before.
    pub fn send(&self, plan: Box<protected::Plan>) -> Option<Reply> {
        let id = plan.review().operation_id.clone();
        let ended = self.ended(&id);
        let updates = self.updates.clone();
        let lost = move || {
            let _ = updates.send_blocking(Update::StreamLost(id));
        };
        let asked = ended.clone();
        let answered = move |end: Option<Told>| {
            // Without an answer the window has said already what happened.
            if let Some(end) = end {
                asked(end);
            }
        };
        match askpass::for_stream(&self.client, plan, lost, answered) {
            Ok(reply) => Some(reply),
            Err(plan) => {
                self.client.confirm(plan, None, ended);
                None
            }
        }
    }

    /// Tells the window the end of a stream.
    fn ended(&self, id: &str) -> impl FnOnce(Told) + Clone + Send + 'static {
        let (operations, updates) = (self.operation_events.clone(), self.updates.clone());
        let (events, probe) = (self.events.clone(), self.probe.clone());
        let id = id.to_owned();
        move |end| {
            let heard = stream_event(&id, end);
            receive_event(&events, &operations, &probe, heard);
            let _ = updates.try_send(Update::Events);
        }
    }
    /// Sends the plan of a pairing link. Orca of this computer has to answer first, or no link is
    /// asked for. The link goes straight to where it is wanted, and the operation ends without it.
    pub fn pair(&self, plan: Box<protected::Plan>, target: orca::Target, to: To, sent: Arc<Sent>) {
        let id = plan.review().operation_id.clone();
        let (native, updates, ended) = (self.client.clone(), self.updates.clone(), self.ended(&id));
        thread::spawn(move || {
            let ready = match to {
                To::Clipboard => None,
                To::Orca(name) => {
                    let missing =
                        || NativeError::new("orca_missing", "Orca was not found on this computer.");
                    let ready = Orca::find()
                        .and_then(|orca| target.ready(orca.ok_or_else(missing)?, &name));
                    match ready {
                        Ok(ready) => Some(ready),
                        Err(error) => {
                            drop(plan);
                            let _ = updates.send_blocking(Update::NotLinked { id, error });
                            return;
                        }
                    }
                }
            };
            if !sent.now() {
                return;
            }
            native.confirm(plan, None, move |Told { outcome, event }| {
                let link = match outcome {
                    Outcome::Done(link) => link,
                    outcome => return ended(Told { outcome, event }),
                };
                ended(Told {
                    outcome: Outcome::Done(None),
                    event,
                });
                // Nobody listens any more once the window is closed.
                let _ = match (ready, link) {
                    (Some(ready), link) => updates.send_blocking(Update::Paired {
                        id,
                        paired: Box::new(ready.take(Outcome::Done(link))),
                    }),
                    (None, Some(link)) => updates.send_blocking(Update::PairingLink(link)),
                    (None, None) => Ok(()),
                };
            });
        });
    }
    /// Does one thing on this computer, on a thread of its own.
    pub fn link(&self, serial: u64, target: Target, job: Job) {
        let (native, replies) = (self.client.clone(), self.updates.clone());
        thread::spawn(move || {
            let answer = Box::new(linking::run(&native, &target, job));
            let _ = replies.send_blocking(Update::Linked { serial, answer });
        });
    }

    /// Whether an owner still runs an operation, even one no longer shown here.
    pub fn executing(&self) -> bool {
        self.client.executing()
    }

    pub fn read_is_current(&self, connection: &Option<String>, invalidation: u64) -> bool {
        self.events.lock().unwrap().version(connection) == invalidation
    }

    /// Interrupt native I/O and reap tracked engine/SSH children off the GTK
    /// thread. A running operation is cancelled and its outcome saved. Closed is
    /// emitted only after shutdown, the worker join and that save.
    pub fn close(&mut self) {
        let Some(worker) = self.thread.take() else {
            return;
        };
        let (lock, wake) = &*self.pending;
        let final_selection = {
            let mut pending = lock.lock().unwrap();
            pending.stopped = true;
            pending.save.take()
        };
        wake.notify_one();
        let native = self.client.clone();
        let replies = self.updates.clone();
        let cancellation = self.cancellation.take();
        let operations = self.operation_events.clone();
        let events = self.events.clone();
        // Their threads end with the shutdown of the client, and nobody has to wait for them.
        self.loader.stop();
        self.shared.stop();
        self.pages.stop();
        self.slow.stop();
        self.looks.stop();
        self.apps.stop();
        thread::spawn(move || {
            native.shutdown();
            if let Some(cancellation) = cancellation {
                let _ = cancellation.join();
            }
            if let (Ok(document), Ok(mut operations)) = (worker.join(), operations.lock()) {
                let left = events
                    .lock()
                    .map(|mut events| std::mem::take(&mut events.left));
                let ended = std::mem::take(&mut *operations);
                let _ = save_outcomes(&native, document, ended, &left.unwrap_or_default());
            }
            if let Some(selection) = final_selection {
                let result = native.save_navigation_selection(&selection);
                let _ = replies.send_blocking(Update::Saved { selection, result });
            }
            let _ = replies.send_blocking(Update::Closed);
        });
    }
}

fn plan(native: &Arc<Client>, ask: PlanRequest, cancel: &Planning) -> Result<Planned, NativeError> {
    let PlanRequest {
        scope: Scope { connection, yard },
        command,
        arguments,
        chosen,
        enter,
        ..
    } = ask;
    if enter {
        let request = protected::Request {
            kind: protected::Kind::RootPassword,
            connection,
            yard,
            command,
            arguments,
            chosen,
        };
        let plan = native.plan_protected(request, &cancel.stream)?;
        return Ok(Planned::Stream(Box::new(plan)));
    }
    let both = (&cancel.session, &cancel.stream);
    native.plan_authorized(connection, yard, (command, arguments, chosen), both)
}

/// The end of a stream in the form of the event that ends an operation of a session.
fn stream_event(id: &str, end: Told) -> Heard {
    let unchanged = matches!(end.outcome, Outcome::Unchanged(_));
    let (state, error) = match end.outcome {
        Outcome::Done(_) => ("completed", None),
        Outcome::Unchanged(error) if error.code == "cancelled" => ("cancelled", Some(error)),
        Outcome::Unchanged(error) => ("failed", Some(error)),
        Outcome::Unknown(error) => ("unknown", Some(error)),
    };
    // Without one nothing was sent, and nobody answered.
    let event = end.event.unwrap_or(VerandaEvent {
        connection_id: None,
        yard: None,
        operation_id: None,
        state: String::new(),
        message: None,
        error: None,
        follow_ups: vec![],
        answer: None,
        snapshot: None,
    });
    let event = VerandaEvent {
        operation_id: Some(id.into()),
        state: state.into(),
        error,
        ..event
    };
    Heard { event, unchanged }
}

fn closed() -> NativeError {
    NativeError::new(
        "native_unavailable",
        "Veranda closed before it submitted the operation.",
    )
}

fn cancelled() -> NativeError {
    NativeError::new(
        "cancelled",
        "The connection was cancelled. No server was added.",
    )
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(id: &str, open: bool) -> Load {
        Load {
            connection: Some(id.into()),
            visit: 0,
            open,
        }
    }
    fn answer(load: &Load, code: &str) -> Option<Update> {
        Some(Update::Loaded {
            load: load.clone(),
            session: false,
            current: true,
            result: Err(NativeError::new(code, "")),
        })
    }
    fn next(updates: &Receiver<Update>) -> (String, String) {
        match updates.recv_blocking().unwrap() {
            Update::Loaded {
                load,
                result: Err(error),
                ..
            } => (load.connection.unwrap(), error.code),
            _ => panic!("another update"),
        }
    }
    /// Every thread of the loader has ended.
    fn idle(loader: &Loader) {
        while loader.0.lock().unwrap().threads > 0 {
            thread::yield_now();
        }
    }

    #[test]
    fn hosts_are_read_a_few_at_a_time_and_the_threads_end() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (replies, updates) = async_channel::unbounded();
        let loader = Arc::new(Loader::default());
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (counted, highest) = (now.clone(), most.clone());
        let read = move |load: &Load| {
            highest.fetch_max(counted.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            thread::sleep(std::time::Duration::from_millis(10));
            counted.fetch_sub(1, Ordering::SeqCst);
            answer(load, "ssh_timeout")
        };
        let hosts = (0..12).map(|id| wanted(&id.to_string(), true)).collect();
        loader.ask(hosts, read, |_| true, &replies);
        let read: HashSet<_> = (0..12).map(|_| next(&updates).0).collect();
        assert_eq!(read.len(), 12);
        assert_eq!(most.load(Ordering::SeqCst), LOAD_LIMIT);
        idle(&loader);
        assert!(updates.is_empty(), "a failed host is not tried again");
    }

    #[test]
    fn without_an_agent_the_rest_is_answered_without_an_attempt() {
        let (replies, updates) = async_channel::unbounded();
        let loader = Arc::new(Loader::default());
        let tried = Arc::new(Mutex::new(vec![]));
        let tries = tried.clone();
        let read = move |load: &Load| {
            tries.lock().unwrap().push(load.connection.clone());
            thread::sleep(std::time::Duration::from_millis(20));
            let open = load.connection.as_deref() == Some("open");
            answer(
                load,
                if open {
                    "read"
                } else {
                    "ssh_agent_unavailable"
                },
            )
        };
        // The last one has a session already.
        let hosts = (0..12).map(|id| wanted(&id.to_string(), true));
        let hosts = hosts.chain([wanted("open", true)]).collect();
        // The window adds hosts under this lock, and this question can take a while.
        let asked = loader.clone();
        let locked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let found = locked.clone();
        let needs = move |load: &Load| {
            let mut free = (0..200).map(|_| {
                thread::sleep(std::time::Duration::from_millis(1));
                asked.0.try_lock().is_ok()
            });
            if !free.any(|free| free) {
                found.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            load.connection.as_deref() != Some("open")
        };
        loader.ask(hosts, read, needs, &replies);
        for _ in 0..13 {
            let (host, code) = next(&updates);
            let read = host == "open";
            assert_eq!(code == "read", read, "{host}: {code}");
        }
        idle(&loader);
        assert!(updates.is_empty());
        assert!(!locked.load(std::sync::atomic::Ordering::SeqCst));
        // On a busy machine the first answer can come before every place was taken.
        let tried = tried.lock().unwrap();
        assert!((2..=LOAD_LIMIT + 1).contains(&tried.len()), "{tried:?}");
    }

    #[test]
    fn a_slow_answer_of_an_object_that_was_left_holds_up_no_other() {
        use crate::model::{tests::fleet, Model};
        let mut read = fleet(None);
        for index in 0..6 {
            let mut yard = read.owner.yards[0].clone();
            (yard.name, yard.id) = (format!("yard-{index}"), None);
            read.owner.yards.push(yard);
        }
        let mut model = Model::new(vec![]);
        model.update(&None, Ok(read));
        model.initialize(None);
        let mut open = |yard: &str| {
            model.select(None, Some(yard.into()));
            model.basis().unwrap()
        };
        let queue = Arc::new(SlowQueue::default());
        let (replies, updates) = async_channel::unbounded();
        let (free, held) = async_channel::unbounded::<()>();
        let quick = |basis: Basis, replies: &Sender<Update>| {
            let history = Part::Failed(cancelled());
            let _ = replies.send_blocking(Update::Looked { basis, history });
        };
        let slow = move |basis: Basis, replies: &Sender<Update>| {
            held.recv_blocking().unwrap();
            quick(basis, replies);
        };
        let answered = || match updates.recv_blocking().unwrap() {
            Update::Looked { basis, .. } => basis.scope().yard.clone().unwrap(),
            _ => panic!("another update"),
        };
        queue.ask(open("yard-0"), slow.clone(), &replies);
        queue.ask(open("yard-1"), quick, &replies);
        assert_eq!(answered(), "yard-1");
        // The same object is asked again only after its answer.
        queue.ask(open("yard-0"), quick, &replies);
        // An answer comes just before its place is free again.
        while queue.0.lock().unwrap().reading.len() > 1 {
            thread::yield_now();
        }
        // Not more than a few wait at a time, and of what is wanted then only the last counts.
        for yard in ["yard-2", "yard-3", "yard-4"] {
            queue.ask(open(yard), slow.clone(), &replies);
        }
        queue.ask(open("yard-1"), quick, &replies);
        queue.ask(open("yard-5"), quick, &replies);
        assert_eq!(queue.0.lock().unwrap().reading.len(), SLOW_LIMIT);
        assert!(updates.is_empty());
        for _ in 0..5 {
            free.send_blocking(()).unwrap();
        }
        let mut read: Vec<_> = (0..5).map(|_| answered()).collect();
        read.sort_unstable();
        assert_eq!(read, ["yard-0", "yard-2", "yard-3", "yard-4", "yard-5"]);
        while !queue.0.lock().unwrap().reading.is_empty() {
            thread::yield_now();
        }
        assert!(updates.is_empty());
        queue.stop();
        queue.ask(open("yard-1"), quick, &replies);
        assert!(queue.0.lock().unwrap().reading.is_empty());
    }

    /// A client that closes a session, under its own lock, exactly while it is asked for one.
    struct Closing {
        sessions: Arc<Mutex<()>>,
        asked: Sender<()>,
    }
    impl Peek for Closing {
        fn peek(
            &self,
            _: Option<String>,
            _: bool,
        ) -> Result<Option<LocalFleetSnapshot>, NativeError> {
            Err(NativeError::new("disconnected", ""))
        }
        fn has_session(&self, _: &Option<String>) -> bool {
            self.asked.send_blocking(()).unwrap();
            drop(self.sessions.lock().unwrap());
            false
        }
    }
    #[test]
    fn a_read_never_waits_for_a_client_that_waits_for_its_events() {
        let sessions = Arc::new(Mutex::new(()));
        let events = Arc::new(Mutex::new(Invalidations::default()));
        let (asked, asks) = async_channel::unbounded();
        let (closing, closes) = async_channel::bounded(1);
        let (cache, received) = (sessions.clone(), events.clone());
        thread::spawn(move || {
            let _cache = cache.lock().unwrap();
            closing.send_blocking(()).unwrap();
            asks.recv_blocking().unwrap();
            // The reader of the closed session tells its end, and the client waits for that.
            received.lock().unwrap().hint(Some("a".into()), false);
        });
        closes.recv_blocking().unwrap();
        let (done, end) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let native = Closing { sessions, asked };
            let read = load(&native, &events, &wanted("a", true));
            let _ = done.send(read.is_some());
        });
        let update = end.recv_timeout(std::time::Duration::from_secs(10));
        assert!(update.expect("both wait for each other"));
    }

    #[test]
    fn a_dropped_session_is_told_without_a_new_read() {
        let hints = Mutex::new(Invalidations::default());
        let operations = Mutex::new(HashMap::new());
        let event = |yard: Option<&str>| VerandaEvent {
            connection_id: Some("a".into()),
            yard: yard.map(str::to_owned),
            operation_id: None,
            state: EVICTED.into(),
            message: None,
            error: None,
            follow_ups: vec![],
            answer: None,
            snapshot: None,
        };
        let connection = Some("a".into());
        let told = |event| {
            receive_event(&hints, &operations, &Probe::default(), event);
            let mut hints = hints.lock().unwrap();
            assert!(hints.take().is_empty() && hints.version(&connection) == 0);
            hints.links.get(&connection).cloned()
        };
        assert_eq!(told(event(Some("work"))), None);
        assert_eq!(told(event(None)), Some(Link::Dropped));
        // What was dropped during a read counts, and what was dropped before it does not.
        let mut hints = hints.lock().unwrap();
        hints.finished(&connection, None);
        assert!(!hints.links.is_empty());
        hints.started(&connection);
        assert!(hints.links.is_empty());
    }

    #[test]
    fn what_a_stream_left_to_do_arrives_with_its_end() {
        let events = Mutex::new(Invalidations::default());
        let operations = Mutex::new(HashMap::new());
        let at = Instant::now();
        let end = |outcome| {
            let event = VerandaEvent {
                connection_id: Some("a".into()),
                yard: Some("work".into()),
                operation_id: None,
                state: "unknown".into(),
                message: None,
                error: None,
                follow_ups: vec![FollowUp::RestartHost],
                answer: Some(veranda_lib::client::Answer {
                    host_id: "atlas".into(),
                    at,
                }),
                snapshot: None,
            };
            let event = Some(event);
            let heard = stream_event("operation-1", Told { outcome, event });
            receive_event(&events, &operations, &Probe::default(), heard);
        };
        // What was not started leaves nothing to do, whatever comes with its end.
        let refused = NativeError::new("root-authorization-failed", "Refused.");
        end(Outcome::Unchanged(refused));
        assert!(events.lock().unwrap().left.is_empty());
        assert!(
            operations
                .lock()
                .unwrap()
                .remove("operation-1")
                .unwrap()
                .unchanged
        );
        end(Outcome::Done(None));
        let operations = operations.lock().unwrap();
        assert_eq!(operations["operation-1"].event.state, "completed");
        let events = events.lock().unwrap();
        let [left] = &events.left[..] else {
            panic!("the rest is lost");
        };
        assert_eq!((left.host.host.as_str(), left.ended), ("atlas", at));
        assert_eq!(left.host.connection.as_deref(), Some("a"));
        assert_eq!(
            (&left.host.yard, &left.follow_ups[..]),
            (&None, &[FollowUp::RestartHost][..])
        );
        // It is saved also when the window closes before it takes it.
        let mut state = AppState::default();
        state.keep(left, &Marks::default());
        assert_eq!(state.follow_ups.len(), 1);
    }

    /// An operation ends while the window keeps what others left to do.
    #[test]
    fn no_end_is_handed_out_before_what_it_left_to_do_is_kept() {
        let (events, operations) = Default::default();
        let end = |id: &str| {
            let event = VerandaEvent {
                connection_id: Some("a".into()),
                yard: None,
                operation_id: Some(id.into()),
                state: "completed".into(),
                message: None,
                error: None,
                follow_ups: vec![FollowUp::RestartHost],
                answer: Some(veranda_lib::client::Answer {
                    host_id: "atlas".into(),
                    at: Instant::now(),
                }),
                snapshot: None,
            };
            receive_event(&events, &operations, &Probe::default(), event);
        };
        let state = std::cell::RefCell::new(AppState::default());
        let ended = |between: &dyn Fn()| {
            let heard = take_operations(&events, &operations, |left| {
                for left in &left {
                    state.borrow_mut().keep(left, &Marks::default());
                }
                between();
            });
            let ids: Vec<_> = heard.into_iter().map(|it| it.event.operation_id).collect();
            (ids, state.borrow().follow_ups.len())
        };
        assert_eq!(ended(&|| end("one")), (vec![], 0), "it waits for its rest");
        assert_eq!(ended(&|| {}), (vec![Some("one".into())], 1));
        assert_eq!(ended(&|| {}), (vec![], 1), "and nothing comes twice");
    }

    #[test]
    fn a_host_waits_once_and_is_never_read_twice_at_a_time() {
        let mut loads = Loads::default();
        loads.ask(wanted("a", false));
        loads.ask(wanted("a", true));
        loads.ask(wanted("a", false));
        assert_eq!(loads.next(), Some(wanted("a", true)));
        // Something happens there during the read: once more, but afterwards.
        loads.ask(wanted("a", false));
        loads.ask(wanted("b", false));
        assert_eq!(loads.next(), Some(wanted("b", false)));
        assert_eq!(loads.next(), None);
        loads.reading.clear();
        assert_eq!(loads.next(), Some(wanted("a", false)));
        loads.ask(wanted("c", false));
        loads.stopped = true;
        assert_eq!(loads.next(), None);
    }

    #[test]
    fn authoritative_terminal_survives_progress_storm_and_late_hint() {
        let mut events = std::collections::HashMap::new();
        let event = |id: &str, state: &str| veranda_lib::client::VerandaEvent {
            connection_id: None,
            yard: None,
            operation_id: Some(id.into()),
            state: state.into(),
            message: None,
            error: None,
            follow_ups: vec![],
            answer: None,
            snapshot: None,
        };
        for index in 0..32 {
            let id = format!("operation-{index}");
            super::record_operation(&mut events, id.clone(), event(&id, "running").into());
        }
        super::record_operation(
            &mut events,
            "active".into(),
            event("active", "unknown").into(),
        );
        assert_eq!(events.len(), 32);
        super::record_operation(
            &mut events,
            "active".into(),
            event("active", "running").into(),
        );
        assert_eq!(events["active"].event.state, "unknown");
    }

    #[test]
    fn a_stream_tells_whether_something_was_started() {
        let error = |code: &str| NativeError::new(code, "Fixed text.");
        for (outcome, state, unchanged) in [
            (Outcome::Done(None), "completed", false),
            (Outcome::Unchanged(error("cancelled")), "cancelled", true),
            (Outcome::Unchanged(error("refused")), "failed", true),
            (Outcome::Unknown(error("refused")), "unknown", false),
        ] {
            let end = Told {
                outcome,
                event: None,
            };
            let heard = stream_event("operation-1", end);
            assert_eq!((&*heard.event.state, heard.unchanged), (state, unchanged));
        }
    }

    #[test]
    fn old_cancel_preserves_new_assessment_and_its_review() {
        let mut pending = Pending {
            trust: Some(TrustCommand::Assess {
                id: 2,
                destination: "user@example.test".into(),
                repair: None,
                attempt: Arc::new(ConnectionAttempt::default()),
            }),
            ..Pending::default()
        };
        // Old reaper finishes after the registration result allowed a new flow.
        pending.queue_cancel(1);
        assert!(
            matches!(
                pending.trust.as_ref(),
                Some(TrustCommand::Assess { id: 2, .. })
            ),
            "old cancellation overwrote a new assessment"
        );
        assert_eq!(pending.cancellation.take(), Some(1));
        let mut reviewed = ReviewedToken::default();
        reviewed.replace(2, Some("new-assessment".into()));
        assert!(
            reviewed.take_for(1).is_none(),
            "old cancellation consumed a new review"
        );
        assert_eq!(reviewed.take_for(2).as_deref(), Some("new-assessment"));
    }

    #[test]
    fn old_cancel_after_new_review_does_not_revoke_it() {
        let mut reviewed = ReviewedToken::default();
        reviewed.replace(2, Some("new-assessment".into()));
        assert!(
            reviewed.take_for(1).is_none(),
            "old cancellation consumed a new review"
        );
        assert_eq!(reviewed.take_for(2).as_deref(), Some("new-assessment"));
        assert!(reviewed.take_for(2).is_none());
    }

    #[test]
    fn superseded_connect_cannot_consume_a_newer_or_different_review() {
        let mut reviewed = ReviewedToken::default();
        reviewed.replace(2, Some("new-assessment".into()));
        assert!(!reviewed.consume_review(1, "old-assessment"));
        assert!(!reviewed.consume_review(2, "old-assessment"));
        assert!(reviewed.consume_review(2, "new-assessment"));
        assert!(!reviewed.consume_review(2, "new-assessment"));
    }

    #[test]
    fn failed_open_discards_automatic_retry_from_its_own_hints() {
        let mut hints = Invalidations::default();
        let mut pending = Pending::default();
        hints.hint(None, true); // Initial session snapshot during opening.
        hints.hint(None, false); // Same opening then loses transport.
        pending.read(0, None, None, false); // UI scheduled before receiving its error.
        hints.finished(&None, Some(&cancelled()));
        let (_, connection, _, explicit) = pending.read.take().unwrap();
        assert!(!hints.permits_read(&connection, explicit));
        assert!(hints.permits_read(&None, true)); // Explicit Refresh is allowed.
        assert_eq!(hints.take(), vec![(None, true)]);
        assert!(hints.take().is_empty()); // No idle notification/read feedback.
        hints.hint(None, false);
        assert!(!hints.permits_read(&None, false));
        hints.hint(None, true); // Recovery hint after failed read completion.
        assert!(hints.permits_read(&None, false));
        hints.finished(&None, None);
        let quiet = hints.version(&None);
        assert_eq!(quiet, hints.version(&None));
        hints.take();
        assert!(hints.take().is_empty());
        assert!(pending.read.is_none());
    }

    #[test]
    fn an_obsolete_page_says_nothing_about_its_host() {
        let error = cancelled();
        // A newer inventory, a newer page and a change of the host.
        let since: [fn(&mut Invalidations); 3] = [
            |hints| {
                hints.asks(&None);
                hints.finished(&None, None);
            },
            |hints| {
                hints.asks(&None);
            },
            |hints| hints.hint(None, false),
        ];
        for newer in since {
            let mut hints = Invalidations::default();
            let mark = hints.asks(&None);
            newer(&mut hints);
            hints.page_finished(&None, mark, Some(&error));
            assert!(hints.permits_read(&None, false));
            // Nor does it open what a failure closed since.
            hints.finished(&None, Some(&error));
            hints.page_finished(&None, mark, None);
            assert!(!hints.permits_read(&None, false));
        }
        let mut hints = Invalidations::default();
        let mark = hints.asks(&None);
        hints.asks(&Some("other".into()));
        hints.page_finished(&None, mark, Some(&error));
        assert!(!hints.permits_read(&None, false));
    }

    #[test]
    fn cached_details_stay_invalid_after_inventory_refresh_but_ignore_inactive_owner_hints() {
        let mut hints = Invalidations::default();
        let cached_details = hints.version(&None);
        hints.hint(Some("inactive".into()), true);
        assert_eq!(hints.version(&None), cached_details);
        hints.hint(None, true);
        assert_ne!(hints.version(&None), cached_details);
        hints.finished(&None, None); // Inventory became available; old details did not.
        hints.take();
        assert_ne!(hints.version(&None), cached_details);
        let refreshed_details = hints.version(&None);
        hints.hint(None, false);
        assert_ne!(hints.version(&None), refreshed_details);
    }

    #[test]
    fn coalesced_hints_preserve_explicit_refresh_and_new_selection() {
        let mut pending = Pending::default();
        pending.read(1, None, None, true);
        for _ in 0..100 {
            pending.read(1, None, None, false);
        }
        assert_eq!(pending.read, Some((1, None, None, true)));
        pending.read(2, Some("remote".into()), None, false);
        assert_eq!(pending.read, Some((2, Some("remote".into()), None, false)));
    }
    #[test]
    fn owner_events_invalidate_reads_and_operation_events_do_not() {
        let hints = Mutex::new(Invalidations::default());
        let operations = Mutex::new(HashMap::new());
        let event = |operation_id| VerandaEvent {
            connection_id: None,
            yard: Some("synthetic-yard".into()),
            operation_id,
            state: "running".into(),
            message: None,
            error: None,
            follow_ups: vec![],
            answer: None,
            snapshot: None,
        };
        let probe = Probe::default();
        receive_event(&hints, &operations, &probe, event(None));
        assert_eq!(hints.lock().unwrap().version(&None), 1);
        assert_eq!(hints.lock().unwrap().take(), vec![(None, false)]);
        let operation = event(Some("operation-synthetic".into()));
        receive_event(&hints, &operations, &probe, operation);
        assert_eq!(operations.lock().unwrap().len(), 1);
        assert_eq!(hints.lock().unwrap().version(&None), 1);
    }
}

#[cfg(all(test, unix))]
#[path = "worker_tests.rs"]
mod reopen_tests;
