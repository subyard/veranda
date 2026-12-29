//! The window's side: decides which helper is served and passes its question on.
//!
//! One thread waits on the socket. It wakes for a helper, a changed state, the end of an operation
//! or the limit of an open question, so nothing runs while no question is open.
use super::wire::{self, Question as Wire, Unread, ANSWERED, DECLINED, SESSION, SOCKET, WAIT};
use super::{Ask, Asks, Event, Problem, Question, Reply, MAX_ANSWER};
use crate::protected::Secret;
use crate::transport::{Operations, RpcClient, Running};
use std::collections::HashMap;
use std::fs::{self, DirBuilder};
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How often one question is asked after the last start of an operation in the session, as often
/// as the tool itself asks for a password. A new operation never finds the count used up.
const TRIES: u32 = 3;
/// How long a helper may take to say what it asks. It sends everything at once.
const OPENING: Duration = Duration::from_secs(10);
/// How long no helper is accepted after that failed, as without a free descriptor.
const PAUSE: Duration = Duration::from_secs(1);
/// The directory in the runtime directory, and the start of the name of one in the temporary one.
const FOLDER: &str = "subyard-veranda";
const NAME: &str = "askpass-";
const SUFFIX: &str = ".sock";

/// How local sessions ask for a password: the helper, who shows its questions and the socket.
pub(crate) struct Passwords {
    helper: Result<PathBuf, Problem>,
    ask: Ask,
    state: Mutex<State>,
}
enum State {
    /// Until the first local session.
    Unused,
    Open(Arc<Broker>, JoinHandle<()>),
    /// Without a socket, or after the end.
    Closed,
}

impl Passwords {
    pub(crate) fn new(helper: Result<PathBuf, Problem>, ask: Ask) -> Self {
        Self {
            helper,
            ask,
            state: Mutex::new(State::Unused),
        }
    }
    /// Why sessions cannot ask.
    pub(crate) fn problem(&self) -> Option<Problem> {
        match &self.helper {
            Err(problem) => Some(*problem),
            Ok(_) => match &*lock(&self.state) {
                State::Unused => None,
                State::Open(broker, _) => {
                    let other = lock(&broker.inner).other_version;
                    other.then_some(Problem::OtherVersion)
                }
                State::Closed => Some(Problem::NoSocket),
            },
        }
    }
    /// Tells a local session how to ask. No variable of an outer program stays: only Veranda
    /// asks for its sessions.
    pub(crate) fn prepare(&self, command: &mut Command) -> Option<Ticket> {
        for name in ["SUDO_ASKPASS", SOCKET, SESSION] {
            command.env_remove(name);
        }
        let helper = self.helper.as_ref().ok()?;
        let mut state = lock(&self.state);
        if matches!(*state, State::Unused) {
            let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
            let temporary = std::env::temp_dir();
            let ask = self.ask.clone();
            *state = match Broker::start(runtime.as_deref(), &temporary, wire::user(), WAIT, ask) {
                Ok((broker, thread)) => State::Open(broker, thread),
                Err(_) => State::Closed,
            };
        }
        let State::Open(broker, _) = &*state else {
            return None;
        };
        let token = random::<16>()?;
        command
            .env("SUDO_ASKPASS", helper)
            .env(SOCKET, &broker.place.socket)
            .env(SESSION, &token);
        Some(Ticket {
            broker: broker.clone(),
            token,
        })
    }
    /// Closes every dialog and opens no other. Sessions that end now cancel what they run.
    pub(crate) fn quiet(&self) {
        if let State::Open(broker, _) = &*lock(&self.state) {
            broker.quiet();
        }
    }
    /// Answers what is still open and removes the socket.
    pub(crate) fn stop(&self) {
        let state = std::mem::replace(&mut *lock(&self.state), State::Closed);
        if let State::Open(broker, thread) = state {
            broker.stop();
            let _ = thread.join();
        }
    }
}

/// The identity of one session process.
pub(crate) struct Ticket {
    broker: Arc<Broker>,
    token: String,
}
impl Ticket {
    /// Serves helpers of this session until it ends.
    pub(crate) fn serve(self, yard: Option<String>, session: &RpcClient) {
        let Self { broker, token } = self;
        broker.admit(token.clone(), yard, session.operations());
        session.on_end(move || broker.forget(&token));
    }
}

/// Where the socket is, removed at the end.
struct Place {
    socket: PathBuf,
    /// The directory, if this process made it only for itself.
    own: Option<PathBuf>,
}
impl Place {
    fn bind(runtime: Option<&Path>, temporary: &Path) -> io::Result<(Self, UnixListener)> {
        remove_abandoned(temporary);
        let shared = runtime.filter(|runtime| runtime.is_absolute());
        if let Some(directory) = shared.map(|runtime| runtime.join(FOLDER)) {
            // It usually exists; what counts is the check of what is there.
            let _ = DirBuilder::new().mode(0o700).create(&directory);
            if wire::private(&directory, wire::user()) {
                remove_stale(&directory);
                if let Ok((socket, listener)) = listen(&directory) {
                    return Ok((Self { socket, own: None }, listener));
                }
            }
        }
        let name = random::<4>().ok_or(ErrorKind::Other)?;
        let directory = temporary.join(format!("{FOLDER}-{}-{name}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&directory)?;
        let bound = if wire::private(&directory, wire::user()) {
            listen(&directory)
        } else {
            Err(ErrorKind::PermissionDenied.into())
        };
        let own = Some(directory.clone());
        match bound {
            Ok((socket, listener)) => Ok((Self { socket, own }, listener)),
            Err(error) => {
                let _ = fs::remove_dir(&directory);
                Err(error)
            }
        }
    }
}
impl Place {
    fn remove(&self) {
        let _ = fs::remove_file(&self.socket);
        if let Some(directory) = &self.own {
            let _ = fs::remove_dir(directory);
        }
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        self.remove();
    }
}

/// The names are short, because the whole path has a limit of about 100 bytes. The directory is
/// private, so they need not be secret.
fn listen(directory: &Path) -> io::Result<(PathBuf, UnixListener)> {
    let random = random::<4>().ok_or(ErrorKind::Other)?;
    let name = format!("{NAME}{}-{random}{SUFFIX}", std::process::id());
    let socket = directory.join(name);
    let listener = UnixListener::bind(&socket)?;
    listener.set_nonblocking(true)?;
    Ok((socket, listener))
}

/// Removes the sockets of killed windows. A living process keeps its socket even if it does
/// not listen yet.
fn remove_stale(directory: &Path) {
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let own = name
            .to_str()
            .and_then(|name| name.strip_prefix(NAME)?.strip_suffix(SUFFIX));
        // A process that this one cannot see, as in a container, still answers here.
        if own.is_some_and(gone)
            && UnixStream::connect(entry.path())
                .is_err_and(|error| error.kind() == ErrorKind::ConnectionRefused)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Removes the directories that killed windows made for themselves. One with a living socket is
/// not empty and stays.
fn remove_abandoned(temporary: &Path) {
    for entry in fs::read_dir(temporary).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let own = name
            .to_str()
            .and_then(|name| name.strip_prefix(FOLDER)?.strip_prefix('-'));
        if own.is_some_and(gone) && wire::private(&entry.path(), wire::user()) {
            remove_stale(&entry.path());
            let _ = fs::remove_dir(entry.path());
        }
    }
}

/// Whether the process that a name of the form PID-RANDOM starts with has ended.
fn gone(name: &str) -> bool {
    let process = name
        .split_once('-')
        .and_then(|(process, _)| process.parse::<i32>().ok())
        .filter(|process| *process > 0);
    process.is_some_and(|process| {
        // SAFETY: signal 0 only asks whether the process exists.
        let found = unsafe { libc::kill(process, 0) };
        found != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    })
}

pub(super) struct Broker {
    place: Place,
    /// Whose helpers are served.
    user: u32,
    wait: Duration,
    ask: Ask,
    wake: UnixStream,
    inner: Mutex<Inner>,
    /// Called on both sides of the look at the operations that decides about an answer.
    #[cfg(test)]
    pub(super) looks: Mutex<Option<Box<dyn FnMut() + Send>>>,
}

#[derive(Default)]
struct Inner {
    sessions: HashMap<String, Served>,
    waiting: Vec<Waiting>,
    /// Dialogs that ended without the user, which the thread reports.
    closed: Vec<u64>,
    last: u64,
    /// A helper of another version was here.
    other_version: bool,
    quiet: bool,
    stopped: bool,
}

/// A local session that is open.
struct Served {
    yard: Option<String>,
    operations: Operations,
    /// The last start of an operation, and what was asked since then.
    run: u64,
    asked: HashMap<String, Asked>,
}
#[derive(Default)]
struct Asked {
    /// Answers since the last start of an operation. A closed dialog is no try.
    times: u32,
    /// The operations that the last answered dialog named. While one runs, its answer was wrong.
    answered: Vec<String>,
}

impl Served {
    /// What was asked with this prompt since the last start of an operation.
    fn asked(&mut self, prompt: &str, now: &Running) -> &mut Asked {
        if self.run != now.run {
            self.run = now.run;
            for asked in self.asked.values_mut() {
                asked.times = 0;
            }
        }
        self.asked.entry(prompt.to_owned()).or_default()
    }
}

/// A helper that waits for its answer.
struct Waiting {
    id: u64,
    token: String,
    prompt: String,
    stream: Arc<UnixStream>,
    deadline: Instant,
    /// The operations that its dialog named.
    operations: Vec<String>,
    repeated: bool,
    /// Its dialog is open. Otherwise its operations are being cancelled, and the engine ends
    /// the helper, which the computer does not count as a failed try.
    shown: bool,
}
impl Waiting {
    /// Whether an answer still belongs to an operation that the dialog named.
    fn runs(&self, now: &Running) -> bool {
        self.operations
            .iter()
            .any(|one| now.operations.contains(one))
    }
}

/// A helper that has not said yet what it asks.
struct Arriving {
    stream: UnixStream,
    received: Vec<u8>,
    deadline: Instant,
}

enum Verdict {
    Refuse,
    Hold,
    /// The operations to name, and whether an answer was wrong.
    Show(Vec<String>, bool),
}

impl Broker {
    pub(super) fn start(
        runtime: Option<&Path>,
        temporary: &Path,
        user: u32,
        wait: Duration,
        ask: Ask,
    ) -> io::Result<(Arc<Self>, JoinHandle<()>)> {
        let (place, listener) = Place::bind(runtime, temporary)?;
        let (wake, woken) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        woken.set_nonblocking(true)?;
        let broker = Arc::new(Self {
            place,
            user,
            wait,
            ask,
            wake,
            inner: Mutex::default(),
            #[cfg(test)]
            looks: Mutex::default(),
        });
        let served = broker.clone();
        let thread = thread::Builder::new()
            .name("askpass".into())
            .spawn(move || served.serve(&listener, &woken))?;
        Ok((broker, thread))
    }
    #[cfg(test)]
    pub(super) fn socket(&self) -> &Path {
        &self.place.socket
    }

    pub(super) fn admit(
        self: &Arc<Self>,
        token: String,
        yard: Option<String>,
        operations: Operations,
    ) {
        let broker = Arc::downgrade(self);
        operations.on_answer(move || {
            if let Some(broker) = broker.upgrade() {
                broker.wake();
            }
        });
        let served = Served {
            yard,
            operations,
            run: 0,
            asked: HashMap::new(),
        };
        lock(&self.inner).sessions.insert(token, served);
    }
    /// The session is gone, so nothing is left to cancel.
    pub(super) fn forget(&self, token: &str) {
        let mut inner = lock(&self.inner);
        inner.sessions.remove(token);
        inner.end(|waiting| waiting.token == token);
        drop(inner);
        self.wake();
    }
    pub(super) fn quiet(&self) {
        let mut inner = lock(&self.inner);
        let Inner {
            quiet,
            waiting,
            closed,
            ..
        } = &mut *inner;
        *quiet = true;
        for waiting in waiting.iter_mut().filter(|waiting| waiting.shown) {
            waiting.shown = false;
            closed.push(waiting.id);
        }
        drop(inner);
        self.wake();
    }
    pub(super) fn stop(&self) {
        let mut inner = lock(&self.inner);
        inner.stopped = true;
        inner.end(|_| true);
        drop(inner);
        self.place.remove();
        self.wake();
    }
    fn wake(&self) {
        // A full pipe wakes too.
        let _ = (&self.wake).write(&[0]);
    }

    /// The user answered the dialog with this number, or closed it.
    fn answer(&self, id: u64, value: Option<Secret>) {
        let mut inner = lock(&self.inner);
        let Inner {
            sessions, waiting, ..
        } = &mut *inner;
        let Some(place) = waiting.iter().position(|one| one.id == id && one.shown) else {
            return;
        };
        let session = sessions.get_mut(&waiting[place].token);
        match value {
            Some(value) => {
                let waiting = waiting.remove(place);
                // Both can have changed since the question was shown: the operation can have
                // ended, and the same question of another helper can have used the last try.
                // One look decides both. If the operation ends after it, only the write to its
                // own helper is left, and the answer counts for no later operation.
                let asked = session.and_then(|session| {
                    #[cfg(test)]
                    self.look();
                    let now = session.operations.running();
                    #[cfg(test)]
                    self.look();
                    let runs = waiting.runs(&now);
                    runs.then(|| session.asked(&waiting.prompt, &now))
                        .filter(|asked| asked.times < TRIES)
                });
                let Some(asked) = asked else {
                    return send(&waiting.stream, None);
                };
                asked.times += 1;
                asked.answered = waiting.operations;
                send(&waiting.stream, Some(&value));
            }
            None => {
                let named = &mut waiting[place].operations;
                let running = session
                    .as_ref()
                    .map_or_else(Vec::new, |session| session.operations.running().operations);
                named.retain(|operation| running.contains(operation));
                // The engine ends the helper before the operation. The thread ends one that is left.
                let asked = session.is_some_and(|session| session.operations.cancel(named));
                if asked && !running.is_empty() {
                    waiting[place].shown = false;
                } else {
                    send(&waiting.remove(place).stream, None);
                }
            }
        }
        drop(inner);
        self.wake();
    }

    #[cfg(test)]
    fn look(&self) {
        if let Some(looks) = &mut *lock(&self.looks) {
            looks();
        }
    }

    fn serve(self: &Arc<Self>, listener: &UnixListener, woken: &UnixStream) {
        let mut arriving: Vec<Arriving> = vec![];
        let mut paused: Option<Instant> = None;
        loop {
            self.end_useless();
            let (closed, stopped, waiting) = {
                let mut inner = lock(&self.inner);
                let waiting: Vec<_> = inner
                    .waiting
                    .iter()
                    .map(|one| (one.id, one.stream.clone(), one.deadline))
                    .collect();
                let closed = std::mem::take(&mut inner.closed);
                (closed, inner.stopped, waiting)
            };
            for id in closed {
                (self.ask)(Event::Closed(id));
            }
            if stopped {
                return;
            }
            let streams = arriving
                .iter()
                .map(|one| (one.stream.as_raw_fd(), one.deadline))
                .chain(waiting.iter().map(|one| (one.1.as_raw_fd(), one.2)));
            let now = Instant::now();
            paused = paused.filter(|until| *until > now);
            let deadline = streams.clone().map(|one| one.1).chain(paused).min();
            // A negative descriptor is not watched.
            let accepts = paused.map_or(listener.as_raw_fd(), |_| -1);
            let mut watched: Vec<_> = [woken.as_raw_fd(), accepts]
                .into_iter()
                .chain(streams.map(|one| one.0))
                .map(|fd| libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                })
                .collect();
            if !poll(&mut watched, deadline) {
                continue;
            }
            let now = Instant::now();
            let ready: Vec<_> = watched.iter().map(|one| one.revents != 0).collect();
            let (own, streams) = ready.split_at(2);
            let (new, old) = streams.split_at(arriving.len());
            if own[0] {
                let mut drained = [0; 64];
                while matches!((&*woken).read(&mut drained), Ok(1..)) {}
            }
            // A waiting helper has nothing more to say: it ended.
            for ((id, _, deadline), ready) in waiting.iter().zip(old) {
                if *ready || *deadline <= now {
                    lock(&self.inner).end(|waiting| waiting.id == *id);
                }
            }
            for (mut one, ready) in std::mem::take(&mut arriving).into_iter().zip(new) {
                match one.question(*ready) {
                    Ok(Some(question)) => self.asked(question, one.stream),
                    Ok(None) if one.deadline > now => arriving.push(one),
                    // Gone, too slow or not understood: it gets no answer.
                    Ok(None) | Err(Unread::Foreign) => {}
                    Err(Unread::OtherVersion) => lock(&self.inner).other_version = true,
                }
            }
            if own[1] {
                loop {
                    let stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(error) => {
                            // Any other error can stay, and the helper stays in the queue.
                            if error.kind() != ErrorKind::WouldBlock {
                                paused = Some(now + PAUSE);
                            }
                            break;
                        }
                    };
                    if wire::peer(&stream) == Some(self.user)
                        && stream.set_nonblocking(true).is_ok()
                    {
                        arriving.push(Arriving {
                            stream,
                            received: vec![],
                            deadline: now + OPENING,
                        });
                    }
                }
            }
        }
    }

    fn asked(self: &Arc<Self>, question: Wire, stream: UnixStream) {
        let mut inner = lock(&self.inner);
        let id = inner.last + 1;
        let (operations, repeated, shown) = match judge(&mut inner, &question) {
            Verdict::Refuse => return send(&stream, None),
            Verdict::Hold => (vec![], false, false),
            Verdict::Show(operations, repeated) => (operations, repeated, true),
        };
        inner.last = id;
        let waiting = Waiting {
            id,
            token: question.token,
            prompt: question.prompt,
            stream: Arc::new(stream),
            deadline: Instant::now() + self.wait,
            operations,
            repeated,
            shown,
        };
        let shown = shown.then(|| self.question(&inner, &waiting));
        inner.waiting.push(waiting);
        drop(inner);
        if let Some(question) = shown {
            (self.ask)(Event::Asked(question));
        }
    }
    /// Ends helpers that no answer can serve: every try is used up, or the operations are over. The
    /// engine asks only for an operation that this client had started before, so such a helper
    /// never waits for a later one, which gets its own.
    fn end_useless(&self) {
        let mut inner = lock(&self.inner);
        if inner.quiet || inner.stopped {
            return;
        }
        let Inner {
            sessions, waiting, ..
        } = &mut *inner;
        let useless = |one: &&Waiting| {
            sessions.get_mut(&one.token).is_some_and(|session| {
                let now = session.operations.running();
                !session.operations.ending()
                    && (!one.runs(&now)
                        || one.shown && session.asked(&one.prompt, &now).times >= TRIES)
            })
        };
        let useless: Vec<_> = waiting.iter().filter(useless).map(|one| one.id).collect();
        inner.end(|waiting| useless.contains(&waiting.id));
    }
    fn question(self: &Arc<Self>, inner: &Inner, waiting: &Waiting) -> Question {
        let (broker, id) = (Arc::downgrade(self), waiting.id);
        let session = inner.sessions.get(&waiting.token);
        Question {
            id,
            yard: session.and_then(|session| session.yard.clone()),
            operations: waiting.operations.clone(),
            asks: Asks::from_prompt(&waiting.prompt),
            repeated: waiting.repeated,
            reply: Reply::new(MAX_ANSWER, move |value| {
                if let Some(broker) = broker.upgrade() {
                    broker.answer(id, value);
                }
            }),
        }
    }
}

/// A helper is served only for an open session that runs a confirmed operation.
fn judge(inner: &mut Inner, question: &Wire) -> Verdict {
    let Some(session) = inner.sessions.get_mut(&question.token) else {
        return Verdict::Refuse;
    };
    let now = session.operations.running();
    if now.operations.is_empty() {
        return Verdict::Refuse;
    }
    if inner.quiet || session.operations.ending() {
        return Verdict::Hold;
    }
    let asked = session.asked(&question.prompt, &now);
    if asked.times >= TRIES {
        return Verdict::Refuse;
    }
    let repeated = now
        .operations
        .iter()
        .any(|one| asked.answered.contains(one));
    Verdict::Show(now.operations, repeated)
}

impl Inner {
    /// Answers these helpers that nobody did and closes their dialogs.
    fn end(&mut self, which: impl Fn(&Waiting) -> bool) {
        let closed = &mut self.closed;
        self.waiting.retain(|waiting| {
            if !which(waiting) {
                return true;
            }
            send(&waiting.stream, None);
            if waiting.shown {
                closed.push(waiting.id);
            }
            false
        });
    }
}

impl Arriving {
    fn question(&mut self, ready: bool) -> Result<Option<Wire>, Unread> {
        if !ready {
            return Ok(None);
        }
        let mut buffer = [0; 512];
        match self.stream.read(&mut buffer) {
            Ok(count @ 1..) => {
                self.received.extend(&buffer[..count]);
                Wire::decode(&self.received)
            }
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) =>
            {
                Ok(None)
            }
            _ => Err(Unread::Foreign),
        }
    }
}

/// Fits into the empty buffer of the socket, so it never waits. A helper that is gone needs
/// no answer.
fn send(mut stream: &UnixStream, value: Option<&Secret>) {
    let _ = match value {
        Some(value) => {
            let length = (value.len() as u16).to_be_bytes();
            stream
                .write_all(&[ANSWERED, length[0], length[1]])
                .and_then(|()| stream.write_all(value.expose()))
        }
        None => stream.write_all(&[DECLINED]),
    };
    let _ = stream.shutdown(Shutdown::Write);
}

/// False if a signal interrupted it.
fn poll(watched: &mut [libc::pollfd], deadline: Option<Instant>) -> bool {
    let limit = deadline.map_or(-1, |deadline| {
        let left = deadline.saturating_duration_since(Instant::now());
        // Rounded up, so that it does not wake before the deadline.
        i32::try_from(left.as_millis() + 1).unwrap_or(i32::MAX)
    });
    // SAFETY: the pointer and the count describe the same slice.
    let result = unsafe { libc::poll(watched.as_mut_ptr(), watched.len() as libc::nfds_t, limit) };
    if result < 0 && io::Error::last_os_error().kind() != ErrorKind::Interrupted {
        // It would fail again at once.
        thread::sleep(PAUSE);
    }
    result >= 0
}

fn random<const BYTES: usize>() -> Option<String> {
    let mut bytes = [0; BYTES];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A panic in another thread leaves every value here whole.
fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}
