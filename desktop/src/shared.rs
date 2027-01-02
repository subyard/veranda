//! "Shared settings": the settings that several hosts can share, host beside host. The latest answer
//! of each host is all there is: nothing is stored, and nothing has to be continued. [`page`] has
//! what the page shows of it, [`joining`] how a host is connected.
pub mod joining;
pub mod page;

use crate::model::{self, Model, Phase};
use crate::settings::{change, Change};
use crate::state::StateKey;
use crate::status::{failure, HostState};
use std::collections::{BTreeMap, BTreeSet};
use veranda_lib::client::{AlsoAsk, Setting};
use veranda_lib::functions::Function;
use veranda_lib::local_fleet::NativeError;
use veranda_lib::shared::plan::{
    ended, others, peer, same_repository, save_for_all, Peer, Request,
};
use veranda_lib::shared::state::{
    still, Away, Copy, Host, HostKey, HostRead, Link, News, Place, Server, SettingValue, Still,
    Stuck,
};
use veranda_lib::shared::texts;

/// A host to read. The number belongs to its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub host: HostKey,
    pub number: u64,
    pub ask: AlsoAsk,
}
/// The page needs everything. The dialog of a setting needs the values only.
const ALL: AlsoAsk = AlsoAsk {
    server: true,
    applied: true,
    unsent: false,
};
const VALUES: AlsoAsk = AlsoAsk {
    server: false,
    applied: false,
    unsent: false,
};
/// The dialog, if only the host's own count speaks against a save: that can be old.
const LOOK: AlsoAsk = AlsoAsk {
    server: true,
    ..VALUES
};

/// Whether a host can have shared settings: Subyard is there, as far as Veranda knows.
fn takes_part(host: &model::Host) -> bool {
    let there = |error: &NativeError| error.code != "yard_not_found";
    host.connection.is_some() || host.error().map_or(host.snapshot.is_some(), there)
}
/// The page is about several hosts.
pub fn offered(model: &Model) -> bool {
    model.hosts.iter().filter(|host| takes_part(host)).count() > 1
}

/// The dialog of a setting that may be saved for all hosts.
struct Draft {
    host: HostKey,
    setting: String,
    /// The answer that belongs to what the dialog shows.
    shown: Option<HostRead>,
    /// The value that is saved for all as soon as the host was read once more.
    save: Option<String>,
    /// Why the last attempt did not go on.
    said: Option<String>,
    /// The Git server was asked for this dialog.
    looked: bool,
    /// "Review again": there is no dialog, and the values are those that it showed.
    again: bool,
}
/// How an operation ended, as far as the shared settings are concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    /// It failed, was cancelled, or nobody knows.
    NotDone,
    /// The host never got it, or says that it started nothing.
    NotStarted,
}
/// What to tell after an operation if its host has something unsent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsent {
    /// It is what the operation saved, by an answer of the Git server.
    pub saved: bool,
    pub text: String,
}
/// Whether the dialog of a setting can save for all hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForAll {
    /// There is nothing to choose.
    No,
    /// Not known yet.
    Reading,
    Closed(String),
    Open {
        /// Who takes the value.
        text: String,
        /// The shared value now, if there is one.
        value: Option<String>,
    },
}
/// What the answer to a question brings about.
#[derive(Debug, PartialEq, Eq)]
pub enum Then {
    Nothing,
    /// The dialog knows what the host has now.
    Shown,
    /// The dialog shows something else than the host has.
    ReadAgain,
    /// The Git server has to be asked first.
    Look(Question),
    /// The user asked for it, and nothing changed since.
    Save(HostKey, Request),
}

#[derive(Default)]
pub struct SharedHosts {
    hosts: Vec<Host>,
    /// The host IDs as the window knows them, also of hosts that did not answer.
    ids: BTreeMap<HostKey, String>,
    /// To be read as soon as the connection of the host is there.
    wanted: BTreeSet<HostKey>,
    /// The same, because something happened there.
    stirred: BTreeSet<HostKey>,
    /// The same for a connection that is being prepared. Leaving the page does not change that.
    due: BTreeSet<HostKey>,
    /// A dialog or a plan of a connection is open, so an answer that is missing is asked for.
    joins: bool,
    /// Without a connection now. They are read again when it comes back.
    lost: BTreeSet<HostKey>,
    draft: Option<Draft>,
    /// Their last save for all did not go through, so what they have not sent is of interest.
    owes: BTreeSet<HostKey>,
    /// What the last questions asked for, until a host answers. A newer question asks for that too, so
    /// that none replaces a stronger one.
    needs: BTreeMap<HostKey, AlsoAsk>,
    /// When the Git server was looked at last.
    looks: BTreeMap<HostKey, String>,
    /// An address that was typed for a host and not used yet.
    kept: Option<(HostKey, String)>,
    /// The last one that a host was connected to, with the name of the user.
    typed: Option<String>,
    changes: u64,
}
impl SharedHosts {
    pub fn hosts(&self) -> &[Host] {
        &self.hosts
    }
    /// Another number means that the page shows something else.
    pub fn changes(&self) -> u64 {
        self.changes
    }
    fn host(&self, key: &HostKey) -> Option<&Host> {
        self.hosts.iter().find(|host| host.key == *key)
    }
    pub fn read(&self, key: &HostKey) -> Option<&HostRead> {
        self.host(key)?.read()
    }
    /// Reads every host for the page.
    pub fn open(&mut self) {
        self.wanted = self.hosts.iter().map(|host| host.key.clone()).collect();
    }
    /// Reads one of them again, as soon as its connection is there.
    pub fn want(&mut self, key: &HostKey) {
        self.wanted.insert(key.clone());
    }
    /// A host gave its answer at this time.
    pub fn looked(&mut self, key: &HostKey, at: String) {
        if self.read(key).is_some_and(HostRead::is_fresh) {
            self.looks.insert(key.clone(), at);
        }
    }
    /// Something happened on a host of the open page.
    pub fn stirred(&mut self, key: &HostKey) {
        self.stirred.insert(key.clone());
    }
    /// It is to be read again, so its last answer is an old one.
    fn marked(&self, key: &HostKey) -> bool {
        let marks = [&self.wanted, &self.stirred, &self.due];
        marks.iter().any(|marks| marks.contains(key))
    }
    /// The host is being read, or will be. One that was not read is asked only for a reason.
    pub fn checks(&self, key: &HostKey) -> bool {
        let away = self.host(key).and_then(Host::away);
        match away {
            Some(Away::Checking | Away::Changing) => true,
            Some(Away::NotRead) => self.joins || self.marked(key),
            Some(Away::Failed(_)) | None => self.marked(key),
        }
    }
    /// The page is not shown any more.
    pub fn leave(&mut self) {
        self.wanted.clear();
        self.stirred.clear();
    }
    /// Follows the hosts of the window. A host is read only while its connection works, which the
    /// window finds out by itself.
    pub fn follow(&mut self, model: &Model, open: bool) -> Vec<Question> {
        let ids = model.hosts.iter().filter(|host| takes_part(host));
        let ids = ids.filter_map(|host| {
            let key = HostKey(host.connection.clone());
            Some((key, host.host_id()?.to_owned()))
        });
        self.ids = ids.collect();
        let mut known = std::mem::take(&mut self.hosts);
        let before = known.len();
        let mut same = true;
        for (place, host) in model
            .hosts
            .iter()
            .filter(|host| takes_part(host))
            .enumerate()
        {
            let key = HostKey(host.connection.clone());
            let old = known.iter().position(|old| old.key == key);
            same &= old == Some(0) && place < before;
            let mut own = match old {
                Some(at) => known.remove(at),
                None => {
                    if open || self.joins {
                        self.wanted.insert(key.clone());
                    }
                    Host::new(key, &host.label)
                }
            };
            same &= own.name == host.label;
            own.name = host.label.clone();
            self.hosts.push(own);
        }
        if !same || !known.is_empty() {
            self.changes += 1;
        }
        let mut questions = vec![];
        for host in model.hosts.iter().filter(|host| takes_part(host)) {
            let key = HostKey(host.connection.clone());
            if let Some(why) = why_away(host) {
                self.wanted.remove(&key);
                self.stirred.remove(&key);
                self.due.remove(&key);
                self.lost.insert(key.clone());
                self.lose(&key, why, failure(host) == Some(HostState::KeyChanged));
                continue;
            }
            let back = self.lost.remove(&key);
            if back && (open || self.joins) {
                self.wanted.insert(key.clone());
            }
            let own = self.host(&key).and_then(Host::away).cloned();
            let ready =
                host.phase == Phase::Idle && host.snapshot.is_some() && own != Some(Away::Changing);
            if !ready {
                continue;
            }
            // The dialog names every host, also one whose connection was not there when it opened.
            let named = self.draft.is_some() && (back || own == Some(Away::NotRead));
            let stirred = self.stirred.remove(&key);
            // After a change on the Git server a host is read when it is back, whatever is open.
            let owed = back && self.needs.get(&key).is_some_and(|needs| needs.server);
            let page = self.for_page(&key);
            let due = self.due.remove(&key) || self.joins && own == Some(Away::NotRead);
            if self.wanted.remove(&key) || due {
                questions.extend(self.ask(&key, page));
            } else if stirred {
                questions.extend(self.ask_with(&key, page, Host::ask_again));
            } else if named || owed {
                questions.extend(self.ask_with(&key, VALUES, Host::ask_values));
            }
        }
        questions
    }
    /// Another machine may answer behind a changed key, so nothing that was known counts for it.
    fn lose(&mut self, key: &HostKey, why: String, forget: bool) {
        let Some(own) = self.hosts.iter_mut().find(|host| host.key == *key) else {
            return;
        };
        let forget = forget && own.earlier().or(own.read()).is_some();
        if own.away() == Some(&Away::Failed(why.clone())) && !forget {
            return;
        }
        if forget {
            *own = Host::new(own.key.clone(), &own.name);
        }
        own.lost(why);
        self.changes += 1;
    }
    fn ask(&mut self, key: &HostKey, ask: AlsoAsk) -> Option<Question> {
        self.ask_with(key, ask, Host::ask)
    }
    fn ask_with(
        &mut self,
        key: &HostKey,
        ask: AlsoAsk,
        number: fn(&mut Host) -> u64,
    ) -> Option<Question> {
        let own = self.hosts.iter_mut().find(|host| host.key == *key)?;
        self.changes += 1;
        let number = number(own);
        Some(self.question(key.clone(), number, ask))
    }
    /// The page shows what became of a save that did not go through.
    fn for_page(&self, key: &HostKey) -> AlsoAsk {
        let unsent = self.owes.contains(key);
        AlsoAsk { unsent, ..ALL }
    }
    fn question(&mut self, host: HostKey, number: u64, ask: AlsoAsk) -> Question {
        let needs = self.needs.entry(host.clone()).or_default();
        needs.server |= ask.server;
        needs.applied |= ask.applied;
        needs.unsent |= ask.unsent;
        let ask = *needs;
        Question { host, number, ask }
    }
    pub fn answered(
        &mut self,
        key: &HostKey,
        number: u64,
        answer: Result<HostRead, String>,
    ) -> Then {
        let Some(own) = self.hosts.iter_mut().find(|host| host.key == *key) else {
            return Then::Nothing;
        };
        if !own.answered(number, answer) {
            return Then::Nothing;
        }
        self.changes += 1;
        let now = own.read().cloned();
        if now.is_some() {
            self.needs.remove(key);
        }
        let sent = |read: &HostRead| read.is_fresh() && read.copy().is_some_and(|it| !it.unsent);
        if now.as_ref().is_some_and(sent) {
            self.owes.remove(key);
        }
        let Some(draft) = self.draft.as_mut().filter(|draft| draft.host == *key) else {
            return Then::Nothing;
        };
        let save = draft.save.take();
        let Some(now) = now else {
            draft.said = save.map(|_| "The host could not be read, so nothing was asked.".into());
            return Then::Nothing;
        };
        let (Some(value), Some(shown)) = (save, &draft.shown) else {
            if !draft.looked && counts_against(&now) {
                draft.looked = true;
                let look = self.ask(key, LOOK);
                return look.map_or(Then::Nothing, Then::Look);
            }
            draft.shown = Some(now);
            return Then::Shown;
        };
        let compared = still(&draft.setting, shown, &now);
        draft.said = texts::still(compared).map(Into::into);
        match compared {
            Still::Unchanged => {
                let request = save_for_all(&draft.setting, Some(&value));
                Then::Save(key.clone(), request)
            }
            Still::Changed => {
                draft.shown = Some(now);
                Then::ReadAgain
            }
            Still::CannotVerify if draft.again => {
                draft.shown = Some(now);
                Then::ReadAgain
            }
            Still::CannotVerify => Then::Nothing,
        }
    }

    /// Something is being done to the host. What was read before counts no more.
    pub fn changing(&mut self, key: &HostKey) {
        if let Some(own) = self.hosts.iter_mut().find(|host| host.key == *key) {
            own.changing();
            self.changes += 1;
        }
    }
    /// An operation ended on the host. Returns whom to read again: after a change on the Git server
    /// every host of the repository, whatever is on the screen; otherwise this host for the open page.
    pub fn ended(
        &mut self,
        model: &Model,
        key: &HostKey,
        request: &Request,
        end: End,
        page: bool,
    ) -> Vec<Question> {
        let save = request.saves_for_all().is_some();
        let failed = save && end == End::NotDone;
        if failed {
            self.owes.insert(key.clone());
        } else if save && end == End::Done {
            self.owes.remove(key);
            if let Some(needs) = self.needs.get_mut(key) {
                needs.unsent = false;
            }
        }
        let asked = ended(key, request, end == End::Done, &mut self.hosts);
        self.changes += 1;
        let mut questions = vec![];
        for (host, number) in asked {
            let mut hosts = model.hosts.iter();
            let away = hosts
                .find(|other| other.connection == host.0)
                .and_then(why_away);
            if page || request.publishes() {
                let ask = match page || failed && host == *key {
                    true => self.for_page(&host),
                    false => ALL,
                };
                questions.push(self.question(host.clone(), number, ask));
            }
            if let Some(why) = away {
                questions.retain(|question| question.host != host);
                self.lose(&host, why, false);
            }
        }
        questions
    }

    /// The dialog of a setting opens on this host. The other hosts are read for their names only.
    pub fn draft(&mut self, model: &Model, key: &HostKey, setting: &str) -> Vec<Question> {
        // After "Review again" the dialog says why it is open.
        let old = self.draft.take().filter(|old| {
            let same = old.host == *key && old.setting == setting;
            old.again && same
        });
        self.draft = Some(Draft {
            host: key.clone(),
            setting: setting.into(),
            shown: None,
            save: None,
            said: old.and_then(|old| old.said),
            looked: false,
            again: false,
        });
        let answers = |host: &&model::Host| {
            let read = host.snapshot.is_some() && why_away(host).is_none();
            takes_part(host) && read && host.phase == Phase::Idle
        };
        let keys = model.hosts.iter().filter(answers);
        let keys: Vec<_> = keys.map(|host| HostKey(host.connection.clone())).collect();
        let keys = keys
            .into_iter()
            .filter(|other| other == key || self.read(other).is_none());
        let keys: Vec<_> = keys.collect();
        keys.iter()
            .filter_map(|key| self.ask_for_draft(key))
            .collect()
    }
    /// The dialog needs the values only, but a connection that is open needs the Git server in every answer.
    fn ask_for_draft(&mut self, key: &HostKey) -> Option<Question> {
        match self.joins {
            true => self.ask(key, LOOK),
            false => self.ask_with(key, VALUES, Host::ask_values),
        }
    }
    pub fn drop_draft(&mut self) {
        self.draft = None;
    }
    /// No dialog of a setting is open. A save that is reviewed again needs none.
    pub fn no_dialog(&mut self) {
        self.draft = self.draft.take().filter(|draft| draft.again);
    }
    /// What the dialog showed, for a later attempt.
    pub fn basis(&self) -> Option<Box<HostRead>> {
        self.draft.as_ref()?.shown.clone().map(Box::new)
    }
    /// A save is being reviewed again.
    pub fn again(&self) -> bool {
        self.draft.as_ref().is_some_and(|draft| draft.again)
    }
    /// A save was reviewed again and is not the same any more: its dialog is about to open.
    pub fn returns(&self) -> bool {
        self.again() && !self.saving()
    }
    /// The same save once more, against what its dialog showed.
    pub fn save_again(
        &mut self,
        key: &HostKey,
        (setting, value): (&str, &str),
        basis: Box<HostRead>,
    ) -> Option<Question> {
        self.draft = Some(Draft {
            host: key.clone(),
            setting: setting.into(),
            shown: Some(*basis),
            save: Some(value.into()),
            said: None,
            looked: true,
            again: true,
        });
        self.ask_for_draft(key)
    }
    /// The user wants to save this for all: the host is read once more, and then [`Then::Save`].
    pub fn save(&mut self, key: &HostKey, value: &str) -> Option<Question> {
        let draft = self.draft.as_mut().filter(|draft| draft.host == *key)?;
        draft.shown.as_ref()?;
        draft.save = Some(value.into());
        draft.said = None;
        self.ask_for_draft(key)
    }
    /// The host is read once more before a save.
    pub fn saving(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.save.is_some())
    }
    /// Why the last save did not go on.
    pub fn said(&self) -> Option<&str> {
        self.draft.as_ref()?.said.as_deref()
    }
    /// Whether the value of a host can be saved for all, from the dialog that shows this setting.
    pub fn for_all(&self, key: &HostKey, setting: &Setting) -> ForAll {
        let draft = self.draft.as_ref();
        let Some(draft) = draft.filter(|draft| {
            draft.host == *key
                && draft.setting == setting.name()
                && setting.syncable()
                && change(setting, "shared") == Change::Allowed
        }) else {
            return ForAll::No;
        };
        let Some(own) = self.host(key) else {
            return ForAll::No;
        };
        if let Some(Away::Failed(why)) = own.away() {
            return ForAll::Closed(why.clone());
        }
        let Some(read) = &draft.shown else {
            return ForAll::Reading;
        };
        let copy = match &read.link {
            Ok(Link::NotConnected) => return ForAll::No,
            Ok(Link::Connected(copy)) => copy,
            _ => return ForAll::Closed(texts::standing_of(read)),
        };
        // Without a fresh answer the plan of the host decides.
        let open = copy.stuck.is_some() || copy.unsent;
        if open && (read.is_fresh() || copy.stuck == Some(Stuck::Changed)) {
            return ForAll::Closed(texts::standing_of(read));
        }
        if let Err(needs) = read.subyard.offers(Function::ReceiveAndSave) {
            return ForAll::Closed(needs.text);
        }
        if !read.agrees(setting) {
            return ForAll::Closed(texts::still(Still::Changed).unwrap_or_default().into());
        }
        let name = setting.name();
        let mut lines = self.peers(key, name);
        if copy.behind > 0 {
            lines.push("This host receives what is newer in the same plan.".into());
        }
        if read.in_the_way(name).is_some() {
            lines.push("Here a stronger value stays in force until it is removed.".into());
        }
        let any = read.any(name);
        let value = any
            .and_then(|any| any.at(Place::Shared))
            .and_then(|value| value.text());
        ForAll::Open {
            text: lines.join("\n"),
            value: value.map(Into::into),
        }
    }
    /// What a new shared value means for the other hosts, in one line for each kind.
    fn peers(&self, key: &HostKey, name: &str) -> Vec<String> {
        let mut kinds: BTreeMap<Peer, Vec<(&str, Option<&str>)>> = BTreeMap::new();
        let mut checking = vec![];
        for host in self.hosts.iter().filter(|host| host.key != *key) {
            match host.away() {
                Some(Away::Failed(_)) => {
                    let unknown = kinds.entry(Peer::Unknown).or_default();
                    unknown.push((&host.name, None));
                }
                Some(_) => checking.push(&*host.name),
                None => {}
            }
        }
        for host in others(key, &self.hosts) {
            let Some(read) = host.read() else { continue };
            for kind in peer(name, read) {
                let at = self.looks.get(&host.key).map(String::as_str);
                let at = at.filter(|_| read.kept && kind == Peer::Unsent(false));
                kinds.entry(kind).or_default().push((&host.name, at));
            }
        }
        let line = |(kind, hosts): (&Peer, &Vec<(&str, Option<&str>)>)| {
            let at = hosts[0].1;
            let names = hosts.iter().map(|(name, time)| match time {
                Some(time) if hosts.iter().any(|host| host.1 != at) => format!("{name} ({time})"),
                _ => (*name).into(),
            });
            let names: Vec<String> = names.collect();
            let at = at.filter(|_| hosts.iter().all(|host| host.1 == at));
            let names: Vec<_> = names.iter().map(String::as_str).collect();
            texts::peers(*kind, at, &names)
        };
        let mut lines: Vec<_> = kinds.iter().map(line).collect();
        if !checking.is_empty() {
            lines.push(texts::checking(&checking));
        }
        if lines.is_empty() {
            let none = "Veranda sees no other host that follows the same shared settings.";
            lines.push(none.into());
        }
        lines
    }
    /// Whether the last reading of its host shows what this change was for, and nothing
    /// waits there. A reading from before the end of an operation does not count, see [`Self::ended`].
    pub fn shows(&self, key: &StateKey, request: &Request) -> bool {
        let own = self.host(&HostKey(key.connection.clone()));
        let read = own.and_then(Host::read);
        let Some(read) = read.filter(|read| read.host_id == key.host) else {
            return false;
        };
        let sent = |copy: &Copy| !copy.unsent && copy.stuck.is_none();
        let shown = request.for_all().and_then(|(name, value)| {
            let value = value.map(|value| SettingValue::Text(value.into()));
            let now = read.any(name)?.at(Place::Shared);
            Some(SettingValue::same(now, value.as_ref()))
        });
        // It follows that repository now. An address that is hidden is no other one.
        let connects = request.connects().is_some_and(|(address, _)| {
            let copy = read.copy();
            copy.is_some_and(|copy| {
                same_repository(&copy.address, address)
                    || !same_repository(&copy.address, &copy.address)
            })
        });
        read.copy().is_some_and(sent) && (shown == Some(true) || connects)
    }
    /// What to tell after this operation, once its host was read again: the inner `None` if nothing
    /// waits there. `before` is what was told until now; only a list of what waits there changes whether it
    /// is about what the operation saved.
    pub fn not_sent(
        &self,
        key: &HostKey,
        request: &Request,
        before: Option<&Unsent>,
    ) -> Option<Option<Unsent>> {
        let own = self.host(key)?;
        let read = own.read()?;
        let copy = read.copy()?;
        if !copy.unsent {
            return Some(None);
        }
        let (name, value) = request.saves_for_all().unzip();
        let value = value.map(|value| SettingValue::Text(value.into()));
        let saved = match &read.server {
            Server::Answered(News {
                unsent: Some(list), ..
            }) => name.is_some_and(|name| {
                let listed = list.get(name).cloned().flatten();
                listed.is_some() && listed == value
            }),
            _ => before.is_some_and(|before| before.saved),
        };
        let title = crate::wording::named(name.unwrap_or_default());
        let host = crate::wording::within(&own.name);
        Some(Some(Unsent {
            saved,
            text: texts::save_not_sent(host, &title, saved, copy),
        }))
    }
}

/// Only the host's own count, which can be old, speaks against a save there.
fn counts_against(read: &HostRead) -> bool {
    let counts =
        |copy: &Copy| copy.stuck != Some(Stuck::Changed) && (copy.unsent || copy.stuck.is_some());
    !read.is_fresh()
        && read.subyard.offers(Function::ReceiveAndSave).is_ok()
        && read.copy().is_some_and(counts)
}

/// Why nothing can be read from a host now.
fn why_away(host: &model::Host) -> Option<String> {
    failure(host)?;
    let title = crate::failure::reason(host.error()?, &host.label).0;
    Some(format!("{title}."))
}

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
