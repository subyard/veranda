//! The SSH way from this computer to a yard, in files that only Veranda writes.
//!
//! Every yard has a directory of its own, `host-HOST/id-YARD/`. Its `ssh_config` is the only file that
//! counts: it holds the record of Veranda as comments and, made from that record, what `ssh` reads.
//! So one atomic replacement publishes both. It names a known_hosts file and a public key file that
//! have the fingerprint of their key in their names and are never changed. An interrupted change
//! therefore leaves the old way whole; files that nothing names are removed later.
//!
//! `~/.ssh/config` is neither read nor changed: Herdr takes the whole command, `ssh -F` with the file
//! of Veranda. So the names in it exist for nobody else, and Orca, which lists every `Host` of the
//! user's file as a server, does not see them.
use super::herdr::Machine;
use super::keys::{ComputerKey, Holder};
use super::tool::{self, After, Failure};
use super::{Endpoint, YardRef};
use crate::connections::{
    atomic_private_replace, ensure_private_root, read_private_store_file, StoreLock, Through,
};
use crate::local_fleet::{safe_name, NativeError, YardKey};
use crate::sessions::{display_command, ssh_config_path};
use crate::ssh;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const CONFIG: &str = "ssh_config";
const KNOWN_HOSTS: &str = "known_hosts-";
const PUBLIC_KEY: &str = "key-";
/// Before a line of the record. `ssh` takes it as a comment.
const RECORD: &str = "#: ";
const LIMIT: usize = 64 * 1024;
/// Two hops, each with its own limit in the configuration.
const LOGIN: Duration = Duration::from_secs(25);

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    schema_version: u32,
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
    host_fingerprint: String,
    /// The key that is offered.
    public: String,
    fingerprint: String,
    holder: Holder,
    /// The server to go through, over its pinned connection.
    through: Option<Through>,
}
impl Way {
    fn valid(&self) -> bool {
        self.alias
            .strip_prefix("veranda-")
            .is_some_and(|id| id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
            && safe_name(&self.user)
            && self.port != 0
            && ssh::validate_key(&self.host_key).is_ok()
            && ssh::valid_fingerprint(&self.host_fingerprint)
            && ssh::validate_key(&self.public).is_ok()
            && ssh::valid_fingerprint(&self.fingerprint)
    }
    fn known_hosts(&self) -> String {
        file_name(KNOWN_HOSTS, &self.host_fingerprint)
    }
    fn public_key(&self) -> String {
        file_name(PUBLIC_KEY, &self.fingerprint) + ".pub"
    }
}
/// The fingerprint is the SHA-256 of the key, which is all that varies in such a file.
fn file_name(kind: &str, fingerprint: &str) -> String {
    let hash = fingerprint.trim_start_matches("SHA256:");
    format!("{kind}{}", hash.replace('+', "-").replace('/', "_"))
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

    fn host(&self, host: &str) -> Result<PathBuf, NativeError> {
        Ok(self.directory.join(plain(format!("host-{host}"))?))
    }
    fn yard(&self, host: &str, yard: &YardKey) -> Result<PathBuf, NativeError> {
        let name = match yard {
            YardKey::Id(id) => format!("id-{id}"),
            YardKey::Name(name) => format!("name-{name}"),
        };
        Ok(self.host(host)?.join(plain(name)?))
    }

    fn read(&self, directory: &Path) -> Result<Option<Entry>, NativeError> {
        let bytes = read_private_store_file(directory, CONFIG, LIMIT as u64)?;
        if bytes.is_empty() {
            return Ok(None);
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| damaged())?;
        let record: String = text
            .lines()
            .map_while(|line| line.strip_prefix(RECORD))
            .collect();
        let entry: Entry = serde_json::from_str(&record).map_err(|_| damaged())?;
        let valid = entry.schema_version == 1
            && self.yard(&entry.host, &entry.yard)? == directory
            && entry.ssh.as_ref().is_none_or(Way::valid);
        valid.then_some(Some(entry)).ok_or_else(damaged)
    }
    fn find(&self, yard: &YardRef) -> Result<Option<Entry>, NativeError> {
        self.read(&self.yard(&yard.host, &yard.yard)?)
    }
    /// The entries of yards that had this name and that the host has no more. One that cannot be
    /// read is left out, because nothing proves what it was.
    fn earlier(&self, yard: &YardRef) -> Result<Vec<Entry>, NativeError> {
        let Ok(directories) = std::fs::read_dir(self.host(&yard.host)?) else {
            return Ok(vec![]);
        };
        let mut found: Vec<Entry> = directories
            .filter_map(|directory| self.read(&directory.ok()?.path()).ok()?)
            .filter(|entry| entry.name == yard.name && !yard.present.contains(&entry.yard))
            .collect();
        found.sort_by(|one, other| one.yard_text().cmp(other.yard_text()));
        Ok(found)
    }

    /// Changes one entry under the lock.
    fn change(
        &self,
        host: &str,
        yard: &YardKey,
        change: impl FnOnce(&mut Entry) -> Result<(), NativeError>,
    ) -> Result<(), NativeError> {
        let directory = self.yard(host, yard)?;
        ensure_private_root(&self.directory)?;
        let _lock = StoreLock::acquire(&self.directory)?;
        let mut entry = self.read(&directory)?.unwrap_or_else(|| Entry {
            schema_version: 1,
            host: host.into(),
            yard: yard.clone(),
            name: String::new(),
            ssh: None,
            orca: None,
        });
        change(&mut entry)?;
        if entry.ssh.is_some() || entry.orca.is_some() {
            self.publish(&directory, &entry)
        } else {
            withdraw(&directory)
        }
    }

    /// The configuration comes last. Until then the old one holds, with the files that it names.
    fn publish(&self, directory: &Path, entry: &Entry) -> Result<(), NativeError> {
        let text = self.render(directory, entry)?;
        if text.len() > LIMIT {
            return Err(damaged());
        }
        ensure_private_root(directory)?;
        let mut named = vec![];
        if let Some(way) = &entry.ssh {
            let line = format!("{} {}\n", host_alias(&way.alias), way.host_key);
            write_once(directory, &way.known_hosts(), &line)?;
            named.push(way.known_hosts());
            if way.holder == Holder::Agent {
                write_once(directory, &way.public_key(), &format!("{}\n", way.public))?;
                named.push(way.public_key());
            }
        }
        atomic_private_replace(&directory.join(CONFIG), text.as_bytes())?;
        clean(directory, &named);
        Ok(())
    }

    fn render(&self, directory: &Path, entry: &Entry) -> Result<String, NativeError> {
        let record = serde_json::to_string_pretty(entry).map_err(|_| damaged())?;
        let mut text: String = record
            .lines()
            .map(|line| format!("{RECORD}{line}\n"))
            .collect();
        let Some(way) = &entry.ssh else {
            return Ok(text);
        };
        let identity = match &way.holder {
            Holder::File(path) => path.clone(),
            // With the public half `ssh` asks the agent for this key and offers no other.
            Holder::Agent => directory.join(way.public_key()),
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
                ssh_config_path(&directory.join(way.known_hosts()))?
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
        if let Some(through) = &way.through {
            let store = self.directory.parent().ok_or_else(damaged)?;
            let command = display_command(&through.command(store, way.port)?)?;
            lines.push(format!("ProxyCommand {}", command.replace('%', "%%")));
        }
        text += &(lines.join("\n  ") + "\n");
        Ok(text)
    }

    /// Creates or renews the entry of a yard. Herdr is not told.
    pub(crate) fn put(
        &self,
        yard: &YardRef,
        endpoint: &Endpoint,
        key: &ComputerKey,
        through: Option<Through>,
    ) -> Result<Route, NativeError> {
        self.via(yard, "")?;
        // The names of the files rest on these two.
        if ssh::fingerprint(&endpoint.host_key)? != endpoint.fingerprint
            || ssh::fingerprint(&key.public)? != key.fingerprint
        {
            return Err(crate::transport::invalid());
        }
        self.change(&yard.host, &yard.yard, |entry| {
            let way = Way {
                alias: match entry.ssh.take() {
                    Some(way) => way.alias,
                    None => format!("veranda-{}", random()?),
                },
                user: endpoint.user.clone(),
                port: endpoint.port,
                host_key: endpoint.host_key.clone(),
                host_fingerprint: endpoint.fingerprint.clone(),
                public: key.public.clone(),
                fingerprint: key.fingerprint.clone(),
                holder: key.holder.clone(),
                through,
            };
            if !way.valid() {
                return Err(damaged());
            }
            entry.name = yard.name.clone();
            entry.ssh = Some(way);
            Ok(())
        })?;
        self.route(yard)?.ok_or_else(damaged)
    }

    /// The prepared way; None before the first `Client::prepare_route`.
    pub fn route(&self, yard: &YardRef) -> Result<Option<Route>, NativeError> {
        let Some(way) = self.find(yard)?.and_then(|entry| entry.ssh) else {
            return Ok(None);
        };
        let earlier = self
            .earlier(yard)?
            .iter()
            .filter_map(|entry| self.target(entry))
            .collect();
        Ok(Some(Route {
            config: self.yard(&yard.host, &yard.yard)?.join(CONFIG),
            via: self.via(yard, &way.alias)?,
            alias: way.alias,
            user: way.user,
            fingerprint: way.fingerprint,
            earlier,
        }))
    }

    /// Removes the way to this yard. A machine that Herdr still has for it stops working.
    pub fn forget_route(&self, yard: &YardRef) -> Result<(), NativeError> {
        self.forget(self.find(yard)?, |entry| entry.ssh = None)
    }
    /// Removes the note about the server of this yard, after [`super::orca::Orca::remove`].
    pub fn forget_server(&self, yard: &YardRef) -> Result<(), NativeError> {
        self.forget(self.find(yard)?, |entry| entry.orca = None)
    }
    /// Removes the way that this machine used, if it is that of an earlier yard of this name.
    /// Everything else about that yard stays, and so do its other generations.
    pub fn forget_earlier_route(
        &self,
        yard: &YardRef,
        machine: &Machine,
    ) -> Result<(), NativeError> {
        let mut earlier = self.earlier(yard)?.into_iter();
        let entry = earlier.find(|entry| self.target(entry).as_ref() == Some(&machine.target));
        self.forget(entry, |entry| entry.ssh = None)
    }
    /// The same for a server of Orca.
    pub fn forget_earlier_server(
        &self,
        yard: &YardRef,
        server: &Server,
    ) -> Result<(), NativeError> {
        let mut earlier = self.earlier(yard)?.into_iter();
        let is_it = |entry: &Entry| entry.orca.as_ref().is_some_and(|own| own.id == server.id);
        self.forget(earlier.find(is_it), |entry| entry.orca = None)
    }
    fn forget(
        &self,
        entry: Option<Entry>,
        change: impl FnOnce(&mut Entry),
    ) -> Result<(), NativeError> {
        let Some(entry) = entry else {
            return Ok(());
        };
        self.change(&entry.host, &entry.yard, |entry| {
            change(entry);
            Ok(())
        })
    }

    /// The server that Veranda added to Orca for this yard.
    pub fn orca(&self, yard: &YardRef) -> Result<Option<Server>, NativeError> {
        Ok(self.find(yard)?.and_then(|entry| entry.orca))
    }
    /// The same for the earlier yards of this name.
    pub fn earlier_orca(&self, yard: &YardRef) -> Result<Vec<Server>, NativeError> {
        let earlier = self.earlier(yard)?.into_iter();
        Ok(earlier.filter_map(|entry| entry.orca).collect())
    }
    pub(crate) fn set_orca(&self, yard: &YardRef, server: Server) -> Result<(), NativeError> {
        self.change(&yard.host, &yard.yard, |entry| {
            entry.name = yard.name.clone();
            entry.orca = Some(server);
            Ok(())
        })
    }

    fn target(&self, entry: &Entry) -> Option<String> {
        let directory = self.yard(&entry.host, &entry.yard).ok()?;
        command(&directory, &entry.ssh.as_ref()?.alias).ok()
    }
    fn via(&self, yard: &YardRef, alias: &str) -> Result<String, NativeError> {
        command(&self.yard(&yard.host, &yard.yard)?, alias)
    }
}

impl Entry {
    fn yard_text(&self) -> &str {
        match &self.yard {
            YardKey::Id(text) | YardKey::Name(text) => text,
        }
    }
}

/// Herdr splits or evaluates the command itself, and how it treats quotes was not tried, so a path
/// that needs them is refused.
fn command(directory: &Path, alias: &str) -> Result<String, NativeError> {
    let config = directory.join(CONFIG);
    let path = config.to_str().filter(|path| {
        path.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
    });
    path.map(|path| format!("ssh -F {path} -T {alias}"))
        .ok_or_else(unsupported)
}
/// One component of a path. It has a prefix, so it is never `..`.
fn plain(name: String) -> Result<String, NativeError> {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
    (name.len() <= 200 && name.bytes().all(plain))
        .then_some(name)
        .ok_or_else(unsupported)
}
fn unsupported() -> NativeError {
    NativeError::new(
        "app_path_unsupported",
        "The data directory of Veranda has a space or a special character in its path, which Herdr may not understand. Move it and try again.",
    )
}
/// Such a file never changes. Another content under its name is no work of Veranda.
fn write_once(directory: &Path, name: &str, text: &str) -> Result<(), NativeError> {
    let found = read_private_store_file(directory, name, LIMIT as u64)?;
    if found == text.as_bytes() {
        Ok(())
    } else if found.is_empty() {
        atomic_private_replace(&directory.join(name), text.as_bytes())
    } else {
        Err(damaged())
    }
}
/// Removes the files of earlier changes. One that stays does no harm.
fn clean(directory: &Path, named: &[String]) {
    for file in std::fs::read_dir(directory).into_iter().flatten().flatten() {
        let name = file.file_name();
        let ours = name.to_str().is_some_and(|name| {
            (name.starts_with(KNOWN_HOSTS)
                || name.starts_with(PUBLIC_KEY)
                || name.ends_with(".editor.tmp"))
                && !named.iter().any(|kept| kept == name)
        });
        if ours {
            let _ = std::fs::remove_file(file.path());
        }
    }
}
fn withdraw(directory: &Path) -> Result<(), NativeError> {
    match std::fs::remove_file(directory.join(CONFIG)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(damaged()),
        _ => clean(directory, &[]),
    }
    // Both only if they are empty.
    let _ = std::fs::remove_dir(directory);
    if let Some(host) = directory.parent() {
        let _ = std::fs::remove_dir(host);
    }
    Ok(())
}
fn host_alias(alias: &str) -> String {
    format!("{alias}-key")
}
/// 16 hexadecimal digits.
pub(super) fn random() -> Result<String, NativeError> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|_| damaged())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
fn damaged() -> NativeError {
    NativeError::new(
        "app_entries_invalid",
        "Veranda could not read or update its own file for this yard.",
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
        let ran = match tool::run(&mut ssh, None, limit, After::Leave) {
            Ok(ran) => ran,
            Err(Failure::NotStarted | Failure::TimedOut) => return Login::Unknown,
        };
        match ran.code {
            // The status of `ssh` itself. Everything else comes from the yard.
            Some(255) | None => self.failure(ran.errors()),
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
