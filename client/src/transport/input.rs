//! The input of an owner whose writes can be stopped: after a stop no byte is handed over any
//! more, even if the owner has not read what came before.
//!
//! `begin` and `stop` never wait and are called under one lock; `Writing::finish` waits outside
//! of it, and never beyond its deadline.
use std::io;
use std::process::ChildStdin;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) struct Input(ChildStdin);

#[cfg(unix)]
mod unix {
    use super::*;
    use std::io::Write;
    use std::os::fd::AsRawFd;

    /// A stop does not wake the wait for room in the pipe, so it is noticed after this time.
    const SLICE: Duration = Duration::from_millis(50);

    pub(crate) struct Writing {
        input: Arc<Input>,
        taken: usize,
    }

    impl Input {
        pub(crate) fn new(pipe: ChildStdin) -> io::Result<Self> {
            let descriptor = pipe.as_raw_fd();
            // SAFETY: the descriptor is open, and only the flags of this end change.
            let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
            if flags < 0
                || unsafe { libc::fcntl(descriptor, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(pipe))
        }
        /// Hands over what fits into the pipe now.
        pub(crate) fn begin(self: &Arc<Self>, bytes: &[u8]) -> io::Result<Writing> {
            use io::ErrorKind::{Interrupted, WouldBlock};
            let taken = match (&self.0).write(bytes) {
                Err(error) if !matches!(error.kind(), Interrupted | WouldBlock) => {
                    return Err(error)
                }
                taken => taken.unwrap_or(0),
            };
            Ok(Writing {
                input: self.clone(),
                taken,
            })
        }
        /// Nothing is ever left to withdraw.
        pub(crate) fn stop(&self) {}
    }

    impl Writing {
        /// How many bytes were handed over. Without any it first waits for room.
        pub(crate) fn finish(self, deadline: Instant) -> io::Result<usize> {
            if self.taken == 0 {
                let left = deadline.saturating_duration_since(Instant::now());
                let mut room = libc::pollfd {
                    fd: self.input.0.as_raw_fd(),
                    events: libc::POLLOUT,
                    revents: 0,
                };
                // SAFETY: one valid entry. An error of the pipe shows at the next write.
                unsafe { libc::poll(&mut room, 1, left.min(SLICE).as_millis() as i32 + 1) };
            }
            Ok(self.taken)
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::transport::protected::Secret;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    const CHUNK: usize = 16 * 1024;

    /// One overlapped write. The system uses `bytes` and `overlapped` until it has ended, so
    /// this owns them and is dropped only after that.
    pub(crate) struct Writing {
        input: Arc<Input>,
        overlapped: Box<OVERLAPPED>,
        event: OwnedHandle,
        pending: bool,
        /// A copy, so that the write can outlast its caller. Cleared when dropped.
        bytes: Secret,
    }
    // SAFETY: the pointers in `overlapped` are the event, which this owns, and values of the
    // system. Any thread may wait for the write.
    unsafe impl Send for Writing {}

    impl Input {
        /// The standard library opens this end of the pipe for overlapped writes.
        pub(crate) fn new(pipe: ChildStdin) -> io::Result<Self> {
            Ok(Self(pipe))
        }
        pub(crate) fn begin(self: &Arc<Self>, bytes: &[u8]) -> io::Result<Writing> {
            // SAFETY: a new event without a name, owned below.
            let event = unsafe { CreateEventW(null(), 1, 0, null()) };
            if event.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the handle is valid and has no other owner; zeroes are a valid OVERLAPPED.
            let mut writing = Writing {
                input: self.clone(),
                overlapped: Box::new(unsafe { std::mem::zeroed() }),
                event: unsafe { OwnedHandle::from_raw_handle(event) },
                pending: false,
                bytes: Secret::new(bytes[..bytes.len().min(CHUNK)].to_vec()),
            };
            writing.overlapped.hEvent = event;
            // SAFETY: `Writing` keeps its bytes and `overlapped` in place until the write has
            // ended.
            let started = unsafe {
                WriteFile(
                    self.0.as_raw_handle(),
                    writing.bytes.expose().as_ptr(),
                    writing.bytes.len() as u32,
                    null_mut(),
                    &mut *writing.overlapped,
                )
            };
            if started == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(error);
                }
            }
            writing.pending = true;
            Ok(writing)
        }
        /// Withdraws the bytes that the owner has not taken.
        pub(crate) fn stop(&self) {
            // SAFETY: the handle is open.
            unsafe { CancelIoEx(self.0.as_raw_handle(), null()) };
        }
    }

    impl Writing {
        /// Waits until the bytes are handed over. After an error some of them can be.
        pub(crate) fn finish(mut self, deadline: Instant) -> io::Result<usize> {
            let left = deadline.saturating_duration_since(Instant::now());
            let left = left.min(Duration::from_secs(3600)).as_millis() as u32;
            // SAFETY: the event is open.
            let waited = unsafe { WaitForSingleObject(self.event.as_raw_handle(), left) };
            if waited == WAIT_OBJECT_0 {
                return self.end();
            }
            // The withdrawal has no time limit of its own, so it does not hold up the caller,
            // who now ends the process.
            std::thread::spawn(move || drop(self));
            Err(io::ErrorKind::TimedOut.into())
        }
        fn cancel(&self) {
            // SAFETY: the handle is open, and `overlapped` belongs to this write.
            unsafe { CancelIoEx(self.input.0.as_raw_handle(), &*self.overlapped) };
        }
        /// Waits for the end of the write.
        fn end(&mut self) -> io::Result<usize> {
            let mut taken = 0;
            // SAFETY: as in `cancel`.
            let ended = unsafe {
                GetOverlappedResult(
                    self.input.0.as_raw_handle(),
                    &*self.overlapped,
                    &mut taken,
                    1,
                )
            };
            self.pending = false;
            if ended == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(taken as usize)
        }
    }
    impl Drop for Writing {
        /// Withdraws a pending write and waits for its end, usually at once. If the withdrawal
        /// fails, the end of the owner's process bounds the wait: it breaks the pipe, which
        /// ends the write. Whoever stops waiting for a write ends that process. Only another
        /// process that holds the owner's input could keep it longer; then this thread and the
        /// bytes stay until it exits, and nothing is freed early.
        fn drop(&mut self) {
            if self.pending {
                self.cancel();
                let _ = self.end();
            }
        }
    }
}
