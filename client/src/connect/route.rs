//! The SSH way from this computer to a yard, in files that only Veranda writes.
//!
//! Every yard has a directory of its own, `host-HOST/id-YARD/`. Its `ssh_config` is the only file that
//! counts: it holds the record of Veranda as comments and, made from that record, what `ssh` reads.
//! So one atomic replacement publishes both, and a file whose two parts do not fit counts as damaged.
//! It names a known_hosts file and a public key file. Their names have everything that varies in them,
//! and as long as the configuration names them they are never changed. An interrupted change
//! therefore leaves the old way whole; files that nothing names are replaced or removed later.
//!
//! `~/.ssh/config` is neither read nor changed: Herdr takes the whole command, `ssh -F` with the file
//! of Veranda. So the names in it exist for nobody else, and Orca, which lists every `Host` of the
//! user's file as a server, does not see them.
use super::herdr::Owned;
use super::keys::{ComputerKey, Holder};
use super::orca::Server;
use super::tool::{self, After, Failure};
use super::{Endpoint, YardRef};
use crate::connections::{
    atomic_private_replace, ensure_private_root, lock_private_root, read_private_store_file,
    Through,
};
use crate::local_fleet::{safe_name, NativeError, YardKey};
use crate::sessions::{display_command, ssh_config_path};
use crate::ssh;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

const CONFIG: &str = "ssh_config";
const KNOWN_HOSTS: &str = "known_hosts-";
const PUBLIC_KEY: &str = "key-";
/// Before a line of the record. `ssh` takes it as a comment.
const RECORD: &str = "#: ";
const LIMIT: usize = 64 * 1024;
/// Reads only. 127 stands for a yard without Herdr.
const CORE: &str =
    "test -x ~/.local/bin/herdr-core || exit 127; cat ~/.local/state/herdr-core/default/core.json";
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
    orca: Option<StoredServer>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
        generated_alias(&self.alias)
            && safe_name(&self.user)
            && self.port != 0
            && ssh::validate_key(&self.host_key).is_ok()
            && ssh::valid_fingerprint(&self.host_fingerprint)
            && ssh::validate_key(&self.public).is_ok()
            && ssh::valid_fingerprint(&self.fingerprint)
    }
    fn known_hosts(&self) -> String {
        format!(
            "{KNOWN_HOSTS}{}-{}",
            self.alias,
            hash(&self.host_fingerprint)
        )
    }
    fn public_key(&self) -> String {
        format!("{PUBLIC_KEY}{}.pub", hash(&self.fingerprint))
    }
    /// The names of the files that the configuration needs.
    fn named(&self) -> Vec<String> {
        let mut named = vec![self.known_hosts()];
        if self.holder == Holder::Agent {
            named.push(self.public_key());
        }
        named
    }
}
/// The SHA-256 of the key, in characters that a file name can have.
fn hash(fingerprint: &str) -> String {
    let hash = fingerprint.trim_start_matches("SHA256:");
    hash.replace('+', "-").replace('/', "_")
}
fn generated_alias(alias: &str) -> bool {
    alias
        .strip_prefix("veranda-")
        .is_some_and(|id| hexadecimal(id, 16))
}
fn hexadecimal(text: &str, length: usize) -> bool {
    let digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    text.len() == length && text.bytes().all(digit)
}
/// Whether a name has exactly the form of those that Veranda makes. Everything else in the directory
/// is not its own.
fn generated(name: &str) -> bool {
    let hash = |text: &str| {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"_-".contains(&byte);
        text.len() == 43 && text.bytes().all(plain)
    };
    let known_hosts = |name: &str| {
        let (alias, rest) = name.split_at_checked(24)?;
        Some(generated_alias(alias) && hash(rest.strip_prefix('-')?))
    };
    let public_key = |name: &str| Some(hash(name.strip_suffix(".pub")?));
    let temporary = |name: &str| Some(hexadecimal(name.strip_suffix(".editor.tmp")?, 48));
    name.strip_prefix(KNOWN_HOSTS)
        .and_then(known_hosts)
        .or_else(|| name.strip_prefix(PUBLIC_KEY).and_then(public_key))
        .or_else(|| temporary(name))
        .unwrap_or(false)
}

/// A server that Veranda added to Orca. It comes only from the record of Veranda, and only such a one
/// can be removed. So it cannot be read from any other data. One that Orca merely lists is a
/// [`Server`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    id: String,
    name: String,
}
/// Its form in the record.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredServer {
    id: String,
    name: String,
}
impl From<StoredServer> for Recorded {
    fn from(StoredServer { id, name }: StoredServer) -> Self {
        Self { id, name }
    }
}
impl Recorded {
    pub(super) fn id(&self) -> &str {
        &self.id
    }
    /// Its name when Veranda added it. The user can have changed it in Orca since.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// What a yard accepted or refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Login {
    /// The key was accepted. `core` is the ID of the Herdr service, if it ever ran. It says nothing
    /// about whether it runs now.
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
    /// The connection to the server before the yard failed, or it forbids to go on. Its own words say so.
    ServerFailed,
    /// On the own host: the yard closed the connection before it answered.
    YardClosed,
    /// Over a server: closed before the yard answered, without a word about where.
    Closed,
    Unknown,
}

/// The prepared way to one yard, as its record was when it was read. Two of them are the same only if
/// their records are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    routes: Routes,
    directory: PathBuf,
    way: Way,
    /// What Herdr runs and shows as the target of the machine.
    via: String,
    /// The ways to the earlier yards of this name, which are gone. They have no earlier ones.
    earlier: Vec<Route>,
    /// Whether every entry of an earlier yard could be read.
    complete: bool,
}

/// The servers that Veranda added to Orca for the earlier yards of a name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EarlierServers {
    pub servers: Vec<Recorded>,
    /// Whether every entry could be read. If not, there can be more.
    pub complete: bool,
}

#[cfg(test)]
thread_local! {
    /// What another window does between the publication of a way and the return of `put`.
    pub(super) static PUBLISHED: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

/// The files of Veranda for the apps of this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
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
        let Some(bytes) = stored(directory, CONFIG)? else {
            return Ok(None);
        };
        let text = std::str::from_utf8(&bytes).map_err(|_| damaged())?;
        let record: String = text
            .lines()
            .map_while(|line| line.strip_prefix(RECORD))
            .collect();
        let entry: Entry = serde_json::from_str(&record).map_err(|_| damaged())?;
        // What `ssh` reads must be what this record means. A change of `render` therefore needs a
        // new schema version.
        let valid = entry.schema_version == 1
            && self.yard(&entry.host, &entry.yard)? == directory
            && entry.ssh.as_ref().is_none_or(Way::valid)
            && self.render(directory, &entry)? == text;
        valid.then_some(Some(entry)).ok_or_else(damaged)
    }
    fn find(&self, yard: &YardRef) -> Result<Option<Entry>, NativeError> {
        self.read(&self.yard(&yard.host, &yard.yard)?)
    }
    /// The entries of yards that had this name and that the host has no more, and whether all could
    /// be read. Nobody knows what name an unreadable one had.
    fn earlier(&self, yard: &YardRef) -> Result<(Vec<(PathBuf, Entry)>, bool), NativeError> {
        let present = yard.present.iter().chain([&yard.yard]);
        let present: Vec<PathBuf> = present
            .filter_map(|key| self.yard(&yard.host, key).ok())
            .collect();
        let directories = match std::fs::read_dir(self.host(&yard.host)?) {
            Ok(directories) => directories,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((vec![], true))
            }
            Err(_) => return Ok((vec![], false)),
        };
        let (mut found, mut complete) = (vec![], true);
        for directory in directories {
            let Ok(directory) = directory else {
                complete = false;
                continue;
            };
            let name = directory.file_name();
            let ours = |name: &str| name.starts_with("id-") || name.starts_with("name-");
            let path = directory.path();
            if !name.to_str().is_some_and(ours) || present.contains(&path) {
                continue;
            }
            match self.read(&path) {
                Ok(Some(entry)) if entry.name == yard.name => found.push((path, entry)),
                Ok(_) => {}
                Err(_) => complete = false,
            }
        }
        found.sort_by(|(one, _), (other, _)| one.cmp(other));
        Ok((found, complete))
    }

    /// Changes one entry under the lock and gives what was published. Read again, it could be that of
    /// another window.
    fn change(
        &self,
        yard: &YardRef,
        change: impl FnOnce(&mut Entry) -> Result<(), NativeError>,
    ) -> Result<Entry, NativeError> {
        let directory = self.yard(&yard.host, &yard.yard)?;
        let _lock = lock_private_root(&self.directory)?;
        let found = self.read(&directory)?;
        let old = named(found.as_ref());
        let mut entry = found.unwrap_or_else(|| Entry {
            schema_version: 1,
            host: yard.host.clone(),
            yard: yard.yard.clone(),
            name: String::new(),
            ssh: None,
            orca: None,
        });
        change(&mut entry)?;
        entry.name = yard.name.clone();
        self.publish(&directory, &entry, &old)?;
        Ok(entry)
    }

    /// The configuration comes last. Until then the old one holds, with the files that it names.
    fn publish(&self, directory: &Path, entry: &Entry, old: &[String]) -> Result<(), NativeError> {
        if entry.ssh.is_none() && entry.orca.is_none() {
            return withdraw(directory);
        }
        let text = self.render(directory, entry)?;
        if text.len() > LIMIT {
            return Err(damaged());
        }
        ensure_private_root(directory)?;
        if let Some(way) = &entry.ssh {
            let line = format!("{} {}\n", host_alias(&way.alias), way.host_key);
            depend(directory, &way.known_hosts(), &line, old)?;
            if way.holder == Holder::Agent {
                let line = format!("{}\n", way.public);
                depend(directory, &way.public_key(), &line, old)?;
            }
        }
        atomic_private_replace(&directory.join(CONFIG), text.as_bytes())?;
        clean(directory, &named(Some(entry)));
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
        command(&self.yard(&yard.host, &yard.yard)?, "")?;
        // The names of the files rest on these two.
        if ssh::fingerprint(&endpoint.host_key)? != endpoint.fingerprint
            || ssh::fingerprint(&key.public)? != key.fingerprint
        {
            return Err(crate::transport::invalid());
        }
        let published = self.change(yard, |entry| {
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
            entry.ssh = Some(way);
            Ok(())
        })?;
        #[cfg(test)]
        if let Some(meanwhile) = PUBLISHED.take() {
            meanwhile();
        }
        self.route_of(yard, published.ssh.ok_or_else(damaged)?)
    }

    /// The prepared way; None before the first `Client::prepare_route`.
    pub fn route(&self, yard: &YardRef) -> Result<Option<Route>, NativeError> {
        let way = self.find(yard)?.and_then(|entry| entry.ssh);
        way.map(|way| self.route_of(yard, way)).transpose()
    }
    fn route_of(&self, yard: &YardRef, way: Way) -> Result<Route, NativeError> {
        let (earlier, complete) = self.earlier(yard)?;
        let earlier = earlier
            .into_iter()
            .filter_map(|(directory, entry)| Route::new(self, directory, entry.ssh?).ok());
        let route = Route::new(self, self.yard(&yard.host, &yard.yard)?, way)?;
        Ok(Route {
            earlier: earlier.collect(),
            complete,
            ..route
        })
    }

    /// Removes this way if its record is still the one that the user was shown. The record is the only
    /// proof that a machine of Herdr is Veranda's, so [`super::herdr::Herdr::remove`] comes first.
    pub fn forget(&self, seen: &Route) -> Result<(), NativeError> {
        self.take(
            || Ok(vec![seen.directory.clone()]),
            |entry| entry.ssh.take_if(|way| *way == seen.way).is_some(),
        )
    }
    /// The same for the earlier yard that this machine was for. The way of the yard itself stays.
    pub fn forget_earlier_route(&self, seen: &Route, machine: &Owned) -> Result<(), NativeError> {
        let mut earlier = seen.earlier.iter();
        match earlier.find(|way| way.via == machine.target()) {
            Some(way) => self.forget(way),
            None => Ok(()),
        }
    }
    /// Removes the note about this server of the yard, after [`super::orca::Orca::remove`].
    pub fn forget_server(&self, yard: &YardRef, server: &Recorded) -> Result<(), NativeError> {
        let directory = self.yard(&yard.host, &yard.yard)?;
        self.take(|| Ok(vec![directory]), |entry| take_server(entry, server))
    }
    /// The same for a server of an earlier yard of this name.
    pub fn forget_earlier_server(
        &self,
        yard: &YardRef,
        server: &Recorded,
    ) -> Result<(), NativeError> {
        self.take(
            || {
                let (earlier, _) = self.earlier(yard)?;
                Ok(earlier.into_iter().map(|(path, _)| path).collect())
            },
            |entry| take_server(entry, server),
        )
    }
    /// Takes one thing out of the first of these entries that has it. What the user confirmed is
    /// looked for only here, under the lock, because another window can have replaced it.
    fn take(
        &self,
        among: impl FnOnce() -> Result<Vec<PathBuf>, NativeError>,
        take: impl Fn(&mut Entry) -> bool,
    ) -> Result<(), NativeError> {
        if !self.directory.exists() {
            return Err(changed());
        }
        let _lock = lock_private_root(&self.directory)?;
        for directory in among()? {
            let Some(mut entry) = self.read(&directory)? else {
                continue;
            };
            let old = named(Some(&entry));
            if take(&mut entry) {
                return self.publish(&directory, &entry, &old);
            }
        }
        Err(changed())
    }

    /// The server that Veranda added to Orca for this yard.
    pub fn orca(&self, yard: &YardRef) -> Result<Option<Recorded>, NativeError> {
        let server = self.find(yard)?.and_then(|entry| entry.orca);
        Ok(server.map(Recorded::from))
    }
    /// The same for the earlier yards of this name.
    pub fn earlier_orca(&self, yard: &YardRef) -> Result<EarlierServers, NativeError> {
        let (earlier, complete) = self.earlier(yard)?;
        let servers = earlier
            .into_iter()
            .filter_map(|(_, entry)| entry.orca.map(Recorded::from));
        Ok(EarlierServers {
            servers: servers.collect(),
            complete,
        })
    }
    /// Notes a server that Orca has just confirmed.
    pub(crate) fn set_orca(&self, yard: &YardRef, server: Server) -> Result<Recorded, NativeError> {
        let Server { id, name } = server;
        let server = StoredServer { id, name };
        let published = self.change(yard, |entry| {
            entry.orca = Some(server);
            Ok(())
        })?;
        published.orca.map(Recorded::from).ok_or_else(damaged)
    }
}

fn named(entry: Option<&Entry>) -> Vec<String> {
    let way = entry.and_then(|entry| entry.ssh.as_ref());
    way.map(Way::named).unwrap_or_default()
}
fn take_server(entry: &mut Entry, server: &Recorded) -> bool {
    entry.orca.take_if(|own| own.id == server.id).is_some()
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
/// A file of Veranda. None only if nothing has this name; an empty file is content like any other.
fn stored(directory: &Path, name: &str) -> Result<Option<Vec<u8>>, NativeError> {
    let absent = || {
        let found = std::fs::symlink_metadata(directory.join(name));
        found.is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    };
    if absent() {
        return Ok(None);
    }
    let bytes = read_private_store_file(directory, name, LIMIT as u64).map_err(|_| damaged())?;
    // Another window can have removed it meanwhile.
    Ok(if bytes.is_empty() && absent() {
        None
    } else {
        Some(bytes)
    })
}
/// Writes a file that the new configuration names. While the published one names it too, it has the
/// right content or is damaged. Otherwise it is what an interrupted change left, and is replaced.
fn depend(directory: &Path, name: &str, text: &str, old: &[String]) -> Result<(), NativeError> {
    match stored(directory, name)? {
        Some(found) if found == text.as_bytes() => Ok(()),
        Some(_) if old.iter().any(|named| named == name) => Err(damaged()),
        _ => atomic_private_replace(&directory.join(name), text.as_bytes()),
    }
}
/// Removes what earlier changes made and the configuration does not name. One that stays does no harm.
fn clean(directory: &Path, named: &[String]) {
    for file in std::fs::read_dir(directory).into_iter().flatten().flatten() {
        let name = file.file_name();
        let left = |name: &str| generated(name) && !named.iter().any(|kept| kept == name);
        if name.to_str().is_some_and(left) {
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
fn changed() -> NativeError {
    NativeError::new(
        "app_entry_changed",
        "This entry has changed since it was shown. Nothing was done with it. Read it again.",
    )
}
fn damaged() -> NativeError {
    NativeError::new(
        "app_entries_invalid",
        "Veranda could not read or update its own file for this yard.",
    )
}

impl Route {
    fn new(routes: &Routes, directory: PathBuf, way: Way) -> Result<Self, NativeError> {
        Ok(Self {
            routes: routes.clone(),
            via: command(&directory, &way.alias)?,
            directory,
            way,
            earlier: vec![],
            complete: true,
        })
    }
    pub fn via(&self) -> &str {
        &self.via
    }
    /// The fingerprint of the key that it offers.
    pub fn fingerprint(&self) -> &str {
        &self.way.fingerprint
    }
    pub(super) fn is_earlier(&self, target: &str) -> bool {
        self.earlier.iter().any(|way| way.via == target)
    }

    /// Whether every entry that Veranda has for the host could be read. If not, there can be more
    /// earlier yards.
    pub(super) fn knows_all_earlier(&self) -> bool {
        self.complete
    }

    /// When the file of this way was written; `app_entry_changed` if it has another way by now. `ssh`
    /// and Herdr read the file and not this value, so what they do counts for this way only if
    /// this gives the same before and after. The time tells a file that was replaced and put back.
    pub(super) fn current(&self) -> Result<SystemTime, NativeError> {
        if !self.directory.exists() {
            return Err(changed());
        }
        let _lock = lock_private_root(&self.routes.directory)?;
        let entry = self.routes.read(&self.directory)?;
        if entry.and_then(|entry| entry.ssh).as_ref() != Some(&self.way) {
            return Err(changed());
        }
        let file = std::fs::symlink_metadata(self.directory.join(CONFIG));
        file.and_then(|file| file.modified()).map_err(|_| damaged())
    }

    /// Logs in once and reads the ID of the Herdr service from its file. To ask the service itself
    /// would start it, also after the user has turned it off. An error says nothing about the yard:
    /// another window has changed the way, so read it again.
    pub fn login(&self) -> Result<Login, NativeError> {
        self.login_by(Command::new("ssh"), LOGIN)
    }
    pub(super) fn login_by(&self, ssh: Command, limit: Duration) -> Result<Login, NativeError> {
        let before = self.current()?;
        let login = self.ask(ssh, limit);
        if self.current()? != before {
            return Err(changed());
        }
        Ok(login)
    }
    fn ask(&self, mut ssh: Command, limit: Duration) -> Login {
        #[derive(Deserialize)]
        struct Core {
            id: String,
        }
        ssh.arg("-F")
            .arg(self.directory.join(CONFIG))
            .args(["-T", &self.way.alias])
            .arg(CORE)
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
                    .json::<Core>()
                    .map(|core| core.id)
                    .filter(|id| crate::transport::identity(id)),
            },
        }
    }
    /// Reads the fixed phrases of OpenSSH. The messages of the hop through the server are among them.
    fn failure(&self, text: &str) -> Login {
        let says = |phrase: &str| text.contains(phrase);
        // The port of the way itself, so the yard has closed it, without a word about the key.
        let closed = format!("Connection closed by 127.0.0.1 port {}", self.way.port);
        // The connection to the yard over a server has no address and no port. It ends together with that to
        // the server, which then has said why.
        let hop = |line: &str| {
            line.starts_with("ssh: connect to host ")
                || line.starts_with("ssh: Could not resolve hostname ")
                || line.starts_with("Connection closed by ") && !line.contains("UNKNOWN port")
                || line.starts_with("Connection reset by ") && !line.contains("UNKNOWN port")
                || line.starts_with("Host key verification failed.")
                || line.contains(": Permission denied (")
                || line.contains("open failed: administratively prohibited")
        };
        let host = host_alias(&self.way.alias);
        if says(&format!("host key is known for {host} "))
            || says(&format!("Host key for {host} has changed"))
        {
            Login::OtherHostKey
        } else if says("open failed: connect failed")
            || says("connect to host 127.0.0.1 port") && !says("UNKNOWN port")
        {
            Login::Unreachable
        } else if says("UNKNOWN port") {
            if text.lines().any(hop) {
                Login::ServerFailed
            } else {
                Login::Closed
            }
        } else if says(&format!("{}@127.0.0.1: Permission denied", self.way.user)) {
            Login::KeyRefused
        } else if self.way.through.is_none() && text.lines().any(|line| line.trim_end() == closed) {
            Login::YardClosed
        } else {
            Login::Unknown
        }
    }
}
