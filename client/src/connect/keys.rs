//! Which key this computer offers to a yard. Only public keys are read: a private key is a path that
//! `ssh` opens, and `ssh-keygen` writes a new one.
use super::tool::{self, Failure};
use crate::connections::{ensure_private_root, StoreLock};
use crate::local_fleet::NativeError;
use crate::ssh;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(8);
const MAX_KEYS: usize = 32;
/// The names that `ssh` itself tries.
const NAMES: [&str; 3] = ["id_ed25519", "id_ecdsa", "id_rsa"];
/// The key that Veranda had made, in its own directory.
const OWN: &str = "id_ed25519";

/// Where the private half is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Holder {
    /// Only the SSH agent has it.
    Agent,
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerKey {
    /// Type and base64, without a comment.
    pub public: String,
    pub fingerprint: String,
    pub holder: Holder,
    /// The SSH agent can use it now. A key in a file that is not there may ask for a passphrase,
    /// which no app can answer.
    pub in_agent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Ready,
    Empty,
    /// None runs, or it does not answer.
    Unavailable,
}

pub struct Keys {
    pub agent: Agent,
    /// In the order of preference.
    pub keys: Vec<ComputerKey>,
}

/// What the yard says about a key, from `access.list`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Active,
    /// The address of the host has changed. The key works again after `init`.
    Stale,
    /// Someone has edited the line in the yard.
    Changed,
    NotListed,
    /// Not read, a status that Veranda does not know, or the yard has keys that the list leaves out.
    Unknown,
}

/// The part of `access.list` that this module needs.
#[derive(Clone, Debug, Default)]
pub struct Listed {
    /// Fingerprint and status, as the owner sent them.
    pub computers: Vec<(String, String)>,
    /// Whether the list names every key that the yard accepts.
    pub complete: bool,
}
impl Listed {
    pub fn access(&self, fingerprint: &str) -> Access {
        let known = self.computers.iter().find(|(key, _)| key == fingerprint);
        match known.map(|(_, status)| status.as_str()) {
            Some("active") => Access::Active,
            Some("stale") => Access::Stale,
            Some("changed") => Access::Changed,
            None if self.complete => Access::NotListed,
            _ => Access::Unknown,
        }
    }
}

impl Keys {
    /// The key to offer: one that the yard accepts already, else the first.
    pub fn offered(&self, listed: Option<&Listed>) -> Option<&ComputerKey> {
        let active = |key: &&ComputerKey| {
            listed.is_some_and(|listed| listed.access(&key.fingerprint) == Access::Active)
        };
        self.keys.iter().find(active).or(self.keys.first())
    }

    /// Asks the agent and looks at the usual public keys. `own` is the directory of Veranda.
    pub(crate) fn find(own: &Path) -> Self {
        let ssh = std::env::home_dir()
            .filter(|home| home.is_absolute())
            .map(|home| home.join(".ssh"));
        let mut listing = Command::new("ssh-add");
        listing.arg("-L");
        Self::from(own, ssh.as_deref(), listing)
    }

    pub(super) fn from(own: &Path, ssh: Option<&Path>, mut listing: Command) -> Self {
        let mut keys: Vec<ComputerKey> = vec![];
        let ran = tool::run(&mut listing, None, LIMIT);
        let agent = match &ran {
            Ok(ran) if ran.code == Some(0) => Agent::Ready,
            Ok(ran) if ran.code == Some(1) => Agent::Empty,
            _ => Agent::Unavailable,
        };
        if let (Agent::Ready, Ok(ran)) = (agent, &ran) {
            for line in ran.text().lines().take(MAX_KEYS) {
                keys.extend(known(line, Holder::Agent, true));
            }
        }
        let own = std::iter::once(own.join(OWN));
        let usual = ssh
            .into_iter()
            .flat_map(|directory| NAMES.map(|name| directory.join(name)));
        for private in own.chain(usual) {
            // Whether it is there, not what is in it.
            if !private.is_file() {
                continue;
            }
            let Some(key) = read(&private.with_extension("pub"))
                .and_then(|line| known(&line, Holder::File(private), false))
            else {
                continue;
            };
            match keys.iter_mut().find(|other| other.public == key.public) {
                // `ssh` asks the agent for it first and can still use the file later.
                Some(other) => other.holder = key.holder,
                None => keys.push(key),
            }
        }
        Self { agent, keys }
    }
}

/// None for a certificate, a key of a token or a line that is no key.
fn known(line: &str, holder: Holder, in_agent: bool) -> Option<ComputerKey> {
    let mut fields = line.split_whitespace();
    let public = format!("{} {}", fields.next()?, fields.next()?);
    ssh::validate_key(&public).ok()?;
    Some(ComputerKey {
        fingerprint: ssh::fingerprint(&public).ok()?,
        public,
        holder,
        in_agent,
    })
}

fn read(file: &Path) -> Option<String> {
    if !file.is_file() {
        return None;
    }
    let mut text = String::new();
    let file = std::fs::File::open(file).ok()?;
    file.take(16 * 1024).read_to_string(&mut text).ok()?;
    Some(text)
}

/// A public key that the user copied from another device: its fingerprint, to compare there.
pub fn pasted(text: &str) -> Result<(String, String), NativeError> {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let key = match (lines.next(), lines.next()) {
        (Some(line), None) => known(line, Holder::Agent, false),
        _ => None,
    };
    key.map(|key| (key.public, key.fingerprint)).ok_or_else(|| {
        NativeError::new(
            "public_key_invalid",
            "This is not one public SSH key. Copy the line that starts with ssh-ed25519, ecdsa-sha2 or ssh-rsa.",
        )
    })
}

/// Makes the key of Veranda, without a passphrase, readable only by this user. An existing one stays.
pub(crate) fn create(own: &Path) -> Result<ComputerKey, NativeError> {
    ensure_private_root(own)?;
    let _lock = StoreLock::acquire(own)?;
    let private = own.join(OWN);
    let failed = || {
        NativeError::new(
            "key_not_created",
            "Veranda could not create an SSH key. Check that the OpenSSH client tools are installed.",
        )
    };
    if !private.exists() {
        let mut command = Command::new("ssh-keygen");
        command
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "veranda", "-f"])
            .arg(&private);
        match tool::run(&mut command, None, LIMIT) {
            Ok(ran) if ran.code == Some(0) => {}
            Ok(_) | Err(Failure::NotStarted | Failure::TimedOut) => return Err(failed()),
        }
    }
    read(&private.with_extension("pub"))
        .and_then(|line| known(&line, Holder::File(private), false))
        .ok_or_else(failed)
}

/// A label that `access add` takes, from the name of a computer.
pub fn label(name: &str) -> String {
    let label: String = name
        .chars()
        .map(|character| match character {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '-' | '@' => character,
            _ => '-',
        })
        .take(64)
        .collect();
    if label.bytes().any(|byte| byte.is_ascii_alphanumeric()) {
        label
    } else {
        "computer".into()
    }
}

/// The name of this computer, for the label. The user can change it before the plan.
pub fn computer_name() -> String {
    #[cfg(unix)]
    {
        let mut name = [0u8; 256];
        // SAFETY: the buffer has the given length and is one byte longer than what may be written.
        let result = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) };
        let end = name.iter().position(|byte| *byte == 0).unwrap_or(0);
        label(if result == 0 {
            std::str::from_utf8(&name[..end]).unwrap_or("")
        } else {
            ""
        })
    }
    #[cfg(not(unix))]
    label(&std::env::var("COMPUTERNAME").unwrap_or_default())
}
