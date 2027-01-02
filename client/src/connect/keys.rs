//! Which key this computer offers to a yard. Only public keys are read: a private key is a path that
//! `ssh` opens, and `ssh-keygen` writes a new one.
use super::tool::{self, After};
use crate::connections::{check_private_dir, ensure_private_root, lock_private_root};
use crate::local_fleet::NativeError;
use crate::protected::Secret;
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
const DIRECTORY: &str = "key";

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
    /// It has more keys than Veranda reads.
    TooMany,
    /// None runs, or it does not answer.
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct Keys {
    pub agent: Agent,
    /// In the order of preference.
    pub keys: Vec<ComputerKey>,
    /// The fingerprint of the key that Veranda made. It has no passphrase.
    pub made: Option<String>,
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
    pub fn of(access: &crate::access::Access) -> Self {
        let computers = access.computers.iter();
        let fact = |one: &crate::access::Computer| {
            (one.fingerprint.clone(), one.status.as_str().to_owned())
        };
        Self {
            computers: computers.map(fact).collect(),
            complete: access.complete(),
        }
    }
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
    /// The key with this fingerprint, if it is here.
    pub fn get(&self, fingerprint: &str) -> Option<&ComputerKey> {
        self.keys.iter().find(|key| key.fingerprint == fingerprint)
    }
    pub(super) fn has(&self, fingerprint: &str) -> bool {
        self.keys.iter().any(|key| key.fingerprint == fingerprint)
    }
    /// Whether a login can use it as far as this computer knows. Another key in a file may ask for a
    /// passphrase.
    pub(super) fn usable(&self, fingerprint: &str) -> bool {
        self.made.as_deref() == Some(fingerprint)
            || self
                .keys
                .iter()
                .any(|key| key.in_agent && key.fingerprint == fingerprint)
    }
    /// A key that is usable: one that the yard accepts already, else the first.
    pub(super) fn any_usable(&self, listed: Option<&Listed>) -> Option<&ComputerKey> {
        let mut others = self.keys.iter().filter(|key| self.usable(&key.fingerprint));
        let first = others.clone().next();
        let active = others.find(|key| {
            listed.is_some_and(|listed| listed.access(&key.fingerprint) == Access::Active)
        });
        active.or(first)
    }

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
        let ran = tool::run(&mut listing, None, LIMIT, After::Leave);
        let agent = match &ran {
            Ok(ran) if ran.code == Some(0) && ran.text().lines().count() > MAX_KEYS => {
                Agent::TooMany
            }
            Ok(ran) if ran.code == Some(0) => Agent::Ready,
            Ok(ran) if ran.code == Some(1) => Agent::Empty,
            _ => Agent::Unavailable,
        };
        if let (Agent::Ready | Agent::TooMany, Ok(ran)) = (agent, &ran) {
            for line in ran.text().lines().take(MAX_KEYS) {
                keys.extend(known(line, Holder::Agent, true));
            }
        }
        let usual = ssh
            .into_iter()
            .flat_map(|directory| NAMES.map(|name| directory.join(name)));
        let usual = usual.filter_map(|private| {
            // Whether it is there, not what is in it.
            private.is_file().then_some(())?;
            known(
                &read(&private.with_extension("pub"))?,
                Holder::File(private),
                false,
            )
        });
        let made = made_before(&own.join(DIRECTORY)).ok();
        let print = made.as_ref().map(|key| key.fingerprint.clone());
        for key in made.into_iter().chain(usual) {
            match keys.iter_mut().find(|other| other.public == key.public) {
                // `ssh` asks the agent for it first and can still use the file later.
                Some(other) => other.holder = key.holder,
                None => keys.push(key),
            }
        }
        Self {
            agent,
            keys,
            made: print,
        }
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

/// On Unix the metadata tells it.
#[cfg(not(windows))]
fn single(_file: &std::fs::File) -> bool {
    true
}
#[cfg(windows)]
fn single(file: &std::fs::File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    // SAFETY: the handle is open, and the structure is plain data that the call fills.
    unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) != 0
            && info.nNumberOfLinks == 1
    }
}

/// The first line of a file of this user, if that is a public key. A link is not followed: it could
/// lead to a private key. Until the line has proved to be a public key it is overwritten after use.
fn read(file: &Path) -> Option<String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Opening a FIFO would wait for its other end.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file = options.open(file).ok()?;
    let metadata = file.metadata().ok()?;
    // Through a symbolic link of Windows this is the link itself. A second name could be that of a
    // private key, so nothing is read then.
    if !own_file(&metadata, 0, 0) || !single(&file) {
        return None;
    }
    let mut text = Secret::new(vec![0; 16 * 1024]);
    let mut len = 0;
    while len < text.len() {
        match file.read(&mut text.expose_mut()[len..]).ok()? {
            0 => break,
            count => len += count,
        }
    }
    let line = text.expose()[..len].split(|byte| *byte == b'\n').next()?;
    let line = std::str::from_utf8(line).ok()?;
    let mut fields = line.split_ascii_whitespace();
    let (kind, key) = (fields.next()?, fields.next()?);
    // The rest of the line is a comment, which can be anything.
    ssh::public_key(kind, key).then(|| format!("{kind} {key}"))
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
            "This is not one public SSH key. Copy the whole line of the public key from the other device.",
        )
    })
}

/// Makes the key of Veranda, without a passphrase, readable only by this user. An existing one stays.
/// Both halves are made in a new directory, which then gets its name at once. That never replaces
/// something, because a directory with files in it cannot be replaced.
pub(crate) fn create(own: &Path) -> Result<ComputerKey, NativeError> {
    let _lock = lock_private_root(own)?;
    let failed = || {
        NativeError::new(
            "key_not_created",
            "Veranda could not create an SSH key. Check that the OpenSSH client tools are installed.",
        )
    };
    let place = own.join(DIRECTORY);
    if std::fs::symlink_metadata(&place).is_err() {
        let new = own.join(format!("{DIRECTORY}-{}.new", super::route::random()?));
        ensure_private_root(&new)?;
        let made = make(&new.join(OWN))
            .and_then(|()| std::fs::rename(&new, &place).ok())
            .ok_or_else(failed);
        if made.is_err() {
            let _ = std::fs::remove_file(new.join(OWN));
            let _ = std::fs::remove_file(new.join(OWN).with_extension("pub"));
            let _ = std::fs::remove_dir(&new);
        }
        made?;
    }
    made_before(&place)
}
/// The key of Veranda, if the directory has all that [`create`] publishes and nobody else can change
/// it. Of the private half only the metadata is looked at.
fn made_before(place: &Path) -> Result<ComputerKey, NativeError> {
    let private = place.join(OWN);
    let public = private.with_extension("pub");
    let complete = check_private_dir(place).is_ok()
        && std::fs::symlink_metadata(&private).is_ok_and(|file| own_file(&file, 0o400, 0o177))
        && std::fs::symlink_metadata(&public).is_ok_and(|file| own_file(&file, 0o400, 0o022));
    complete
        .then(|| read(&public))
        .flatten()
        .filter(|line| line.starts_with("ssh-ed25519 "))
        .and_then(|line| known(&line, Holder::File(private), false))
        .ok_or_else(|| {
            NativeError::new(
                "key_incomplete",
                format!(
                    "The SSH key of Veranda in {} is incomplete or was changed. Veranda leaves it as it is. Move this directory away to make a new key.",
                    place.display()
                ),
            )
        })
}
/// A regular file of this user under one name only, with all of the required permissions and none of
/// the forbidden ones.
fn own_file(file: &std::fs::Metadata, required: u32, forbidden: u32) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: the call has no conditions.
        let user = unsafe { libc::geteuid() };
        file.is_file()
            && file.uid() == user
            && file.nlink() == 1
            && file.mode() & (required | forbidden | 0o7000) == required
    }
    #[cfg(not(unix))]
    {
        let _ = (required, forbidden);
        file.is_file()
    }
}
fn make(private: &Path) -> Option<()> {
    let mut command = Command::new("ssh-keygen");
    command
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "veranda", "-f"])
        .arg(private);
    let ran = tool::run(&mut command, None, LIMIT, After::Leave).ok()?;
    let made = ran.code == Some(0) && private.is_file();
    let public = read(&private.with_extension("pub"))?;
    (made && known(&public, Holder::Agent, false).is_some()).then_some(())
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
