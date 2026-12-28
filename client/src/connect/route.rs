//! The SSH way from this computer to a yard, in files that only Veranda writes.
//!
//! `~/.ssh/config` is neither read nor changed: Herdr takes the whole command, `ssh -F` with the file
//! of Veranda. So the names in it exist for nobody else, and Orca, which lists every `Host` of the
//! user's file as a server, does not see them.
use super::keys::{ComputerKey, Holder};
use super::tool::{self, Failure};
use super::{Endpoint, YardRef};
use crate::connections::{
    atomic_private_replace, ensure_private_root, read_private_store_file, StoreLock,
};
use crate::local_fleet::{NativeError, YardKey};
use crate::sessions::ssh_config_path;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const ENTRIES: &str = "yards.json";
const CONFIG: &str = "ssh_config";
const KNOWN_HOSTS: &str = "known_hosts";
const LIMIT: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 1024;
/// Two hops, each with its own limit in the configuration.
const LOGIN: Duration = Duration::from_secs(25);

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    schema_version: u32,
    yards: Vec<Entry>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    host: String,
    yard: YardKey,
    name: String,
    ssh: Option<Way>,
    orca: Option<Server>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Way {
    /// Stays the same for as long as the entry lives, because Herdr keeps it.
    alias: String,
    user: String,
    port: u16,
    host_key: String,
    /// Of the key that is offered.
    fingerprint: String,
    holder: Holder,
    /// Goes through the server, over its pinned connection.
    proxy: Option<String>,
}

/// A server that Veranda added to Orca.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Server {
    pub id: String,
    pub name: String,
}

/// What a yard accepted or refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Login {
    /// The key was accepted. `core` is the ID of the Herdr service, if it told one.
    Accepted {
        core: Option<String>,
    },
    /// The key was accepted, but the yard has no Herdr.
    NoHerdr,
    KeyRefused,
    /// Something answers at the address with another key than the host reported.
    OtherHostKey,
    /// Nothing answers at the address of the yard.
    Unreachable,
    /// The way ends at the server.
    ServerRefused,
    Unknown,
}

/// The prepared way to one yard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    config: PathBuf,
    alias: String,
    user: String,
    fingerprint: String,
    /// What Herdr runs and shows as the target of the machine.
    via: String,
    /// The same for the earlier yards of this name, which are gone.
    earlier: Vec<String>,
}

/// The files of Veranda for the apps of this computer.
#[derive(Clone, Debug)]
pub struct Routes {
    directory: PathBuf,
}

impl Routes {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self { directory }
    }
    pub(crate) fn directory(&self) -> &Path {
        &self.directory
    }

    fn read(&self) -> Result<Vec<Entry>, NativeError> {
        let bytes = read_private_store_file(&self.directory, ENTRIES, LIMIT)?;
        if bytes.is_empty() {
            return Ok(vec![]);
        }
        let document: Document = serde_json::from_slice(&bytes).map_err(|_| damaged())?;
        if document.schema_version != 1 || document.yards.len() > MAX_ENTRIES {
            return Err(damaged());
        }
        Ok(document.yards)
    }

    /// Changes the entries under a lock and writes every file anew, each at once.
    fn change<T>(
        &self,
        change: impl FnOnce(&mut Vec<Entry>) -> Result<T, NativeError>,
    ) -> Result<T, NativeError> {
        ensure_private_root(&self.directory)?;
        let _lock = StoreLock::acquire(&self.directory)?;
        let mut yards = self.read()?;
        let result = change(&mut yards)?;
        yards.retain(|entry| entry.ssh.is_some() || entry.orca.is_some());
        if yards.len() > MAX_ENTRIES {
            return Err(damaged());
        }
        let (mut hosts, mut config) = (String::new(), String::new());
        for way in yards.iter().filter_map(|entry| entry.ssh.as_ref()) {
            hosts += &format!("{} {}\n", host_alias(&way.alias), way.host_key);
            config += &self.section(way)?;
        }
        let document = Document {
            schema_version: 1,
            yards,
        };
        let text = serde_json::to_vec_pretty(&document).map_err(|_| damaged())?;
        // The key of a host is there before something needs it.
        atomic_private_replace(&self.directory.join(KNOWN_HOSTS), hosts.as_bytes())?;
        atomic_private_replace(&self.directory.join(CONFIG), config.as_bytes())?;
        atomic_private_replace(&self.directory.join(ENTRIES), &text)?;
        Ok(result)
    }

    fn section(&self, way: &Way) -> Result<String, NativeError> {
        let identity = match &way.holder {
            Holder::File(path) => path.clone(),
            // With the public half `ssh` asks the agent for this key and offers no other.
            Holder::Agent => self.public_file(&way.alias),
        };
        let mut lines = vec![
            format!("Match originalhost {}", way.alias),
            "HostName 127.0.0.1".into(),
            format!("Port {}", way.port),
            format!("User {}", way.user),
            format!("IdentityFile {}", ssh_config_path(&identity)?),
            "IdentitiesOnly yes".into(),
            format!("HostKeyAlias {}", host_alias(&way.alias)),
            "HostKeyAlgorithms ssh-ed25519".into(),
            format!(
                "UserKnownHostsFile {}",
                ssh_config_path(&self.directory.join(KNOWN_HOSTS))?
            ),
            "GlobalKnownHostsFile none".into(),
            "StrictHostKeyChecking yes".into(),
            "UpdateHostKeys no".into(),
            "VerifyHostKeyDNS no".into(),
            "BatchMode yes".into(),
            "PreferredAuthentications publickey".into(),
            "ForwardAgent no".into(),
            "ConnectTimeout 10".into(),
            "ServerAliveInterval 15".into(),
            "ServerAliveCountMax 3".into(),
        ];
        if let Some(proxy) = &way.proxy {
            lines.push(format!("ProxyCommand {proxy}"));
        }
        Ok(lines.join("\n  ") + "\n")
    }
    fn public_file(&self, alias: &str) -> PathBuf {
        self.directory.join(format!("{alias}.pub"))
    }

    /// Creates or renews the entry of a yard. Herdr is not told.
    pub(crate) fn put(
        &self,
        yard: &YardRef,
        endpoint: &Endpoint,
        key: &ComputerKey,
        proxy: Option<String>,
    ) -> Result<Route, NativeError> {
        self.via("")?;
        let alias = self.change(|yards| {
            let entry = entry(yards, yard);
            let alias = match &entry.ssh {
                Some(way) => way.alias.clone(),
                None => new_alias()?,
            };
            if key.holder == Holder::Agent {
                let line = format!("{}\n", key.public);
                atomic_private_replace(&self.public_file(&alias), line.as_bytes())?;
            }
            entry.ssh = Some(Way {
                alias: alias.clone(),
                user: endpoint.user.clone(),
                port: endpoint.port,
                host_key: endpoint.host_key.clone(),
                fingerprint: key.fingerprint.clone(),
                holder: key.holder.clone(),
                proxy,
            });
            Ok(alias)
        })?;
        self.route(yard)?
            .filter(|route| route.alias == alias)
            .ok_or_else(damaged)
    }

    /// The prepared way; None before the first `Client::prepare_route`.
    pub fn route(&self, yard: &YardRef) -> Result<Option<Route>, NativeError> {
        let yards = self.read()?;
        let earlier = yards
            .iter()
            .filter(|entry| earlier(entry, yard))
            .filter_map(|entry| Some(self.via(&entry.ssh.as_ref()?.alias)))
            .collect::<Result<_, _>>()?;
        let way = yards
            .iter()
            .find(|entry| same(entry, yard))
            .and_then(|entry| entry.ssh.as_ref());
        way.map(|way| {
            Ok(Route {
                config: self.directory.join(CONFIG),
                alias: way.alias.clone(),
                user: way.user.clone(),
                fingerprint: way.fingerprint.clone(),
                via: self.via(&way.alias)?,
                earlier,
            })
        })
        .transpose()
    }

    /// Removes the way to this yard. A machine that Herdr still has for it stops working.
    pub fn forget_route(&self, yard: &YardRef) -> Result<(), NativeError> {
        self.forget(|entry| same(entry, yard), true, false)
    }
    /// Removes everything about the earlier yards of this name.
    pub fn forget_earlier(&self, yard: &YardRef) -> Result<(), NativeError> {
        self.forget(|entry| earlier(entry, yard), true, true)
    }
    fn forget(
        &self,
        chosen: impl Fn(&Entry) -> bool,
        ssh: bool,
        orca: bool,
    ) -> Result<(), NativeError> {
        if !self.read()?.iter().any(&chosen) {
            return Ok(());
        }
        let aliases = self.change(|yards| {
            let mut aliases = vec![];
            for entry in yards.iter_mut().filter(|entry| chosen(entry)) {
                if ssh {
                    aliases.extend(entry.ssh.take().map(|way| way.alias));
                }
                if orca {
                    entry.orca = None;
                }
            }
            Ok(aliases)
        })?;
        for alias in aliases {
            // Only a public key, and nothing refers to it any more.
            let _ = std::fs::remove_file(self.public_file(&alias));
        }
        Ok(())
    }

    /// The server that Veranda added to Orca for this yard.
    pub fn orca(&self, yard: &YardRef) -> Result<Option<Server>, NativeError> {
        let yards = self.read()?;
        let entry = yards.into_iter().find(|entry| same(entry, yard));
        Ok(entry.and_then(|entry| entry.orca))
    }
    /// The same for the earlier yards of this name.
    pub fn earlier_orca(&self, yard: &YardRef) -> Result<Vec<Server>, NativeError> {
        let yards = self.read()?.into_iter();
        Ok(yards
            .filter(|entry| earlier(entry, yard))
            .filter_map(|entry| entry.orca)
            .collect())
    }
    pub(crate) fn set_orca(
        &self,
        yard: &YardRef,
        server: Option<Server>,
    ) -> Result<(), NativeError> {
        self.change(|yards| {
            entry(yards, yard).orca = server;
            Ok(())
        })
    }

    /// Herdr splits or evaluates the command itself, and how it treats quotes was not tried, so a
    /// path that needs them is refused.
    fn via(&self, alias: &str) -> Result<String, NativeError> {
        let config = self.directory.join(CONFIG);
        let plain = config.to_str().filter(|path| {
            path.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
        });
        plain
            .map(|path| format!("ssh -F {path} -T {alias}"))
            .ok_or_else(|| {
                NativeError::new(
                    "app_path_unsupported",
                    "The data directory of Veranda has a space or a special character in its path, which Herdr may not understand. Move it and try again.",
                )
            })
    }
}

fn same(entry: &Entry, yard: &YardRef) -> bool {
    entry.host == yard.host && entry.yard == yard.yard
}
/// The yard had this name, and its host has it no more.
fn earlier(entry: &Entry, yard: &YardRef) -> bool {
    entry.host == yard.host && entry.name == yard.name && !yard.present.contains(&entry.yard)
}
fn entry<'a>(yards: &'a mut Vec<Entry>, yard: &YardRef) -> &'a mut Entry {
    let at = yards.iter().position(|entry| same(entry, yard));
    let at = at.unwrap_or_else(|| {
        yards.push(Entry {
            host: yard.host.clone(),
            yard: yard.yard.clone(),
            name: String::new(),
            ssh: None,
            orca: None,
        });
        yards.len() - 1
    });
    yards[at].name = yard.name.clone();
    &mut yards[at]
}
fn host_alias(alias: &str) -> String {
    format!("{alias}-key")
}
fn new_alias() -> Result<String, NativeError> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|_| damaged())?;
    let id: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("veranda-{id}"))
}
fn damaged() -> NativeError {
    NativeError::new(
        "app_entries_invalid",
        "Veranda could not read or update its own list of connected yards.",
    )
}

impl Route {
    pub fn via(&self) -> &str {
        &self.via
    }
    /// The fingerprint of the key that it offers.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub(super) fn is_earlier(&self, target: &str) -> bool {
        self.earlier.iter().any(|via| via == target)
    }

    /// Logs in once and asks for the Herdr service of the yard, which changes nothing.
    pub fn login(&self) -> Login {
        self.login_by(Command::new("ssh"), LOGIN)
    }
    pub(super) fn login_by(&self, mut ssh: Command, limit: Duration) -> Login {
        #[derive(Deserialize)]
        struct Status {
            core: Core,
        }
        #[derive(Deserialize)]
        struct Core {
            id: String,
        }
        ssh.arg("-F")
            .arg(&self.config)
            .args(["-T", &self.alias])
            .arg("~/.local/bin/herdr-core server status --json")
            .env("LC_ALL", "C")
            .env("SSH_ASKPASS_REQUIRE", "never");
        let ran = match tool::run(&mut ssh, None, limit) {
            Ok(ran) => ran,
            Err(Failure::NotStarted | Failure::TimedOut) => return Login::Unknown,
        };
        match ran.code {
            // The status of `ssh` itself. Everything else comes from the yard.
            Some(255) | None => {
                self.failure(std::str::from_utf8(ran.errors.expose()).unwrap_or(""))
            }
            Some(127) => Login::NoHerdr,
            _ => Login::Accepted {
                core: ran
                    .json::<Status>()
                    .map(|status| status.core.id)
                    .filter(|id| crate::transport::identity(id)),
            },
        }
    }
    /// Reads the fixed phrases of OpenSSH. The messages of the hop through the server are among them.
    fn failure(&self, text: &str) -> Login {
        let says = |phrase: &str| text.contains(phrase);
        let host = host_alias(&self.alias);
        if says(&format!("host key is known for {host} "))
            || says(&format!("Host key for {host} has changed"))
        {
            Login::OtherHostKey
        } else if says("open failed: connect failed")
            || says("connect to host 127.0.0.1 port") && !says("UNKNOWN port")
        {
            Login::Unreachable
        } else if says("UNKNOWN port") {
            Login::ServerRefused
        } else if says(&format!("{}@127.0.0.1: Permission denied", self.user)) {
            Login::KeyRefused
        } else {
            Login::Unknown
        }
    }
}
