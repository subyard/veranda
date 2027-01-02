//! What each host reported about the settings that may be shared, and what its row offers next. The state
//! of a row comes from the latest answer of its own host and from nothing else.
use super::plan::{same_repository, Action, Keep};
use crate::functions::Subyard;
use crate::protocol::{SettingApplication, SettingScope};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// A saved connection, or this computer.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HostKey(pub Option<String>);

/// `Hidden` is a file, or a value that is not shown in full. [`SettingValue::same`] compares values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingValue {
    Text(String),
    Hidden,
}
impl SettingValue {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Hidden => None,
        }
    }
    /// Two values that are not shown in full are never the same.
    pub fn same(one: Option<&Self>, other: Option<&Self>) -> bool {
        one == other && one != Some(&Self::Hidden)
    }
}

/// Where a value is written, from the weakest to the strongest place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    Default,
    /// The template of one yard, which comes with Subyard. A shared value hides it.
    Template,
    /// The shared settings, for every connected host.
    Shared,
    /// The shared settings, for this host only.
    Exception,
    /// The shared settings, for one yard of this host.
    YardException,
    /// Saved on the host, in three places.
    SavedForAll,
    SavedForHost,
    SavedForYard,
    /// The environment of the command, or a place that this Veranda does not know.
    Elsewhere,
}
impl Place {
    pub(crate) fn of(scope: &str, role: &str) -> Self {
        let git = role.starts_with("Git ");
        match (scope, git) {
            ("default", _) => Self::Default,
            ("yard", _) if role == "shipped profile" => Self::Template,
            ("shared", true) => Self::Shared,
            ("host", true) => Self::Exception,
            ("yard", true) => Self::YardException,
            _ if !matches!(role, "scalar settings" | "file settings") => Self::Elsewhere,
            ("shared", _) => Self::SavedForAll,
            ("host", _) => Self::SavedForHost,
            ("yard", _) => Self::SavedForYard,
            _ => Self::Elsewhere,
        }
    }
    pub fn of_a_yard(self) -> bool {
        matches!(self, Self::YardException | Self::SavedForYard)
    }
    /// A change of it goes to the Git server.
    pub fn in_git(self) -> bool {
        matches!(self, Self::Shared | Self::Exception | Self::YardException)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub place: Place,
    pub value: SettingValue,
}
impl Layer {
    /// The value of the template is the one in force.
    pub(super) fn of_template(layers: &[Self]) -> bool {
        let top = layers.last().map(|layer| layer.place);
        top == Some(Place::Template)
    }
}

/// One setting in one yard. Only places that have a value are listed, the weakest first.
#[derive(Clone, Debug)]
pub struct Reading {
    /// For the user.
    pub title: String,
    pub file: bool,
    /// The values of all places add up, so none hides another.
    pub adds_up: bool,
    /// Its value is "0" or "1".
    pub yes_no: bool,
    /// It may be written for all hosts.
    pub shareable: bool,
    /// Veranda knows its kind, type and application, and the host lets it be edited.
    pub editable: bool,
    /// The host can save a value of its own, and Veranda has an editor for it.
    pub own: bool,
    pub application: SettingApplication,
    /// In force; `None` if it is not set anywhere.
    pub value: Option<SettingValue>,
    pub layers: Vec<Layer>,
}
impl Reading {
    pub fn at(&self, place: Place) -> Option<&SettingValue> {
        let layer = self.layers.iter().find(|layer| layer.place == place)?;
        Some(&layer.value)
    }
    fn of_template(&self) -> bool {
        Layer::of_template(&self.layers)
    }
    /// What the yard would have without a value of its own.
    pub fn of_host(&self) -> Option<&Layer> {
        let of_host = |layer: &&Layer| !layer.place.of_a_yard() && layer.place != Place::Template;
        self.layers.iter().rfind(of_host)
    }
    pub(crate) fn scopes_allow(scopes: &[SettingScope], syncable: bool) -> bool {
        syncable && scopes.contains(&SettingScope::Shared)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Running {
    Yes,
    No,
    Unknown,
}
impl Running {
    pub(crate) fn of(state: &str) -> Self {
        match state.to_ascii_uppercase().as_str() {
            "RUNNING" => Self::Yes,
            "STOPPED" => Self::No,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug)]
pub struct YardRead {
    pub name: String,
    pub running: Running,
    /// By name, or why they could not be read.
    pub settings: Result<BTreeMap<String, Reading>, String>,
}

/// The connection of a host to the shared settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    NotConnected,
    /// Registered, but the copy on the host cannot be used.
    Broken(Broken),
    Connected(Copy),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// The copy is not there or cannot be read. The same repository can be connected again.
    Unreadable,
    /// The copy has changes, but Subyard finds no repository for it, as after a first change that the
    /// server refused. Connecting it again says "done" or is refused, and nothing is better then.
    Unlinked,
    /// A change did not end. Receiving finishes it.
    Interrupted,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    /// Without credentials.
    pub address: String,
    /// This and the next two are by the last answer of the server that the host kept, or by
    /// [`Copy::settle`].
    pub behind: u64,
    /// Saved on the host and not sent.
    pub unsent: bool,
    /// Subyard changes nothing until this is resolved.
    pub stuck: Option<Stuck>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuck {
    /// Both the host and the server have changes of their own.
    Diverged,
    /// Files were changed by hand.
    Changed,
}

impl Copy {
    /// What the host kept can be older than the server: a push whose answer was lost still counts as
    /// not sent, and what is newer is not known. A fresh answer decides.
    pub(crate) fn settle(&mut self, news: &News) {
        (self.unsent, self.behind) = (news.ahead > 0, news.behind);
        if self.stuck != Some(Stuck::Changed) {
            self.stuck = (self.unsent && news.behind > 0).then_some(Stuck::Diverged);
        }
    }
}

/// Why the Git server could not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Network,
    /// Can also mean a locked key.
    SignIn,
    LockedKey,
    HostKey,
    Other,
}
impl Cause {
    pub(crate) fn of_fetch(failure: Option<&str>) -> Self {
        match failure {
            Some("network") => Self::Network,
            Some("auth") => Self::SignIn,
            Some("key-locked") => Self::LockedKey,
            Some("host-key") => Self::HostKey,
            _ => Self::Other,
        }
    }
}

/// What the Git server has that the host has not received.
#[derive(Clone, Debug)]
pub enum Server {
    NotAsked,
    /// The host does not offer the question, or has nothing to ask.
    Unavailable(String),
    Failed(Cause),
    /// It has everything: it received or saved for all a moment ago, and Veranda saved nothing elsewhere
    /// since. Only for a host that cannot answer.
    Received,
    Answered(News),
}
#[derive(Clone, Debug, Default)]
pub struct News {
    /// Changes of the host that the server does not have.
    pub ahead: u64,
    pub behind: u64,
    /// Every waiting change was listed.
    pub complete: bool,
    /// The newest waiting change first.
    pub changes: Vec<WaitingChange>,
    /// The shared settings in the changes that the server does not have, if that was asked; `None` if it
    /// was removed. Empty if it is not known in full.
    pub unsent: Option<BTreeMap<String, Option<SettingValue>>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingChange {
    pub time: String,
    /// As the commit states it; no proof.
    pub host: Option<String>,
    /// The new shared values; `None` if it was removed.
    pub shared: BTreeMap<String, Option<SettingValue>>,
    /// Settings that it changes for this host or one of its yards, or perhaps does.
    pub own: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub enum AppliedRead {
    /// The question takes seconds. It is asked when a page opens and after a change.
    NotAsked,
    Unavailable(String),
    Failed(String),
    Read {
        tracked: HashSet<String>,
        /// Whether all yards could be listed.
        complete: bool,
        yards: HashMap<String, YardApplied>,
    },
}
#[derive(Clone, Debug, Default)]
pub struct YardApplied {
    pub state: YardState,
    /// Settings with another value than the configured one.
    pub differences: HashSet<String>,
    pub unknown: HashSet<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum YardState {
    Compared,
    Stopped,
    Missing,
    #[default]
    Unread,
}

/// Whether something for a setting is on the Git server and not on the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Newer {
    No,
    /// Its list names the setting or is not whole. Without a fresh answer it is by what the host knew at
    /// its last look.
    Waits,
    /// The host could not ask, and knew of nothing at its last look.
    CannotTell,
}

/// One complete answer of a host.
#[derive(Clone, Debug)]
pub struct HostRead {
    pub host_id: String,
    pub subyard: Subyard,
    pub yards: Vec<YardRead>,
    pub link: Result<Link, String>,
    pub server: Server,
    /// The answer of the server is of an earlier look. Nothing was done since, as far as Veranda knows.
    pub kept: bool,
    pub applied: AppliedRead,
}
impl HostRead {
    pub fn copy(&self) -> Option<&Copy> {
        match &self.link {
            Ok(Link::Connected(copy)) => Some(copy),
            _ => None,
        }
    }
    /// The setting in every yard that could be read.
    pub fn readings<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = (&'a YardRead, &'a Reading)> + 'a {
        self.yards.iter().filter_map(move |yard| {
            let reading = yard.settings.as_ref().ok()?.get(name)?;
            Some((yard, reading))
        })
    }
    pub fn any(&self, name: &str) -> Option<&Reading> {
        let mut settings = self
            .yards
            .iter()
            .filter_map(|yard| yard.settings.as_ref().ok());
        settings.find_map(|settings| settings.get(name))
    }
    fn of_templates(&self, name: &str) -> Option<SettingValue> {
        let all = self.readings(name).all(|(_, yard)| yard.of_template());
        self.any(name).filter(|_| all)?.value.clone()
    }
    pub fn newer(&self, name: &str) -> Newer {
        let names =
            |change: &WaitingChange| change.shared.contains_key(name) || change.own.contains(name);
        let waits = match (self.copy(), &self.server) {
            (None, _) => false,
            (Some(copy), Server::Answered(news)) => {
                copy.behind > 0 && (!news.complete || news.changes.iter().any(names))
            }
            (Some(copy), _) if copy.behind > 0 => true,
            (_, Server::Received) => false,
            _ => return Newer::CannotTell,
        };
        if waits {
            Newer::Waits
        } else {
            Newer::No
        }
    }
    /// The answer of the Git server is of this read.
    pub fn is_fresh(&self) -> bool {
        matches!(self.server, Server::Answered(_)) && !self.kept
    }
    fn keep_look(&mut self, last: &Self) {
        let same = |now: &Copy, then: &Copy| same_repository(&now.address, &then.address);
        if self.host_id != last.host_id
            || !self
                .copy()
                .zip(last.copy())
                .is_some_and(|(now, then)| same(now, then))
        {
            return;
        }
        let (Ok(Link::Connected(copy)), Server::Answered(news)) = (&mut self.link, &last.server)
        else {
            return;
        };
        copy.settle(news);
        self.server = last.server.clone();
        self.kept = true;
    }
    /// Every yard was read and knows the setting.
    pub(super) fn is_whole(&self, name: &str) -> bool {
        let knows = |yard: &YardRead| {
            yard.settings
                .as_ref()
                .is_ok_and(|all| all.contains_key(name))
        };
        !self.yards.is_empty() && self.yards.iter().all(knows)
    }
    /// Whether the values in force can be compared with those of another host.
    fn compares(&self, name: &str) -> bool {
        let shows = |(_, reading): (_, &Reading)| {
            let mut layers = reading.layers.iter();
            reading.value != Some(SettingValue::Hidden)
                && !layers.any(|layer| layer.place == Place::Elsewhere)
        };
        self.copy().is_some() && self.is_whole(name) && self.readings(name).all(shows)
    }
    /// The weakest place with a value above the shared one. Emptied in this order, every yard keeps its
    /// value until it gets the shared one, and never shows a third.
    pub fn in_the_way(&self, name: &str) -> Option<(Place, Option<String>)> {
        let above = self.readings(name).flat_map(|(yard, reading)| {
            let own = reading.layers.iter();
            let own = own.filter(|layer| layer.place > Place::Shared);
            own.map(|layer| (layer.place, &yard.name))
        });
        let (place, yard) = above.min_by_key(|(place, _)| *place)?;
        Some((place, place.of_a_yard().then(|| yard.clone())))
    }
    /// Every yard was read, and none has the setting.
    pub fn lacks(&self, name: &str) -> bool {
        let read = |yard: &YardRead| yard.settings.is_ok();
        self.any(name).is_none() && !self.yards.is_empty() && self.yards.iter().all(read)
    }
}

/// Why there is no current answer of a host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Away {
    NotRead,
    /// An operation runs on it.
    Changing,
    Checking,
    Failed(String),
}
#[derive(Clone, Debug)]
pub struct Host {
    pub key: HostKey,
    /// For the user.
    pub name: String,
    last: Option<Box<HostRead>>,
    away: Option<Away>,
    /// The number of the last question. Only its answer counts.
    asked: u64,
    received: bool,
    /// The last look at the Git server still counts.
    looked: bool,
}
impl Host {
    pub fn new(key: HostKey, name: &str) -> Self {
        Self {
            key,
            name: name.into(),
            last: None,
            away: Some(Away::NotRead),
            asked: 0,
            received: false,
            looked: false,
        }
    }
    pub fn read(&self) -> Option<&HostRead> {
        self.last.as_deref().filter(|_| self.away.is_none())
    }
    /// An answer from before, only for showing and marked as such.
    pub fn earlier(&self) -> Option<&HostRead> {
        self.last.as_deref().filter(|_| self.away.is_some())
    }
    pub fn away(&self) -> Option<&Away> {
        self.away.as_ref()
    }
    fn drop_read(&mut self, why: Away) -> u64 {
        self.asked += 1;
        self.away = Some(why);
        self.asked
    }
    /// For any operation that starts on the host: what was read or asked before it counts no more.
    pub fn changing(&mut self) {
        self.looked = false;
        self.drop_read(Away::Changing);
    }
    /// Before every read, with a fresh look at the Git server. The number belongs to its answer.
    pub fn ask(&mut self) -> u64 {
        self.received = false;
        self.looked = false;
        self.drop_read(Away::Checking)
    }
    /// Before a read of the values only. What the Git server said last still counts.
    pub fn ask_values(&mut self) -> u64 {
        self.drop_read(Away::Checking)
    }
    /// Before a read because something happened on the host. That says nothing about the Git server, so what
    /// an operation has shown stays.
    pub fn ask_again(&mut self) -> u64 {
        self.ask_after(false)
    }
    /// After an operation of its own on the host. `received`: the operation has shown that the host has
    /// everything.
    pub(super) fn ask_after(&mut self, received: bool) -> u64 {
        self.received |= received;
        self.looked = false;
        self.drop_read(Away::Checking)
    }
    /// The host does not answer any more, so its last answer is an earlier one.
    pub fn lost(&mut self, why: String) {
        self.looked = false;
        self.drop_read(Away::Failed(why));
    }
    /// Takes the answer of a read, if nothing was asked or changed since.
    pub fn answered(&mut self, number: u64, answer: Result<HostRead, String>) -> bool {
        if number != self.asked || self.away != Some(Away::Checking) {
            return false;
        }
        self.away = match answer {
            Ok(mut read) => {
                let looked = self.last.as_ref().filter(|_| self.looked);
                if let (Server::NotAsked, Some(last)) = (&read.server, looked) {
                    read.keep_look(last);
                }
                if self.received && !matches!(read.server, Server::Answered(_)) {
                    read.server = Server::Received;
                }
                self.looked = matches!(read.server, Server::Answered(_));
                self.last = Some(Box::new(read));
                None
            }
            Err(why) => Some(Away::Failed(why)),
        };
        true
    }
}

/// The state of one setting on one host, in the order of the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Shared,
    Exception,
    OwnValue,
    YardDiffers,
    /// Its copy and the Git server have changes of their own, or it was changed by hand. Nothing else can be
    /// done with the shared settings there.
    Stuck,
    NotReceived,
    NotApplied,
    /// Something that is saved there is not on the Git server. It can be this setting.
    NotSent,
    NotKnown,
    Unknown,
    /// The next three are of a setting that is not shared or whose values add up.
    Default,
    NotShared,
    AddsUp,
}
impl State {
    pub fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::OwnValue
                | Self::YardDiffers
                | Self::Stuck
                | Self::NotReceived
                | Self::NotApplied
                | Self::NotSent
                | Self::NotKnown
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    NotAsked,
    NotOffered,
    /// Subyard does not compare this setting.
    NotTracked,
    Stopped,
    /// The yard has no instance.
    Missing,
    NotCompared,
    /// The question failed.
    Failed,
    /// Of a newer Subyard: when it takes effect is not known.
    NewerSubyard,
}
#[derive(Clone, Debug)]
pub struct YardCell {
    pub yard: String,
    pub value: Option<SettingValue>,
    /// Every place with a value, for the advanced details; the last one hides the others.
    pub layers: Vec<Layer>,
}
#[derive(Clone, Debug)]
pub struct Cell {
    pub host: HostKey,
    /// Of the host, for the user.
    pub name: String,
    pub state: State,
    /// Whether the values in force count when hosts are compared: all of them are known.
    pub compares: bool,
    /// Every yard was read and knows the setting.
    pub whole: bool,
    pub newer: Newer,
    /// Something that is saved there is not on the Git server, whatever the state is.
    pub unsent: bool,
    /// `newer` and `unsent` are by an answer of the Git server to this read.
    pub fresh: bool,
    /// In force on the host, apart from values of single yards. If every yard has the value of its
    /// template, that of the first one.
    pub value: Option<SettingValue>,
    /// Why the host has no current answer. The value and the yards are then from an earlier one: show
    /// them in grey.
    pub away: Option<Away>,
    /// Running yards that still have another value.
    pub apply: Vec<String>,
    /// Why it is not known for every other yard whether the value is applied.
    pub unproven: Option<Why>,
    /// The suggested one.
    pub action: Option<Action>,
    /// "Receive…" is offered too, because the host cannot tell whether newer settings wait.
    pub receive: bool,
    pub keep: Keep,
    pub yards: Vec<YardCell>,
    /// Yards that could not be read, with the reason.
    pub unread: Vec<(String, String)>,
}

impl Cell {
    pub fn needs_attention(&self) -> bool {
        self.state.needs_attention() || self.unsent
    }
    fn rank(&self) -> u8 {
        match self.state {
            _ if self.needs_attention() => 0,
            State::Unknown => 1,
            _ => 2,
        }
    }
}

/// `None` for a host that is not connected. Only a current answer can say that.
pub fn cell(name: &str, host: &Host) -> Option<Cell> {
    let current = host.read();
    if current.is_some_and(|read| matches!(read.link, Ok(Link::NotConnected))) {
        return None;
    }
    let read = current.or(host.earlier());
    let (apply, unproven) = current.map_or((vec![], None), |read| applied(name, read));
    let state = current.map_or(State::Unknown, |read| state(name, read, !apply.is_empty()));
    let newer = current.map_or(Newer::No, |read| read.newer(name));
    let unsent = current
        .and_then(HostRead::copy)
        .is_some_and(|copy| copy.unsent);
    let action = current.and_then(|read| Action::of(name, read, state, &apply));
    let any = read.and_then(|read| read.any(name));
    let yards = read.into_iter().flat_map(|read| read.readings(name));
    let unread = read.into_iter().flat_map(|read| &read.yards);
    Some(Cell {
        host: host.key.clone(),
        name: host.name.clone(),
        state,
        compares: current.is_some_and(|read| read.compares(name)),
        whole: current.is_some_and(|read| read.is_whole(name)),
        newer,
        unsent,
        fresh: current.is_some_and(HostRead::is_fresh),
        value: match read.and_then(|read| read.of_templates(name)) {
            Some(value) => Some(value),
            None => any
                .and_then(Reading::of_host)
                .map(|layer| layer.value.clone()),
        },
        away: host.away.clone(),
        receive: newer == Newer::CannotTell
            && !unsent
            && !matches!(state, State::Stuck | State::NotKnown)
            && action != Some(Action::Receive),
        keep: current.map_or(Keep::No, |read| Keep::of(name, read)),
        action,
        apply,
        unproven,
        yards: yards
            .map(|(yard, reading)| YardCell {
                yard: yard.name.clone(),
                value: reading.value.clone(),
                layers: reading.layers.clone(),
            })
            .collect(),
        unread: unread
            .filter_map(|yard| Some((yard.name.clone(), yard.settings.as_ref().err()?.clone())))
            .collect(),
    })
}

fn state(name: &str, read: &HostRead, applies: bool) -> State {
    let copy = match &read.link {
        _ if read.lacks(name) => return State::NotKnown,
        Ok(Link::Connected(copy)) => copy,
        _ => return State::Unknown,
    };
    let Some(any) = read.any(name) else {
        return State::Unknown;
    };
    if copy.stuck.is_some() {
        return State::Stuck;
    }
    if read.newer(name) == Newer::Waits {
        return State::NotReceived;
    }
    let mut layers = read.readings(name).flat_map(|(_, reading)| &reading.layers);
    if layers.any(|layer| layer.place == Place::Elsewhere) {
        return State::Unknown;
    }
    let host = any.of_host().map_or(Place::Default, |layer| layer.place);
    let above = read.in_the_way(name).map(|(place, _)| place);
    let of_a_yard = |(_, reading): (_, &Reading)| {
        let mut layers = reading.layers.iter();
        layers.any(|layer| layer.place.of_a_yard())
    };
    let state = match host {
        _ if any.adds_up => State::AddsUp,
        _ if any.at(Place::Shared).is_none() => match above {
            None => State::Default,
            Some(_) => State::NotShared,
        },
        Place::SavedForAll | Place::SavedForHost => State::OwnValue,
        _ if read.readings(name).any(of_a_yard) => State::YardDiffers,
        Place::Exception => State::Exception,
        _ => State::Shared,
    };
    match state {
        State::OwnValue | State::YardDiffers => state,
        _ if applies => State::NotApplied,
        _ if copy.unsent => State::NotSent,
        // A yard that was not read could have any value.
        _ if !read.is_whole(name) => State::Unknown,
        _ => state,
    }
}

/// The running yards that have another value installed, and why the rest is not known. Only the
/// comparison of the same read counts.
fn applied(name: &str, read: &HostRead) -> (Vec<String>, Option<Why>) {
    let (mut left, mut unproven) = (vec![], None);
    for (yard, reading) in read.readings(name) {
        let why = match reading.application {
            SettingApplication::NextCommand => continue,
            SettingApplication::Unknown(_) => Some(Why::NewerSubyard),
            SettingApplication::YardInit | SettingApplication::ConfigApply => {
                match compared(&read.applied, &yard.name, name) {
                    Ok(true) => None,
                    Ok(false) if yard.running == Running::Yes => {
                        left.push(yard.name.clone());
                        None
                    }
                    Ok(false) => Some(Why::Stopped),
                    Err(why) => Some(why),
                }
            }
        };
        unproven = unproven.or(why);
    }
    (left, unproven)
}
/// Whether the yard has what is configured.
fn compared(applied: &AppliedRead, yard: &str, name: &str) -> Result<bool, Why> {
    let (tracked, complete, yards) = match applied {
        AppliedRead::NotAsked => return Err(Why::NotAsked),
        AppliedRead::Unavailable(_) => return Err(Why::NotOffered),
        AppliedRead::Failed(_) => return Err(Why::Failed),
        AppliedRead::Read {
            tracked,
            complete,
            yards,
        } => (tracked, *complete, yards),
    };
    if !tracked.contains(name) {
        return Err(Why::NotTracked);
    }
    let answer = yards.get(yard).filter(|_| complete);
    let answer = answer.ok_or(Why::NotCompared)?;
    // In the order of the contract.
    match answer.state {
        _ if answer.differences.contains(name) => Ok(false),
        YardState::Stopped => Err(Why::Stopped),
        YardState::Missing => Err(Why::Missing),
        YardState::Compared if !answer.unknown.contains(name) => Ok(true),
        _ => Err(Why::NotCompared),
    }
}

/// The rows of the page: every setting that may be shared, as any host reported it.
pub fn names(hosts: &[Host]) -> Vec<String> {
    let reads = hosts
        .iter()
        .filter_map(|host| host.read().or(host.earlier()));
    let yards = reads.flat_map(|read| read.yards.iter());
    let settings = yards.filter_map(|yard| yard.settings.as_ref().ok());
    let shareable = settings
        .flatten()
        .filter(|(_, reading)| reading.shareable)
        .map(|(name, _)| name.clone());
    shareable.collect::<BTreeSet<_>>().into_iter().collect()
}

/// The hosts of one setting; those that need attention come first.
pub fn cells(name: &str, hosts: &[Host]) -> Vec<Cell> {
    let cells = hosts.iter().filter_map(|host| cell(name, host));
    let mut cells: Vec<_> = cells.collect();
    cells.sort_by_key(Cell::rank);
    cells
}

/// The row that is offered next, for the button that is suggested. A pure function of the latest
/// answers: nothing is stored, and nothing has to be continued. What Veranda can do itself comes before a
/// host that needs something else first, and last comes a host that cannot tell whether it has everything.
pub fn next(name: &str, hosts: &[Host]) -> Option<Cell> {
    let opens = |cell: &Cell| {
        let action = cell.action.as_ref();
        action.is_some_and(|action| action.request(name).is_some())
    };
    let order = |cell: &Cell| match cell.needs_attention() {
        true if opens(cell) => Some(0),
        true if cell.action.is_some() => Some(1),
        false if cell.receive || cell.action == Some(Action::Receive) => Some(2),
        _ => None,
    };
    let cells = cells(name, hosts).into_iter();
    let cells = cells.filter_map(|cell| Some((order(&cell)?, cell)));
    let mut cell = cells.min_by_key(|(order, _)| *order)?.1;
    cell.action = cell.action.or(Some(Action::Receive));
    Some(cell)
}

/// A setting now, against what a dialog shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Still {
    Unchanged,
    Changed,
    /// Something was not read or is not shown in full.
    CannotVerify,
}
type Seen<'a> = (Option<&'a SettingValue>, &'a [Layer]);
/// The host is read again before the plan of a dialog: a plan says what it replaces only for what it
/// receives, so an older value in the dialog would go unnoticed.
pub fn still(name: &str, shown: &HostRead, now: &HostRead) -> Still {
    // By yard: `Err` if it was not read, `None` if the setting is not there.
    fn yards<'a>(
        name: &str,
        read: &'a HostRead,
    ) -> BTreeMap<&'a str, Result<Option<Seen<'a>>, ()>> {
        let seen = |yard: &'a YardRead| {
            let all = yard.settings.as_ref().map_err(|_| ())?;
            Ok(all
                .get(name)
                .map(|it| (it.value.as_ref(), it.layers.as_slice())))
        };
        let yards = read.yards.iter();
        yards.map(|yard| (yard.name.as_str(), seen(yard))).collect()
    }
    let (before, after) = (yards(name, shown), yards(name, now));
    let differs = before
        .iter()
        .any(|(yard, before)| match (before, after.get(yard)) {
            (Ok(before), Some(Ok(after))) => before != after,
            (_, None) => true,
            _ => false,
        });
    if differs || after.keys().any(|yard| !before.contains_key(yard)) {
        return Still::Changed;
    }
    let hides = |(_, reading): (_, &Reading)| {
        let mut values = reading.layers.iter().map(|layer| &layer.value);
        reading.value == Some(SettingValue::Hidden) || values.any(|it| *it == SettingValue::Hidden)
    };
    let whole = shown.is_whole(name) && now.is_whole(name);
    match whole && !now.readings(name).any(hides) {
        true => Still::Unchanged,
        false => Still::CannotVerify,
    }
}
