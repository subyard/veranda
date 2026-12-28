//! The input of an owner whose writes can be stopped: after a stop no byte is handed over any
//! more, even if the owner has not read what came before.
//!
//! `begin` and `stop` never wait and are called under one lock; `Writing::finish` waits outside
//! of it.
use std::io;
use std::process::ChildStdin;
use std::time::{Duration, Instant};

pub(super) struct Input(ChildStdin);

#[cfg(unix)]
mod unix {
    use super::*;
    use std::io::Write;
    use std::os::fd::AsRawFd;

    /// A stop does not wake the wait for room in the pipe, so it is noticed after this time.
    const SLICE: Duration = Duration::from_millis(50);

    pub(crate) struct Writing<'a> {
        input: &'a Input,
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
        pub(crate) fn begin<'a>(&'a self, bytes: &'a [u8]) -> io::Result<Writing<'a>> {
            use io::ErrorKind::{Interrupted, WouldBlock};
            let taken = match (&self.0).write(bytes) {
                Err(error) if !matches!(error.kind(), Interrupted | WouldBlock) => {
                    return Err(error)
                }
                taken => taken.unwrap_or(0),
            };
            Ok(Writing { input: self, taken })
        }
        /// Nothing is ever left to withdraw.
        pub(crate) fn stop(&self) {}
    }

    impl Writing<'_> {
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
    use std::marker::PhantomData;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    const CHUNK: usize = 16 * 1024;

    /// One overlapped write. The system uses the bytes and `overlapped` until it has ended.
    pub(crate) struct Writing<'a> {
        input: &'a Input,
        overlapped: Box<OVERLAPPED>,
        event: OwnedHandle,
        pending: bool,
        bytes: PhantomData<&'a [u8]>,
    }

    impl Input {
        /// The standard library opens this end of the pipe for overlapped writes.
        pub(crate) fn new(pipe: ChildStdin) -> io::Result<Self> {
            Ok(Self(pipe))
        }
        pub(crate) fn begin<'a>(&'a self, bytes: &'a [u8]) -> io::Result<Writing<'a>> {
            // SAFETY: a new event without a name, owned below.
            let event = unsafe { CreateEventW(null(), 1, 0, null()) };
            if event.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the handle is valid and has no other owner; zeroes are a valid OVERLAPPED.
            let mut writing = Writing {
                input: self,
                overlapped: Box::new(unsafe { std::mem::zeroed() }),
                event: unsafe { OwnedHandle::from_raw_handle(event) },
                pending: false,
                bytes: PhantomData,
            };
            writing.overlapped.hEvent = event;
            // SAFETY: `Writing` keeps the bytes borrowed and `overlapped` in place until the
            // write has ended.
            let started = unsafe {
                WriteFile(
                    self.0.as_raw_handle(),
                    bytes.as_ptr(),
                    bytes.len().min(CHUNK) as u32,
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

    impl Writing<'_> {
        /// Waits until the bytes are handed over. After an error some of them can be.
        pub(crate) fn finish(mut self, deadline: Instant) -> io::Result<usize> {
            let left = deadline.saturating_duration_since(Instant::now());
            let left = left.min(Duration::from_secs(3600)).as_millis() as u32;
            // SAFETY: the event is open.
            let waited = unsafe { WaitForSingleObject(self.event.as_raw_handle(), left) };
            if waited == WAIT_OBJECT_0 {
                return self.end();
            }
            self.cancel();
            self.end()
                .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))
        }
        fn cancel(&self) {
            // SAFETY: the handle is open, and `overlapped` belongs to this write.
            unsafe { CancelIoEx(self.input.0.as_raw_handle(), &*self.overlapped) };
        }
        /// Waits for the end of the write, which a cancellation brings at once.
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
    impl Drop for Writing<'_> {
        fn drop(&mut self) {
            if self.pending {
                self.cancel();
                let _ = self.end();
            }
        }
    }
}
