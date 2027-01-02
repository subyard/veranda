//! The administrator password of this computer: from the window to `sudo`, past the engine.
//!
//! `sudo` starts the helper program that a local session names in `SUDO_ASKPASS`. The helper
//! carries the question over a private socket to the window and the answer back. The password
//! is only in the entry, one [`Secret`], the socket and the helper.
use crate::client::Client;
use crate::protected::{Password, Plan, Secret, Told};
use std::sync::Arc;

#[cfg(target_os = "linux")]
pub(crate) mod broker;
#[cfg(target_os = "linux")]
pub mod helper;
#[cfg(target_os = "linux")]
mod lookup;
#[cfg(target_os = "linux")]
pub use lookup::find;

/// The longest answer that `sudo` reads.
pub const MAX_ANSWER: usize = 511;
/// How every question of `sudo` for a password starts. Any other text is another question.
const PASSWORD_QUESTION: &str = "[sudo] password for ";

/// What `sudo` wants to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asks {
    Password,
    /// Another question of this computer, such as a one-time code, in its own words.
    Other(String),
}
impl Asks {
    /// The words stay as they are, on one line. The window draws their hidden characters as signs.
    pub fn from_prompt(prompt: &str) -> Self {
        if prompt.starts_with(PASSWORD_QUESTION) {
            return Self::Password;
        }
        Self::Other(crate::words::trim(prompt).replace(['\n', '\r', '\t'], " "))
    }
}

/// Why Veranda cannot ask for the password of this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The helper program is not where the package puts it.
    Missing,
    /// Another account could change the helper program.
    Unsafe,
    /// There is no private place for the socket.
    NoSocket,
    /// The helper program is of another version: Veranda was updated while it was open.
    OtherVersion,
}

/// A question that waits for the user.
pub struct Question {
    pub id: u64,
    pub yard: Option<String>,
    /// The operations that wait for the answer. They share it. One that starts later is not
    /// among them; if it waits for the same answer, it is asked for in a question of its own.
    pub operations: Vec<String>,
    pub asks: Asks,
    /// The same question was answered before, so an answer was wrong.
    pub repeated: bool,
    /// Dropping it cancels these operations and no other.
    pub reply: Reply,
}
pub enum Event {
    Asked(Question),
    /// The question with this number needs no answer any more.
    Closed(u64),
}
/// Told on a thread of its own, in order.
pub type Ask = std::sync::Arc<dyn Fn(Event) + Send + Sync>;

/// Why a typed value cannot be an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    Empty,
    TooLong,
    /// A line end or a NUL would end the password early.
    LineEnd,
}

/// Takes the answer of one dialog exactly once. Dropping it answers that nobody did.
pub struct Reply {
    limit: usize,
    /// The host stores the bytes as they are. Otherwise the answer is one line.
    stored: bool,
    take: Option<Box<dyn FnOnce(Option<Secret>) + Send>>,
}
impl Reply {
    pub fn new(limit: usize, take: impl FnOnce(Option<Secret>) + Send + 'static) -> Self {
        Self {
            limit,
            stored: false,
            take: Some(Box::new(take)),
        }
    }
    /// The answer is a value that the host stores, and not a password.
    pub fn stored(&self) -> bool {
        self.stored
    }
    /// How many bytes an answer may have.
    pub fn limit(&self) -> usize {
        self.limit
    }
    pub fn check(&self, value: &Secret) -> Result<(), Unfit> {
        let bytes = value.expose();
        if bytes.is_empty() {
            Err(Unfit::Empty)
        } else if bytes.len() > self.limit {
            Err(Unfit::TooLong)
        } else if !self.stored && bytes.iter().any(|byte| b"\r\n\0".contains(byte)) {
            Err(Unfit::LineEnd)
        } else {
            Ok(())
        }
    }
    /// Gives the reply back if the value is unfit; then nothing was sent.
    pub fn send(mut self, value: Secret) -> Result<(), (Self, Unfit)> {
        if let Err(unfit) = self.check(&value) {
            return Err((self, unfit));
        }
        if let Some(take) = self.take.take() {
            take(Some(value));
        }
        Ok(())
    }
}
impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(take) = self.take.take() {
            take(None);
        }
    }
}

/// Asks for what the plan of a stream needs instead: a value to store or the password of a server. The answer confirms the plan on a thread of its own,
/// which tells how that ended; without an answer the plan is dropped and nothing was changed.
/// `lost` tells that the stream is over, so an open dialog waits for nothing. Both come from
/// threads of their own, never from within a call of the window. Gives a plan back that takes
/// nothing.
pub fn for_stream(
    client: &Arc<Client>,
    plan: Box<Plan>,
    lost: impl FnOnce() + Send + 'static,
    ended: impl FnOnce(Option<Told>) + Send + 'static,
) -> Result<Reply, Box<Plan>> {
    let limit = plan.max_input().unwrap_or(0);
    let stored = plan.stores_value();
    if limit == 0 || (!stored && plan.password() == Password::NotNeeded) {
        return Err(plan);
    }
    plan.on_end(move || {
        std::thread::spawn(lost);
    });
    let client = client.clone();
    let mut reply = Reply::new(limit, move |answer| match answer {
        Some(value) => client.confirm(plan, Some(value), |end| ended(Some(end))),
        None => {
            std::thread::spawn(move || {
                drop(plan);
                ended(None);
            });
        }
    });
    reply.stored = stored;
    Ok(reply)
}

/// What the helper and the window say to each other, in fixed binary form.
#[cfg(target_os = "linux")]
mod wire {
    use std::fs::OpenOptions;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::time::Duration;

    pub(super) const SOCKET: &str = "SUBYARD_VERANDA_ASKPASS_SOCKET";
    pub(super) const SESSION: &str = "SUBYARD_VERANDA_ASKPASS_SESSION";
    /// Longer than the two minutes after which the engine ends an unanswered helper.
    pub(super) const WAIT: Duration = Duration::from_secs(130);
    /// Name and version. Another version gets no answer.
    const MAGIC: &[u8; 4] = b"VAP\x01";
    const TOKEN: usize = 32;
    const HEAD: usize = MAGIC.len() + TOKEN + 1;
    const MAX_PROMPT: usize = 255;
    /// Before the two bytes of the length and the answer itself.
    pub(super) const ANSWERED: u8 = 1;
    pub(super) const DECLINED: u8 = 0;

    fn token(value: &[u8]) -> bool {
        value.len() == TOKEN
            && value
                .iter()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
    }

    /// Why bytes are no question.
    #[derive(Debug, PartialEq, Eq)]
    pub(super) enum Unread {
        /// A helper of Veranda, but not of this version.
        OtherVersion,
        Foreign,
    }
    /// The question of one helper run for the session with this token.
    #[derive(Debug, PartialEq, Eq)]
    pub(super) struct Question {
        pub token: String,
        pub prompt: String,
    }
    impl Question {
        /// `None` if the token is not one of Veranda. A long prompt is cut.
        pub fn encode(&self) -> Option<Vec<u8>> {
            if !token(self.token.as_bytes()) {
                return None;
            }
            let mut end = self.prompt.len().min(MAX_PROMPT);
            while !self.prompt.is_char_boundary(end) {
                end -= 1;
            }
            let mut bytes = MAGIC.to_vec();
            bytes.extend(self.token.as_bytes());
            bytes.push(end as u8);
            bytes.extend(&self.prompt.as_bytes()[..end]);
            Some(bytes)
        }
        /// `Ok(None)` while bytes are missing.
        pub fn decode(bytes: &[u8]) -> Result<Option<Self>, Unread> {
            let known = bytes.len().min(MAGIC.len());
            if bytes[..known] != MAGIC[..known] {
                let name = MAGIC.len() - 1;
                return Err(if bytes.len() > name && bytes[..name] == MAGIC[..name] {
                    Unread::OtherVersion
                } else {
                    Unread::Foreign
                });
            }
            let Some(length) = bytes.get(HEAD - 1) else {
                return Ok(None);
            };
            let end = HEAD + usize::from(*length);
            if bytes.len() < end {
                return Ok(None);
            }
            let session = &bytes[MAGIC.len()..HEAD - 1];
            if bytes.len() > end || !token(session) {
                return Err(Unread::Foreign);
            }
            let text =
                |bytes: &[u8]| String::from_utf8(bytes.to_vec()).map_err(|_| Unread::Foreign);
            Ok(Some(Self {
                token: text(session)?,
                prompt: text(&bytes[HEAD..end])?,
            }))
        }
    }

    pub(super) fn user() -> u32 {
        // SAFETY: it has no arguments and cannot fail.
        unsafe { libc::geteuid() }
    }
    /// The user of the process at the other end.
    pub(super) fn peer(stream: &UnixStream) -> Option<u32> {
        let mut peer = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: both pointers are valid for the size that is given with them.
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut peer as *mut libc::ucred).cast(),
                &mut size,
            )
        };
        (result == 0 && size as usize == std::mem::size_of::<libc::ucred>()).then_some(peer.uid)
    }
    /// No other account can reach what is in this directory.
    pub(super) fn private(directory: &Path, user: u32) -> bool {
        directory.is_absolute()
            && OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(directory)
                .and_then(|directory| directory.metadata())
                .is_ok_and(|found| found.uid() == user && found.mode() & 0o777 == 0o700)
    }
}

#[cfg(test)]
#[path = "askpass_tests.rs"]
mod tests;
