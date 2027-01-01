//! The one owner of every child process: the only place that waits for it.
use std::io::{self, Read, Write};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// The sole consuming wait surface shared by RPC leaders and short helpers.
/// No production API exposes the inner Child or a second reaper.
pub(crate) struct OwnedChild(Child);

impl OwnedChild {
    pub(crate) fn spawn(command: &mut Command) -> io::Result<Self> {
        command.spawn().map(Self)
    }
    #[cfg(unix)]
    pub(crate) fn id(&self) -> u32 {
        self.0.id()
    }
    pub(crate) fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.0.stdin.take()
    }
    pub(crate) fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.0.stdout.take()
    }
    pub(crate) fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.0.stderr.take()
    }
    /// The exit code of a child that has exited, without reaping it on Unix.
    pub(crate) fn exit_code(&mut self) -> Option<i32> {
        #[cfg(unix)]
        {
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            let result = unsafe {
                libc::waitid(
                    libc::P_PID,
                    self.id(),
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            (result == 0 && unsafe { info.si_pid() } != 0 && info.si_code == libc::CLD_EXITED)
                .then(|| unsafe { info.si_status() })
        }
        #[cfg(not(unix))]
        {
            self.0.try_wait().ok()??.code()
        }
    }
    pub(crate) fn kill(&mut self) -> io::Result<()> {
        self.0.kill()
    }
    pub(crate) fn wait(&mut self) -> io::Result<ExitStatus> {
        self.0.wait()
    }
    pub(crate) fn exited(&mut self) -> bool {
        #[cfg(unix)]
        {
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            let result = unsafe {
                libc::waitid(
                    libc::P_PID,
                    self.id(),
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            result != 0 || unsafe { info.si_pid() } != 0
        }
        #[cfg(not(unix))]
        {
            matches!(self.0.try_wait(), Ok(Some(_)))
        }
    }
}

/// What a helper reads. `end` completes it: without these last bytes it must not act.
pub(crate) struct Input {
    pub body: Vec<u8>,
    pub end: &'static [u8],
}

pub(crate) struct Ended {
    /// Absent after a signal and when it was stopped or left.
    pub code: Option<i32>,
    /// The last lines of the error output.
    pub stderr: Vec<u8>,
    /// Nothing of `end` was written before this was set.
    pub sent: bool,
}

const TAIL: usize = 16 * 1024;
const POLL: Duration = Duration::from_millis(50);
/// Between two looks at the children that were left.
const REAP: Duration = Duration::from_millis(500);
/// For output that something else still holds open after the child ended.
const DRAIN: Duration = Duration::from_secs(2);
/// For a stopped child to clean up.
#[cfg(unix)]
const GRACE: Duration = Duration::from_secs(3);

const OPEN: u8 = 0;
const SENT: u8 = 1;
const STOPPED: u8 = 2;

/// Runs a helper. `output` gets every piece of its standard output and stops it with `false`, as
/// `stop` does with `true`. With `left` the child must finish by itself once its input is complete:
/// stopping then only ends the waiting, and it is reaped whenever it ends.
pub(crate) fn run(
    command: &mut Command,
    input: Input,
    left: bool,
    output: &mut dyn FnMut(&[u8]) -> bool,
    stop: &dyn Fn() -> bool,
) -> io::Result<Ended> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let mut child = OwnedChild::spawn(command)?;
    // Either the end is sent or the child is stopped, never both unnoticed.
    let input_state = Arc::new(AtomicU8::new(OPEN));
    let turn = |state: &AtomicU8, to| {
        state
            .compare_exchange(OPEN, to, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    };
    if let Some(mut stdin) = child.take_stdin() {
        let state = input_state.clone();
        thread::spawn(move || {
            if stdin.write_all(&input.body).is_ok() && turn(&state, SENT) {
                let _ = stdin.write_all(input.end);
            }
        });
    }
    let readers = Readers::new();
    let (pieces, stdout) = mpsc::sync_channel::<Vec<u8>>(2);
    if let Some(pipe) = child.take_stdout() {
        readers.start(pipe, move |piece| pieces.send(piece.to_vec()).is_ok());
    }
    let last = Arc::new(Mutex::new(Vec::new()));
    let (open_stderr, stderr) = mpsc::sync_channel::<()>(1);
    if let Some(pipe) = child.take_stderr() {
        let last = last.clone();
        readers.start(pipe, move |piece| {
            let _open = &open_stderr;
            if let Ok(mut last) = last.lock() {
                last.extend_from_slice(piece);
                let excess = last.len().saturating_sub(TAIL);
                last.drain(..excess);
            }
            true
        });
    }
    let mut open = true;
    let mut ended: Option<Instant> = None;
    let stopped = loop {
        if stop() {
            break true;
        }
        if open {
            match stdout.recv_timeout(POLL) {
                Ok(piece) if !output(&piece) => break true,
                Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => open = false,
            }
        } else {
            thread::sleep(Duration::from_millis(5));
        }
        if child.exited() {
            let since = *ended.get_or_insert_with(Instant::now);
            if !open || since.elapsed() > DRAIN {
                break false;
            }
        }
    };
    let sent = !turn(&input_state, STOPPED);
    let code = if stopped && sent && left {
        reap_later(child);
        None
    } else {
        if stopped {
            child.end();
        }
        child.wait()?.code().filter(|_| !stopped)
    };
    if !stopped {
        // The pipe of the errors may still hold the reason.
        let _ = stderr.recv_timeout(DRAIN);
    }
    let stderr = last.lock().map(|last| last.clone()).unwrap_or_default();
    Ok(Ended { code, stderr, sent })
}

/// Keeps the duty to reap a child that was left. One thread serves all of them, while there are any.
fn reap_later(child: OwnedChild) {
    static LEFT: Mutex<Vec<OwnedChild>> = Mutex::new(Vec::new());
    let children = || LEFT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut waiting = children();
    waiting.push(child);
    if waiting.len() > 1 {
        return;
    }
    thread::spawn(move || loop {
        thread::sleep(REAP);
        let mut waiting = children();
        waiting.retain_mut(|child| {
            let ended = child.exited();
            if ended {
                let _ = child.wait();
            }
            !ended
        });
        if waiting.is_empty() {
            break;
        }
    });
}

impl OwnedChild {
    /// Ends a leader of a process group with everything it started, and lets it clean up before.
    fn end(&mut self) {
        #[cfg(unix)]
        {
            let group = -(self.id() as i32);
            unsafe { libc::kill(group, libc::SIGTERM) };
            self.wait_until(Instant::now() + GRACE);
            // The leader is not reaped yet, so the number still belongs to its group.
            unsafe { libc::kill(group, libc::SIGKILL) };
        }
        let _ = self.kill();
    }
    /// Waits for its exit until then. It stays to be reaped by `wait`.
    #[cfg(unix)]
    fn wait_until(&mut self, deadline: Instant) {
        while !self.exited() && Instant::now() < deadline {
            thread::sleep(POLL);
        }
    }
}

/// Threads that serve the pipes of a child and end with this value, also when the pipes stay open.
pub(crate) struct Readers(Arc<AtomicBool>);
impl Drop for Readers {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
#[cfg(unix)]
pub(crate) trait Pipe: Read + Send + std::os::fd::AsRawFd + 'static {}
#[cfg(unix)]
impl<T: Read + Send + std::os::fd::AsRawFd + 'static> Pipe for T {}
#[cfg(not(unix))]
pub(crate) trait Pipe: Read + Send + 'static {}
#[cfg(not(unix))]
impl<T: Read + Send + 'static> Pipe for T {}
/// Whether the pipe can be used without waiting for the other side. `None`: nobody needs it any more.
#[cfg(unix)]
fn ready(pipe: &impl std::os::fd::AsRawFd, events: i16, done: &AtomicBool) -> Option<bool> {
    let mut ready = libc::pollfd {
        fd: pipe.as_raw_fd(),
        events,
        revents: 0,
    };
    if unsafe { libc::poll(&mut ready, 1, 200) } > 0 {
        return Some(true);
    }
    (!done.load(Ordering::Acquire)).then_some(false)
}
impl Readers {
    pub(crate) fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
    /// Writes all of it and closes the pipe.
    pub(crate) fn write(&self, mut pipe: ChildStdin, input: Vec<u8>) {
        #[cfg(unix)]
        let done = self.0.clone();
        thread::spawn(move || {
            #[cfg(unix)]
            {
                // A pipe that is ready takes this much without waiting.
                let mut pieces = input.chunks(libc::PIPE_BUF);
                let mut next = pieces.next();
                while let Some(piece) = next {
                    match ready(&pipe, libc::POLLOUT, &done) {
                        Some(true) if pipe.write_all(piece).is_err() => return,
                        Some(true) => next = pieces.next(),
                        Some(false) => {}
                        None => return,
                    }
                }
            }
            #[cfg(not(unix))]
            let _ = pipe.write_all(&input);
        });
    }
    pub(crate) fn start(
        &self,
        mut pipe: impl Pipe,
        mut piece: impl FnMut(&[u8]) -> bool + Send + 'static,
    ) {
        let done = self.0.clone();
        thread::spawn(move || {
            let mut buffer = vec![0; 64 * 1024];
            loop {
                // Only a child that is left keeps a pipe open, which happens on Unix alone.
                #[cfg(unix)]
                match ready(&pipe, libc::POLLIN, &done) {
                    Some(true) => {}
                    Some(false) => continue,
                    None => return,
                }
                match pipe.read(&mut buffer) {
                    Ok(0) => return,
                    Ok(length) if !piece(&buffer[..length]) => return,
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => return,
                }
                #[cfg(not(unix))]
                if done.load(Ordering::Acquire) {
                    return;
                }
            }
        });
    }
}
