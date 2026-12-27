//! The one owner of every child process: the only place that waits for it.
use std::io;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus};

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
