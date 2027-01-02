//! Runs the command of an app. Its output is bounded and overwritten on every way out, and no error
//! repeats it.
use super::not_supported;
use crate::child::OwnedChild;
use crate::local_fleet::NativeError;
use crate::protected::Secret;
use serde::de::DeserializeOwned;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MAX_OUTPUT: usize = 256 * 1024;
/// For what is still in a pipe after the end of the program.
const REST: Duration = Duration::from_millis(500);
const STEP: Duration = Duration::from_millis(10);

/// Finds a program in `PATH` or at its usual places. Only Linux was tried.
pub(super) fn find(program: &str, places: &[PathBuf]) -> Result<Option<PathBuf>, NativeError> {
    if !cfg!(target_os = "linux") {
        return Err(not_supported());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    // A relative entry means another file in each working directory.
    let found = std::env::split_paths(&path)
        .filter(|entry| entry.is_absolute())
        .map(|entry| entry.join(program))
        .chain(places.iter().cloned())
        .find(|file| executable(file));
    Ok(found)
}

fn executable(file: &Path) -> bool {
    let Ok(metadata) = file.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

pub(super) enum Failure {
    NotStarted,
    TimedOut,
}

/// What happens to the processes that the program has started and left.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum After {
    /// They go on: `hc` leaves the Herdr of this computer running. What they still write is read and
    /// dropped, because a closed pipe could end them.
    Leave,
    /// The program has a process group, which ends with it. For a program that is given a secret.
    EndGroup,
}

/// Output in memory of a fixed size that is never moved, so that no copy is left behind.
struct Output {
    bytes: Secret,
    len: usize,
}
impl Output {
    fn new() -> Self {
        Self {
            bytes: Secret::new(vec![0; MAX_OUTPUT]),
            len: 0,
        }
    }
    fn get(&self) -> &[u8] {
        &self.bytes.expose()[..self.len]
    }
    /// Reads once; false at the end. Too much output is cut and then is no JSON.
    fn read(&mut self, source: &mut impl Read) -> bool {
        let mut surplus = Secret::new(vec![]);
        let full = self.len == MAX_OUTPUT;
        let place = if full {
            surplus = Secret::new(vec![0; 4096]);
            surplus.expose_mut()
        } else {
            &mut self.bytes.expose_mut()[self.len..]
        };
        let read = source.read(place);
        drop(surplus);
        match read {
            Ok(0) => false,
            Ok(count) => {
                self.len += if full { 0 } else { count };
                true
            }
            Err(error) => matches!(
                error.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
            ),
        }
    }
}

pub(super) struct Ran {
    /// None if a signal ended it.
    pub code: Option<i32>,
    output: Output,
    errors: Output,
}
impl Ran {
    pub fn text(&self) -> &str {
        std::str::from_utf8(self.output.get()).unwrap_or("")
    }
    pub fn errors(&self) -> &str {
        std::str::from_utf8(self.errors.get()).unwrap_or("")
    }
    pub fn json<T: DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_slice(self.output.get()).ok()
    }
    /// The same from the error output, where other lines can come before it.
    pub fn error_json<T: DeserializeOwned>(&self) -> Option<T> {
        let lines = self.errors().lines().rev();
        lines
            .filter_map(|line| serde_json::from_str(line).ok())
            .next()
    }
}

/// Waits for the program at most until the limit, which holds for the input too.
pub(super) fn run(
    command: &mut Command,
    input: Option<&Secret>,
    limit: Duration,
    after: After,
) -> Result<Ran, Failure> {
    let deadline = Instant::now() + limit;
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    if after == After::EndGroup {
        std::os::unix::process::CommandExt::process_group(command, 0);
    }
    let child = OwnedChild::spawn(command).map_err(|_| Failure::NotStarted)?;
    exchange(child, input, deadline, after)
}

/// One thread moves everything, so nothing outlives the call with a part of it.
#[cfg(unix)]
fn exchange(
    mut child: OwnedChild,
    input: Option<&Secret>,
    deadline: Instant,
    after: After,
) -> Result<Ran, Failure> {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    let mut stdin = child.take_stdin();
    let (mut stdout, mut stderr) = (child.take_stdout(), child.take_stderr());
    let (mut output, mut errors) = (Output::new(), Output::new());
    let mut left = input.map_or(&[][..], Secret::expose);
    for descriptor in [
        stdin.as_ref().map(AsRawFd::as_raw_fd),
        stdout.as_ref().map(AsRawFd::as_raw_fd),
        stderr.as_ref().map(AsRawFd::as_raw_fd),
    ]
    .into_iter()
    .flatten()
    {
        blocking(descriptor, false);
    }
    let mut ended: Option<Instant> = None;
    let code = loop {
        if left.is_empty() {
            stdin = None;
        }
        let watch = |descriptor: Option<i32>, events| libc::pollfd {
            // A negative one is skipped.
            fd: descriptor.unwrap_or(-1),
            events,
            revents: 0,
        };
        let mut watched = [
            watch(stdin.as_ref().map(AsRawFd::as_raw_fd), libc::POLLOUT),
            watch(stdout.as_ref().map(AsRawFd::as_raw_fd), libc::POLLIN),
            watch(stderr.as_ref().map(AsRawFd::as_raw_fd), libc::POLLIN),
        ];
        // The end of the program is no event of a pipe, so this returns often.
        // SAFETY: the array lives through the call and has the given length.
        unsafe {
            libc::poll(
                watched.as_mut_ptr(),
                watched.len() as libc::nfds_t,
                STEP.as_millis() as i32,
            )
        };
        if let Some(pipe) = stdin.as_mut().filter(|_| watched[0].revents != 0) {
            match pipe.write(left) {
                Ok(count) => left = &left[count..],
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                // The program reports itself why it did not read on.
                Err(_) => left = &[],
            }
        }
        if watched[1].revents != 0 && !stdout.as_mut().is_some_and(|pipe| output.read(pipe)) {
            stdout = None;
        }
        if watched[2].revents != 0 && !stderr.as_mut().is_some_and(|pipe| errors.read(pipe)) {
            stderr = None;
        }
        if ended.is_none() && child.exited() {
            ended = Some(Instant::now());
        }
        let quiet = stdout.is_none() && stderr.is_none();
        let failed = match ended {
            Some(at) if quiet || at.elapsed() >= REST => false,
            None if Instant::now() >= deadline => true,
            _ => continue,
        };
        if after == After::EndGroup {
            // SAFETY: the group has the ID of the child, which nobody can reuse before `wait`.
            unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
        } else if failed {
            let _ = child.kill();
        }
        let status = child.wait();
        break if failed {
            None
        } else {
            Some(status.ok().and_then(|status| status.code()))
        };
    };
    if after == After::Leave {
        drain(stdout);
        drain(stderr);
    }
    code.map(|code| Ran {
        code,
        output,
        errors,
    })
    .ok_or(Failure::TimedOut)
}
#[cfg(unix)]
fn blocking(descriptor: i32, blocking: bool) {
    // SAFETY: the descriptor is open; its flags belong to this end of the pipe only.
    unsafe {
        let flags = libc::fcntl(descriptor, libc::F_GETFL);
        let flags = if blocking {
            flags & !libc::O_NONBLOCK
        } else {
            flags | libc::O_NONBLOCK
        };
        libc::fcntl(descriptor, libc::F_SETFL, flags);
    }
}
#[cfg(unix)]
fn drain(source: Option<impl Read + std::os::fd::AsRawFd + Send + 'static>) {
    if let Some(mut source) = source {
        blocking(source.as_raw_fd(), true);
        thread::spawn(move || std::io::copy(&mut source, &mut std::io::sink()));
    }
}

/// No program gets a secret here: the apps are not supported on this system. So a reader may stay
/// until its pipe ends.
#[cfg(not(unix))]
fn exchange(
    mut child: OwnedChild,
    input: Option<&Secret>,
    deadline: Instant,
    _after: After,
) -> Result<Ran, Failure> {
    use std::sync::mpsc;
    fn collect(source: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Output> {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut output = Output::new();
            if let Some(mut source) = source {
                while output.read(&mut source) {}
            }
            let _ = sender.send(output);
        });
        receiver
    }
    if input.is_some() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Failure::NotStarted);
    }
    let output = collect(child.take_stdout());
    let errors = collect(child.take_stderr());
    while !child.exited() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::TimedOut);
        }
        thread::sleep(STEP);
    }
    let code = child.wait().ok().and_then(|status| status.code());
    let rest = |part: mpsc::Receiver<Output>| part.recv_timeout(REST);
    match (rest(output), rest(errors)) {
        (Ok(output), Ok(errors)) => Ok(Ran {
            code,
            output,
            errors,
        }),
        _ => Err(Failure::TimedOut),
    }
}
