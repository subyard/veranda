//! Runs the command of an app. Its output is bounded and overwritten after use, and no error
//! repeats it.
use super::not_supported;
use crate::child::OwnedChild;
use crate::local_fleet::NativeError;
use crate::protected::Secret;
use serde::de::DeserializeOwned;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const MAX_OUTPUT: usize = 256 * 1024;
/// For what is still in a pipe after the end of the program.
const REST: Duration = Duration::from_millis(500);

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

pub(super) struct Ran {
    /// None if a signal ended it.
    pub code: Option<i32>,
    output: Secret,
    pub errors: Secret,
}
impl Ran {
    pub fn text(&self) -> &str {
        std::str::from_utf8(self.output.expose()).unwrap_or("")
    }
    pub fn json<T: DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_slice(self.output.expose()).ok()
    }
}

/// Waits for the program, not for what it starts: `hc` leaves the Herdr of this computer running,
/// and that one must survive.
pub(super) fn run(
    command: &mut Command,
    input: Option<&Secret>,
    limit: Duration,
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
    let mut child = OwnedChild::spawn(command).map_err(|_| Failure::NotStarted)?;
    if let (Some(mut stdin), Some(input)) = (child.take_stdin(), input) {
        // Shorter than a pipe holds, so this does not wait. A program that has ended already
        // reports that itself.
        let _ = stdin.write_all(input.expose());
    }
    let output = Pipe::new(child.take_stdout());
    let errors = Pipe::new(child.take_stderr());
    while !child.exited() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::TimedOut);
        }
        thread::sleep(Duration::from_millis(10));
    }
    let code = child.wait().ok().and_then(|status| status.code());
    Ok(Ran {
        code,
        output: output.take(),
        errors: errors.take(),
    })
}

/// Collects a pipe in memory that is never moved, so that no copy is left behind. A process that
/// stays behind may hold the pipe open.
struct Pipe(Arc<(Mutex<Collected>, Condvar)>);
#[derive(Default)]
struct Collected {
    bytes: Vec<u8>,
    ended: bool,
}
impl Pipe {
    fn new(source: Option<impl Read + Send + 'static>) -> Self {
        let shared = Arc::new((
            Mutex::new(Collected {
                bytes: Vec::with_capacity(MAX_OUTPUT),
                ended: source.is_none(),
            }),
            Condvar::new(),
        ));
        if let Some(mut source) = source {
            let shared = shared.clone();
            thread::spawn(move || {
                let mut part = Secret::new(vec![0; 8192]);
                loop {
                    let count = source.read(part.expose_mut()).unwrap_or(0);
                    let Ok(mut collected) = shared.0.lock() else {
                        return;
                    };
                    let room = MAX_OUTPUT.saturating_sub(collected.bytes.len());
                    if count == 0 {
                        collected.ended = true;
                        shared.1.notify_all();
                        return;
                    }
                    // Too much output is cut and then is no JSON. After `take` it is dropped.
                    if collected.bytes.capacity() >= MAX_OUTPUT {
                        let count = count.min(room);
                        collected.bytes.extend_from_slice(&part.expose()[..count]);
                    }
                }
            });
        }
        Self(shared)
    }
    fn take(self) -> Secret {
        let Ok(collected) = self.0 .0.lock() else {
            return Secret::new(vec![]);
        };
        let waited = self
            .0
             .1
            .wait_timeout_while(collected, REST, |collected| !collected.ended);
        Secret::new(waited.map_or_else(
            |_| vec![],
            |(mut collected, _)| std::mem::take(&mut collected.bytes),
        ))
    }
}
