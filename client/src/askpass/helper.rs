//! The program that `sudo` starts to get a password. It says nothing except the answer.
use super::wire::{self, Question, ANSWERED, SESSION, SOCKET, WAIT};
use super::MAX_ANSWER;
use crate::protected::Secret;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// Asks the window and prints its answer. Without one it prints nothing and fails.
pub fn run() -> ExitCode {
    // No core dump, and no other program of this user reads the memory of this process.
    // SAFETY: this call takes only numbers.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    let prompt = std::env::args_os().nth(1).unwrap_or_default();
    let (Some(socket), Some(token)) = (std::env::var_os(SOCKET), std::env::var_os(SESSION)) else {
        return ExitCode::FAILURE;
    };
    let answer = ask(Path::new(&socket), &token, &prompt, WAIT, wire::user());
    // SAFETY: descriptor 1 stays open. No buffer of the standard library keeps a copy.
    let mut output = ManuallyDrop::new(unsafe { File::from_raw_fd(1) });
    match answer.map(|line| output.write_all(line.expose())) {
        Some(Ok(())) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

/// The answer with its line end. `None` if the window gave none or cannot be trusted: its
/// directory must be private and its process run as `user`.
pub(super) fn ask(
    socket: &Path,
    token: &OsStr,
    prompt: &OsStr,
    wait: Duration,
    user: u32,
) -> Option<Secret> {
    let deadline = Instant::now() + wait;
    let question = Question {
        token: token.to_str()?.into(),
        prompt: prompt.to_string_lossy().into(),
    }
    .encode()?;
    if !socket.is_absolute() || !wire::private(socket.parent()?, wire::user()) {
        return None;
    }
    let mut stream = UnixStream::connect(socket).ok()?;
    if wire::peer(&stream)? != user {
        return None;
    }
    stream.set_write_timeout(Some(wait)).ok()?;
    stream.write_all(&question).ok()?;
    let mut kind = [0];
    read(&mut stream, &mut kind, deadline).ok()?;
    if kind[0] != ANSWERED {
        return None;
    }
    let mut length = [0; 2];
    read(&mut stream, &mut length, deadline).ok()?;
    let length = usize::from(u16::from_be_bytes(length));
    if !(1..=MAX_ANSWER).contains(&length) {
        return None;
    }
    let mut line = Secret::new(vec![b'\n'; length + 1]);
    read(&mut stream, &mut line.expose_mut()[..length], deadline).ok()?;
    Some(line)
}

fn read(stream: &mut UnixStream, mut into: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !into.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        // A timeout of zero is an error, which ends the wait too.
        stream.set_read_timeout(Some(left))?;
        match stream.read(into) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => into = &mut into[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
