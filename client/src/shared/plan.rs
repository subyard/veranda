//! What a row can ask of its own host. Every request is one plan of that host, and the plan says what
//! will happen. Nothing here sends what waits on a host.
use super::state::*;
use crate::functions::Function;
use crate::local_fleet::NativeError;
use crate::protocol::RefusalSource;

/// One request for `Client::plan`. `yard` is that of the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub yard: Option<String>,
    pub command: String,
    pub arguments: Vec<String>,
}
impl Request {
    /// An operation that was not asked for from here can change the same.
    pub fn of(yard: Option<String>, command: &str, arguments: &[String]) -> Self {
        Self {
            yard,
            command: command.into(),
            arguments: arguments.into(),
        }
    }
    /// The setting that this saves for all hosts, and its value. A removal is another kind of request.
    pub fn saves_for_all(&self) -> Option<(&str, &str)> {
        let words: Vec<_> = self.arguments.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["set", name, value, "--scope", "shared", "--git", ..] if self.command == "config" => {
                Some((name, value))
            }
            _ => None,
        }
    }
    /// The shared value that this makes or removes, and what it is afterwards.
    pub fn for_all(&self) -> Option<(&str, Option<&str>)> {
        let words: Vec<_> = self.arguments.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["unset", name, "--scope", "shared", "--git", ..] if self.command == "config" => {
                Some((name, None))
            }
            _ => self
                .saves_for_all()
                .map(|(name, value)| (name, Some(value))),
        }
    }
    /// It writes to the Git server.
    pub fn publishes(&self) -> bool {
        let words: Vec<_> = self.arguments.iter().map(String::as_str).collect();
        self.command == "config"
            && match words.as_slice() {
                ["sync", "connect" | "push", ..] => true,
                ["set" | "unset", .., last] => ["--git", "--pull"].contains(last),
                _ => false,
            }
    }
    /// After it the host has everything that is on the Git server.
    pub fn receives(&self) -> bool {
        self.publishes()
            || self.command == "config"
                && self.arguments.starts_with(&["sync".into(), "pull".into()])
    }
}
/// After an operation ended on `host`: the hosts to read again with a fresh look, each with the number of
/// its question. After a change on the Git server that is every host of the same repository. An address
/// that is not shown can be the same. `done`: as far as the answer tells; otherwise anything can have
/// happened. A plan of a receive that changes nothing counts as done.
pub fn ended(
    host: &HostKey,
    request: &Request,
    done: bool,
    hosts: &mut [Host],
) -> Vec<(HostKey, u64)> {
    fn address(host: &Host) -> Option<&str> {
        Some(&host.read().or(host.earlier())?.copy()?.address)
    }
    let own = hosts.iter().find(|other| other.key == *host);
    let own = own.and_then(address).unwrap_or_default().to_owned();
    let hides = |shown: &str| shown.is_empty() || normal(shown) == LOCAL;
    let mut asked = vec![];
    for other in hosts {
        let shown = address(other);
        let same = |shown| hides(shown) || hides(&own) || same_repository(shown, &own);
        let number = if other.key == *host {
            other.ask_after(done && request.receives())
        } else if request.publishes() && shown.is_some_and(same) {
            other.ask()
        } else {
            continue;
        };
        asked.push((other.key.clone(), number));
    }
    asked
}
fn config(yard: Option<String>, words: &[&str]) -> Request {
    Request {
        yard,
        command: "config".into(),
        arguments: words.iter().map(|word| (*word).into()).collect(),
    }
}

/// The one action of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Takes everything that is new in the shared settings.
    Receive,
    /// Empties the weakest place above the shared value. The yard is that of a place of one yard.
    Remove(Place, Option<String>),
    /// In one yard; it takes everything that waits there.
    Apply(String),
    /// See [`take_shared`].
    TakeShared,
    /// On the page Repository of the host, which shows everything that would be sent.
    Send,
    /// The Subyard of the host cannot do it. The text says what it needs.
    Update(String),
}
impl Action {
    pub(super) fn of(name: &str, read: &HostRead, state: State, apply: &[String]) -> Option<Self> {
        let offered = |function, action| match read.subyard.offers(function) {
            Ok(()) => action,
            Err(needs) => Self::Update(needs.text),
        };
        let unsent = read.copy().is_some_and(|copy| copy.unsent);
        Some(match state {
            State::Stuck => offered(Function::TakeShared, Self::TakeShared),
            State::NotKnown => {
                Self::Update("This setting needs a newer Subyard on this host.".into())
            }
            // Before anything that could show a value that nobody else has.
            _ if unsent => Self::Send,
            State::NotReceived => Self::Receive,
            State::OwnValue | State::YardDiffers | State::Exception => {
                let reading = read.any(name)?;
                // A weaker place of a yard that was not read would come into force there.
                if !read.is_whole(name) || !reading.editable || reading.file {
                    return None;
                }
                let (place, yard) = read.in_the_way(name)?;
                match read.newer(name) {
                    // It could show an old shared value.
                    Newer::CannotTell => Self::Receive,
                    _ if place.in_git() => {
                        offered(Function::ReceiveAndSave, Self::Remove(place, yard))
                    }
                    _ => Self::Remove(place, yard),
                }
            }
            State::NotApplied => Self::Apply(apply.first()?.clone()),
            _ => return None,
        })
    }
    /// `None` if there is no plan for it here.
    pub fn request(&self, name: &str) -> Option<Request> {
        Some(match self {
            Self::Receive => config(None, &["sync", "pull"]),
            Self::TakeShared => take_shared(),
            Self::Apply(yard) => Request {
                yard: Some(yard.clone()),
                command: "init".into(),
                arguments: vec![],
            },
            Self::Remove(place, yard) => {
                let scope = match place {
                    Place::Shared | Place::SavedForAll => "shared",
                    Place::Exception | Place::SavedForHost => "host",
                    Place::YardException | Place::SavedForYard => "yard",
                    Place::Default | Place::Template | Place::Elsewhere => return None,
                };
                let mut words = vec!["unset", name, "--scope", scope];
                match place.in_git() {
                    true => words.extend(["--git", "--pull"]),
                    false => words.push("--local"),
                }
                config(yard.clone(), &words)
            }
            Self::Send | Self::Update(_) => return None,
        })
    }
}

/// For all hosts that share the settings; `None` removes the shared value. The host receives what is newer
/// and saves in one plan, which names the received value that it replaces. Needs
/// [`Function::ReceiveAndSave`].
pub fn save_for_all(name: &str, value: Option<&str>) -> Request {
    let mut words = match value {
        Some(value) => vec!["set", name, value],
        None => vec!["unset", name],
    };
    words.extend(["--scope", "shared", "--git", "--pull"]);
    config(None, &words)
}

/// "Keep this host's value", before it receives or takes the shared version: saves the value in force on
/// the host itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keep {
    /// There is nothing to keep, or the host cannot.
    No,
    /// No yard changes by it.
    Offered(Request),
    /// The value of the host would come into force in these yards too.
    Changes(Vec<String>),
}
impl Keep {
    pub(super) fn of(name: &str, read: &HostRead) -> Self {
        let stuck = read.copy().is_some_and(|copy| copy.stuck.is_some());
        let changes = stuck || read.newer(name) != Newer::No;
        let Some(reading) = read.any(name).filter(|_| changes && read.is_whole(name)) else {
            return Self::No;
        };
        let own = reading
            .of_host()
            .filter(|own| own.place < Place::SavedForAll);
        let Some(value) = own.and_then(|own| own.value.text()) else {
            return Self::No;
        };
        if !reading.own || reading.adds_up {
            return Self::No;
        }
        // Only a stronger place keeps what the yard has now.
        let changes = read.readings(name).filter(|(_, reading)| {
            let top = reading.layers.last().map(|layer| layer.place);
            let now = reading.value.as_ref().and_then(SettingValue::text);
            top < Some(Place::SavedForYard) && now != Some(value)
        });
        let changes: Vec<_> = changes.map(|(yard, _)| yard.name.clone()).collect();
        match changes.is_empty() {
            true => Self::Offered(config(
                None,
                &["set", name, value, "--scope", "host", "--local"],
            )),
            false => Self::Changes(changes),
        }
    }
}

/// What each yard has once the shared value is removed and the host has received that, by what it has now.
pub fn without_shared<'a>(name: &'a str, read: &'a HostRead) -> Vec<(&'a str, Option<&'a Layer>)> {
    let readings = read.readings(name);
    let left = readings.map(|(yard, reading)| {
        let mut layers = reading.layers.iter();
        (
            yard.name.as_str(),
            layers.rfind(|layer| layer.place != Place::Shared),
        )
    });
    left.collect()
}

/// "Take the shared version", for a host that is stuck. The host refuses this request and offers the
/// other one in the refusal; the contract allows that one only from there. Then [`way_out`] is planned.
pub fn take_shared() -> Request {
    config(None, &["sync", "pull"])
}
pub fn way_out(refused: &NativeError) -> Option<Request> {
    const WAY: [&str; 3] = ["sync", "pull", "--set-aside"];
    let mut items = refused.refusals.iter().flat_map(|all| &all.items);
    let repair = items.find_map(|refusal| {
        let host = refusal.source == RefusalSource::Host;
        let repair = refusal.repair.as_ref().filter(|_| host)?;
        // The only one that Veranda knows here.
        (repair.command == "config" && repair.arguments == WAY).then_some(repair)
    })?;
    Some(config(repair.yard.clone(), &WAY))
}

/// What a value saved for all on one host means for another one, by its latest answer. The warnings
/// come first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Peer {
    /// It cannot receive before what it has is sent. By the last look only, if `false`.
    Unsent(bool),
    /// It has to take the shared version first.
    Stuck,
    /// It has the value once it receives.
    Takes,
    /// A stronger value of the whole host stays in force.
    Keeps,
    /// A yard has a value of its own.
    YardKeeps,
    /// Its Subyard does not have the setting.
    Lacks,
    /// Something was not read, or has a place that this Veranda does not know.
    Unknown,
}
/// Everything that is known; [`Peer::Takes`] stands alone.
pub fn peer(name: &str, read: &HostRead) -> Vec<Peer> {
    let mut found = vec![];
    if let Some(copy) = read.copy() {
        match copy.stuck {
            Some(Stuck::Changed) => found.push(Peer::Stuck),
            Some(Stuck::Diverged) if read.is_fresh() => found.push(Peer::Stuck),
            None if !copy.unsent => {}
            _ => found.push(Peer::Unsent(read.is_fresh())),
        }
    }
    let adds_up = read.any(name).is_some_and(|any| any.adds_up);
    if read.lacks(name) {
        found.push(Peer::Lacks);
    } else if !read.is_whole(name) {
        found.push(Peer::Unknown);
    } else if !adds_up {
        match read.in_the_way(name) {
            Some((Place::Elsewhere, _)) => found.push(Peer::Unknown),
            Some((place, _)) if place.of_a_yard() => found.push(Peer::YardKeeps),
            Some(_) => found.push(Peer::Keeps),
            None => {}
        }
    }
    if found.is_empty() {
        found.push(Peer::Takes);
    }
    found
}

/// The other hosts of the same repository. A host whose latest answer does not show the same one is not
/// promised anything.
pub fn others<'a>(host: &HostKey, hosts: &'a [Host]) -> Vec<&'a Host> {
    fn address(host: &Host) -> Option<&str> {
        Some(&host.read()?.copy()?.address)
    }
    let own = hosts.iter().find(|other| other.key == *host);
    let Some(own) = own.and_then(address) else {
        return vec![];
    };
    let same = |other: &&Host| {
        other.key != *host && address(other).is_some_and(|shown| same_repository(shown, own))
    };
    hosts.iter().filter(same).collect()
}

/// Subyard shows this instead of a path on the host, so nobody can tell two of them apart.
const LOCAL: &str = "<local-source>";
/// Subyard shows an address without the user name.
/// Two ways to write one address that this does not unite are two repositories.
pub fn same_repository(shown: &str, address: &str) -> bool {
    !shown.is_empty() && normal(shown) != LOCAL && normal(shown) == normal(address)
}
/// Two addresses with another server or another path. Everything else can be one repository: there are
/// several ways to write it, and a path on the host is not shown.
pub fn another_repository(shown: &str, address: &str) -> bool {
    let parts = |address: &str| {
        let text = normal(address);
        if text == LOCAL {
            return None;
        }
        let (server, path) = match text.split_once("://") {
            Some((_, rest)) => rest.split_once('/')?,
            None => text.split_once(':')?,
        };
        let server = server.split(':').next().unwrap_or(server).to_owned();
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        Some((server, path.to_ascii_lowercase()))
    };
    let (shown, address) = (parts(shown), parts(address));
    shown.zip(address).is_some_and(|(one, other)| one != other)
}
/// Whether every connected host that was read follows the same repository, as far as it can be seen.
pub fn one_repository(hosts: &[Host]) -> bool {
    let addresses = hosts.iter().filter_map(|host| host.read()?.copy());
    let addresses: Vec<_> = addresses.map(|copy| copy.address.as_str()).collect();
    let mut pairs = addresses.windows(2);
    pairs.all(|two| same_repository(two[0], two[1]))
}
fn normal(address: &str) -> String {
    let path = |rest: &str| {
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        rest.trim_end_matches('/').to_owned()
    };
    let server = |part: &str| {
        let host = part.rsplit_once('@').map_or(part, |(_, host)| host);
        host.to_ascii_lowercase()
    };
    if let Some((scheme, rest)) = address.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if scheme == "file" {
            return LOCAL.into();
        }
        let (host, rest) = rest.split_once('/').unwrap_or((rest, ""));
        return format!("{scheme}://{}/{}", server(host), path(rest));
    }
    match address.split_once(':') {
        Some((host, rest)) if !host.contains('/') => format!("{}:{}", server(host), path(rest)),
        _ => LOCAL.into(),
    }
}
