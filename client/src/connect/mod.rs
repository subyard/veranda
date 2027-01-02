//! Connects a yard to an app on this computer: Herdr over SSH, Orca with a pairing link.
//!
//! Every call that changes something changes one thing and is made by the user: a plan for the key,
//! the files of Veranda, one machine of Herdr or one server of Orca. Nothing here replaces or
//! removes an entry on its own. All calls block, so they run off the thread of the window.
pub mod checks;
pub mod herdr;
pub mod keys;
pub mod open;
pub mod orca;
pub mod route;
mod tool;

use crate::local_fleet::{LocalOwnerHost, LocalYard, NativeError, YardKey};
use crate::ssh;
use serde::Deserialize;

/// Which yard an entry is for, whoever connects to its host. A yard that was created anew has the
/// same name. It can have the same key too; then Herdr does not connect the old entry any more and the ID
/// of its service is another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YardRef {
    host: String,
    yard: YardKey,
    name: String,
    /// The yards of the host now. One of them can have had this name before.
    present: Vec<YardKey>,
}
impl YardRef {
    pub fn new(host: &LocalOwnerHost, yard: &LocalYard) -> Self {
        Self {
            host: host.id.clone(),
            yard: yard.key(),
            name: yard.name.clone(),
            present: host.yards.iter().map(LocalYard::key).collect(),
        }
    }
}

/// Whether an app can be reached at all, from `resource.list` only: the state of a yard in the
/// inventory is free text. Without it neither a check nor a connection makes sense, and connecting
/// would start what the user turned off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Running {
    Yes,
    YardStopped,
    AppOff,
    #[default]
    Unknown,
}
impl Running {
    /// `running` of the list, None if it was not read, and the `state` of the resource in it.
    pub fn of(yard: Option<bool>, app: Option<&str>) -> Self {
        match (yard, app) {
            (Some(false), _) => Self::YardStopped,
            (Some(true), Some("up")) => Self::Yes,
            (Some(true), Some("down" | "absent")) => Self::AppOff,
            _ => Self::Unknown,
        }
    }
}

/// The SSH endpoint of a yard as its host reports it (`session.prepare`, kind `ssh`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub user: String,
    /// On the loopback address of the host.
    pub port: u16,
    pub host_key: String,
    pub fingerprint: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Prepared {
    schema_version: u32,
    kind: String,
    scope: String,
    yard_name: String,
    ssh: Target,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    dev_user: String,
    address: String,
    port: u16,
    host_key: String,
    host_key_fingerprint: String,
}

impl Prepared {
    pub(crate) fn accept(self, yard: &str) -> Result<Endpoint, NativeError> {
        let target = self.ssh;
        let valid = self.schema_version == 1
            && self.kind == "ssh"
            && self.scope == "yard"
            && self.yard_name == yard
            && crate::local_fleet::safe_name(&target.dev_user)
            && target.address == "127.0.0.1"
            && target.port != 0
            && target.host_key.starts_with("ssh-ed25519 ")
            // One key and nothing after it. `ssh-keygen` would read only the first line.
            && ssh::validate_key(&target.host_key).is_ok()
            && ssh::fingerprint(&target.host_key)? == target.host_key_fingerprint;
        if !valid {
            return Err(crate::transport::invalid());
        }
        Ok(Endpoint {
            user: target.dev_user,
            port: target.port,
            host_key: target.host_key,
            fingerprint: target.host_key_fingerprint,
        })
    }
}

/// What a phone or another computer needs to reach the yard over SSH. Nothing of it is secret. Its
/// public key has to be let in first: [`keys::pasted`] and `Client::plan_access_add`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherDevice {
    /// The server to go through, as it was entered here; None if the yard is on this computer.
    pub through: Option<String>,
    pub endpoint: Endpoint,
}

/// What [`valid_name`] takes.
pub const NAME_FORM: &str = "Use at most 32 characters: small letters, digits, dots, dashes and underscores, with a letter or digit first.";
/// A name that Herdr accepts for a machine. The same form is used for a server of Orca.
pub fn valid_name(name: &str) -> bool {
    name.len() <= 32
        && name
            .bytes()
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
}

fn not_supported() -> NativeError {
    NativeError::new(
        "app_connect_unsupported",
        "Veranda cannot connect this app on this system yet.",
    )
}

#[cfg(all(test, target_os = "linux"))]
#[path = "tests.rs"]
pub(crate) mod tests;
