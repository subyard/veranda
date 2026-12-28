//! The window's side: decides which helper is served and passes its question on.
//!
//! One thread waits on the socket. It wakes for a helper, a changed state or the limit of an
//! open question, so nothing runs while no question is open.
use super::wire::{self, Question as Wire, ANSWERED, DECLINED, SESSION, SOCKET, WAIT};
use super::{Ask, Asks, Event, Problem, Question, Reply, MAX_ANSWER};
use crate::protected::Secret;
use crate::transport::{Operations, RpcClient};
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

/// How often one question is asked while operations of a session overlap, as often as the tool
/// itself asks for a password.
const TRIES: u32 = 3;
/// How long a helper may take to say what it asks. It sends everything at once.
const OPENING: Duration = Duration::from_secs(10);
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
            Ok(_) => matches!(*lock(&self.state), State::Closed).then_some(Problem::NoSocket),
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
            *state = match Broker::start(runtime.as_deref(), wire::user(), WAIT, self.ask.clone()) {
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
    fn bind(runtime: Option<&Path>) -> io::Result<(Self, UnixListener)> {
        let shared = runtime.filter(|runtime| runtime.is_absolute());
        if let Some(directory) = shared.map(|runtime| runtime.join("subyard-veranda")) {
            // It usually exists; what counts is the check of what is there.
            let _ = DirBuilder::new().mode(0o700).create(&directory);
            if wire::private(&directory, wire::user()) {
                remove_stale(&directory);
                if let Ok((socket, listener)) = listen(&directory) {
                    return Ok((Self { socket, own: None }, listener));
                }
            }
        }
        let name = random::<8>().ok_or(ErrorKind::Other)?;
        let directory = std::env::temp_dir().join(format!("subyard-veranda-{name}"));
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

fn listen(directory: &Path) -> io::Result<(PathBuf, UnixListener)> {
    let random = random::<8>().ok_or(ErrorKind::Other)?;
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
        let process = name
            .to_str()
            .and_then(|name| {
                name.strip_prefix(NAME)?
                    .strip_suffix(SUFFIX)?
                    .split_once('-')
            })
            .and_then(|(process, _)| process.parse::<i32>().ok())
            .filter(|process| *process > 0);
        let gone = process.is_some_and(|process| {
            // SAFETY: signal 0 only asks whether the process exists.
            let found = unsafe { libc::kill(process, 0) };
            found != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        });
        // A process that this one cannot see, as in a container, still answers here.
        if gone
            && UnixStream::connect(entry.path())
                .is_err_and(|error| error.kind() == ErrorKind::ConnectionRefused)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(super) struct Broker {
    place: Place,
    /// Whose helpers are served.
    user: u32,
    wait: Duration,
    ask: Ask,
    wake: UnixStream,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    sessions: HashMap<String, Served>,
    waiting: Vec<Waiting>,
    /// Dialogs that ended without the user, which the thread reports.
    closed: Vec<u64>,
    last: u64,
    quiet: bool,
    stopped: bool,
}

/// A local session that is open.
struct Served {
    yard: Option<String>,
    operations: Operations,
    /// Since when at least one operation runs, and what was asked since then.
    run: u64,
    asked: HashMap<String, Asked>,
}
#[derive(Default)]
struct Asked {
    times: u32,
    answered: bool,
}

/// A helper that waits for its answer.
struct Waiting {
    id: u64,
    token: String,
    prompt: String,
    stream: Arc<UnixStream>,
    deadline: Instant,
    /// Its dialog is open. Otherwise its operations are being cancelled, and the engine ends
    /// the helper, which the computer does not count as a failed try.
    shown: bool,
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
    Show(Question),
}

impl Broker {
    pub(super) fn start(
        runtime: Option<&Path>,
        user: u32,
        wait: Duration,
        ask: Ask,
    ) -> io::Result<(Arc<Self>, JoinHandle<()>)> {
        let (place, listener) = Place::bind(runtime)?;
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

    pub(super) fn admit(&self, token: String, yard: Option<String>, operations: Operations) {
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
                if let Some(asked) =
                    session.and_then(|session| session.asked.get_mut(&waiting.prompt))
                {
                    asked.answered = true;
                }
                send(&waiting.stream, Some(&value));
            }
            None if session.is_some_and(|session| session.operations.cancel()) => {
                waiting[place].shown = false;
            }
            None => send(&waiting.remove(place).stream, None),
        }
        drop(inner);
        self.wake();
    }

    fn serve(self: &Arc<Self>, listener: &UnixListener, woken: &UnixStream) {
        let mut arriving: Vec<Arriving> = vec![];
        loop {
            let (closed, stopped, waiting) = {
                let mut inner = lock(&self.inner);
                let waiting: Vec<_> = inner
                    .waiting
                    .iter()
                    .map(|one| (one.id, one.stream.clone(), one.deadline))
                    .collect();
                (std::mem::take(&mut inner.closed), inner.stopped, waiting)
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
            let deadline = streams.clone().map(|one| one.1).min();
            let mut watched: Vec<_> = [woken.as_raw_fd(), listener.as_raw_fd()]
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
                    // It does not speak this version, so it gets no answer.
                    _ => {}
                }
            }
            if own[1] {
                while let Ok((stream, _)) = listener.accept() {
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
        let verdict = self.judge(&mut inner, &question, id);
        let shown = match verdict {
            Verdict::Refuse => return send(&stream, None),
            Verdict::Hold => None,
            Verdict::Show(question) => Some(question),
        };
        inner.last = id;
        inner.waiting.push(Waiting {
            id,
            token: question.token,
            prompt: question.prompt,
            stream: Arc::new(stream),
            deadline: Instant::now() + self.wait,
            shown: shown.is_some(),
        });
        drop(inner);
        if let Some(question) = shown {
            (self.ask)(Event::Asked(question));
        }
    }

    /// A helper is served only for an open session that runs a confirmed operation.
    fn judge(self: &Arc<Self>, inner: &mut Inner, question: &Wire, id: u64) -> Verdict {
        let Some(session) = inner.sessions.get_mut(&question.token) else {
            return Verdict::Refuse;
        };
        let operations = session.operations.running();
        if operations.is_empty() {
            return Verdict::Refuse;
        }
        if inner.quiet || session.operations.ending() {
            return Verdict::Hold;
        }
        let run = session.operations.run();
        if session.run != run {
            session.run = run;
            session.asked.clear();
        }
        let asked = session.asked.entry(question.prompt.clone()).or_default();
        if asked.times == TRIES {
            return Verdict::Refuse;
        }
        asked.times += 1;
        let broker = Arc::downgrade(self);
        Verdict::Show(Question {
            id,
            yard: session.yard.clone(),
            operations,
            asks: Asks::from_prompt(&question.prompt),
            repeated: asked.answered,
            reply: Reply::new(MAX_ANSWER, move |value| {
                if let Some(broker) = broker.upgrade() {
                    broker.answer(id, value);
                }
            }),
        })
    }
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
    fn question(&mut self, ready: bool) -> Result<Option<Wire>, ()> {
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
            _ => Err(()),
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
