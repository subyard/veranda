//! Connecting a host to the shared settings: the first one starts the list in an empty repository,
//! the others join it one after another. Everything here follows from the latest answers of the
//! hosts, so leaving in the middle needs no note of its own.
use super::page::apart;
use super::SharedHosts;
use crate::repository::{has_user, USER_MISSING};
use crate::wording::{on, within};
use veranda_lib::functions::Function;
use veranda_lib::shared::joining::{joins, knows, Joined, Repository, Untold};
use veranda_lib::shared::plan::{another_repository, same_repository};
use veranda_lib::shared::state::{Away, Broken, Copy, Host, HostKey, HostRead, Link};
use veranda_lib::shared::texts;

/// What a connection means for the values of its host. The dialog says it before the plan, and the
/// plan is shown with it, because the host names only the files that arrive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    pub text: String,
    /// What the host has to have before it can make the plan.
    pub needs: Option<String>,
    /// Each setting whose value in force changes, with both values.
    pub values: Vec<(String, String)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// Not known yet.
    Reading,
    Closed(String),
    Open(Join),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Yes,
    /// Not known yet.
    Reading,
    No,
}

fn copy(host: &Host) -> Option<&Copy> {
    host.read().or(host.earlier())?.copy()
}
/// The last answer of a host that was connected, also if its copy cannot be used.
fn registered(host: &Host) -> Option<&HostRead> {
    let read = host.read().or(host.earlier())?;
    matches!(read.link, Ok(Link::Connected(_) | Link::Broken(_))).then_some(read)
}

impl SharedHosts {
    /// The hosts that can be connected, in the order of the window.
    pub fn apart(&self) -> impl Iterator<Item = &Host> {
        self.hosts().iter().filter(|host| apart(host))
    }
    /// The same by the last answer, which stays while a host is read again.
    pub fn candidates(&self) -> Vec<&Host> {
        let free = |host: &&Host| {
            let read = host.read().or(host.earlier());
            read.is_some_and(|read| matches!(read.link, Ok(Link::NotConnected)))
        };
        self.hosts().iter().filter(free).collect()
    }
    /// A dialog or a plan of a connection is open: see [`Self::checks`].
    pub fn joins(&mut self, open: bool) {
        self.joins = open;
    }
    /// The dialog opens: every host can have something to say about it.
    pub fn read_to_join(&mut self) {
        self.due = self.hosts().iter().map(|host| host.key.clone()).collect();
    }
    /// The plan is asked for: reads this host once more, and the others that decide about it.
    pub fn read_to_confirm(&mut self, key: &HostKey) {
        let twin = self.ids.get(key).and_then(|id| self.twin(key, id));
        let twin = twin.map(|host| host.key.clone());
        let decides = |host: &&Host| {
            let unread = host.read().is_none() && !matches!(host.away(), Some(Away::Failed(_)));
            host.key == *key
                || twin.as_ref() == Some(&host.key)
                || unread
                || registered(host).is_some()
        };
        let hosts = self.hosts().iter().filter(decides);
        self.due = hosts.map(|host| host.key.clone()).collect();
    }
    /// The answer of a host that is not about to be read again.
    pub fn current(&self, key: &HostKey) -> Option<&HostRead> {
        self.read(key).filter(|_| !self.marked(key))
    }
    /// Why no host can be chosen to start the list, if that is so.
    pub fn no_start(&self) -> Option<String> {
        if !self.candidates().is_empty() {
            return None;
        }
        let hosts = self.hosts().iter();
        let hosts = hosts.map(|host| format!("{}: {}", host.name, texts::standing(host)));
        let lines = std::iter::once("No host can start the list now.".to_owned()).chain(hosts);
        Some(lines.collect::<Vec<_>>().join("\n"))
    }
    /// The user typed an address, and it was not used yet.
    pub fn keep_address(&mut self, kept: Option<(HostKey, String)>) {
        if self.kept != kept {
            self.kept = kept;
            self.changes += 1;
        }
    }
    pub fn kept_address(&self) -> Option<&(HostKey, String)> {
        self.kept.as_ref()
    }
    /// A host was connected to this address. Subyard shows it without the name of the user.
    pub fn connected_to(&mut self, address: &str) {
        self.typed = Some(address.into());
    }
    /// The address that the connected hosts follow, as the next one needs it.
    pub fn address(&self) -> Option<String> {
        let shown = self.hosts().iter().filter_map(copy);
        let mut shown = shown
            .map(|copy| &copy.address)
            .filter(|shown| same_repository(shown, shown));
        let first = shown.next()?;
        let typed = self.typed.as_ref();
        let typed = typed.filter(|typed| same_repository(first, typed));
        Some(typed.unwrap_or(first).clone())
    }
    /// What the address lacks, if it is one that Subyard showed.
    pub fn lacks_user(&self, address: &str) -> Option<&'static str> {
        let shown = self.hosts().iter().filter_map(copy);
        let mut shown = shown.map(|copy| copy.address.as_str());
        let known = shown.any(|shown| shown == address) && self.typed.as_deref() != Some(address);
        (known && !has_user(address)).then_some(USER_MISSING)
    }
    /// The user has to say whether the repository is empty: no host is known to follow it.
    pub fn asks(&self, address: &str) -> bool {
        let mut known = self.hosts().iter().filter_map(copy);
        !known.any(|copy| same_repository(&copy.address, address))
    }

    /// The other hosts that follow this address, by their last answer.
    fn followers<'a>(
        &'a self,
        key: &'a HostKey,
        address: &'a str,
    ) -> impl Iterator<Item = &'a Host> + 'a {
        let follows =
            |other: &Host| copy(other).is_some_and(|it| same_repository(&it.address, address));
        let others = self.hosts().iter().filter(|other| other.key != *key);
        others.filter(move |other| follows(other))
    }
    /// The other host with this ID. Saved connections have different ones, so it can only be this
    /// computer and one server.
    fn twin(&self, key: &HostKey, id: &str) -> Option<&Host> {
        let same = |other: &&Host| {
            other.key != *key && self.ids.get(&other.key).is_some_and(|other| other == id)
        };
        self.hosts().iter().find(same)
    }
    /// Exceptions are kept by the host ID. Only an answer that the twin is connected closes the offer: it
    /// can be the same machine under another address. Otherwise what is to be said of it, if anything.
    fn twin_allows(
        &self,
        host: &Host,
        read: &HostRead,
        address: &str,
    ) -> Result<Option<String>, Told> {
        let id = &read.host_id;
        let Some(twin) = self.twin(&host.key, id) else {
            return Ok(None);
        };
        let other = within(&twin.name);
        let refused = |connected: &str| {
            Err(Told::Closed(format!(
                "{} and {other} have the same name for Subyard, “{id}”, and {other} {connected}. Exceptions are kept by that name, so the two would share one set.",
                host.name
            )))
        };
        let silent = |why: &str| {
            Ok(Some(format!(
                "{} has the same name for Subyard, “{id}”, and {why}, so it is not known whether it follows these settings. If it does, the two share one set of exceptions.",
                twin.name
            )))
        };
        if let Some(now) = self.current(&twin.key) {
            return match &now.link {
                Ok(Link::Connected(copy)) if !another_repository(&copy.address, address) => {
                    refused("is connected to shared settings")
                }
                Ok(_) => Ok(None),
                Err(_) => silent("does not tell whether it is connected"),
            };
        }
        if self.checks(&twin.key) {
            return Err(Told::Reading);
        }
        match twin.earlier().map(|last| &last.link) {
            Some(Ok(Link::Connected(copy))) => match another_repository(&copy.address, address) {
                true => Ok(None),
                false => refused("was connected to shared settings when it last answered"),
            },
            Some(_) => silent("does not answer now"),
            None => silent("Veranda has no answer from it about the shared settings"),
        }
    }
    /// Whether what a plan says of its connection is still true.
    pub fn stands(
        &self,
        key: &HostKey,
        (address, repository): (&str, Repository),
        before: &Join,
    ) -> Stands {
        // The answer that is missing can bring back what the plan says.
        let awaited = || self.followers(key, address).any(|it| self.checks(&it.key));
        match self.joining(key, address, repository) {
            Told::Open(join) if join == *before => Stands::Yes,
            Told::Reading => Stands::Reading,
            _ if awaited() => Stands::Reading,
            _ => Stands::No,
        }
    }
    /// What can be said before this host is connected to this address.
    pub fn joining(&self, key: &HostKey, address: &str, repository: Repository) -> Told {
        let Some(host) = self.host(key) else {
            return Told::Closed("This host is not there any more.".into());
        };
        let Some(read) = self.current(key) else {
            return match self.checks(key) {
                true => Told::Reading,
                false => Told::Closed(host.away().map(texts::away).unwrap_or_default()),
            };
        };
        match &read.link {
            Ok(Link::NotConnected | Link::Broken(Broken::Unreadable)) => {}
            Ok(Link::Broken(_)) => return Told::Closed(texts::standing_of(read)),
            Ok(Link::Connected(_)) => {
                let text = format!("{} follows the shared settings already.", host.name);
                return Told::Closed(text);
            }
            Err(why) => return Told::Closed(why.clone()),
        }
        if let Err(needs) = read.subyard.offers(Function::Changes) {
            return Told::Closed(needs.text);
        }
        if repository == Repository::Empty {
            return Told::Open(Join {
                text: start(&host.name),
                needs: Some(identity(&host.name)),
                values: vec![],
            });
        }
        // First whether the offer is open at all.
        let silent = match self.twin_allows(host, read, address) {
            Ok(silent) => silent,
            Err(told) => return told,
        };
        // A host that was not read yet may follow the address and know more.
        let others: Vec<_> = self.hosts().iter().filter(|it| it.key != *key).collect();
        let comes = |other: &Host| self.checks(&other.key);
        if others
            .iter()
            .any(|other| comes(other) && registered(other).is_none())
        {
            return Told::Reading;
        }
        // Then one host that knows everything, if possible also every setting.
        let members: Vec<_> = self.followers(key, address).collect();
        let answers = members
            .iter()
            .filter_map(|member| Some((*member, self.current(&member.key)?)));
        let (good, bad): (Vec<_>, Vec<_>) = answers.partition(|(_, other)| knows(other).is_ok());
        let compared = good
            .into_iter()
            .map(|(member, other)| (member, joins(read, other)));
        let best = compared.min_by_key(|(_, told)| {
            let told = told.as_ref();
            told.map_or(0, |joined| joined.unknown.len())
        });
        match best {
            Some((member, Ok(joined))) => {
                return Told::Open(join(&host.name, read, member, joined, silent))
            }
            Some((member, Err(untold))) => {
                return Told::Closed(why(&host.name, member, untold));
            }
            None => {}
        }
        if members.iter().any(|member| comes(member)) {
            return Told::Reading;
        }
        if let Some((member, untold)) = bad
            .iter()
            .find_map(|(member, other)| Some((member, knows(other).err()?)))
        {
            return Told::Closed(why(&host.name, member, untold));
        }
        if let Some(member) = members.first() {
            let away = member.away().map(texts::away).unwrap_or_default();
            return Told::Closed(format!(
                "It is not known which values change: {} follows these settings and does not answer. {away}",
                within(&member.name)
            ));
        }
        let blind = format!(
            "{} No host is known to follow this address, so it is not known which of the other values change. The page shows each value and its place as soon as the host is connected.",
            keeps(&host.name)
        );
        let lines: Vec<_> = std::iter::once(blind).chain(silent).collect();
        Told::Open(Join {
            text: lines.join("\n"),
            needs: None,
            values: vec![],
        })
    }
}

fn start(host: &str) -> String {
    format!("{host} starts the list. No value changes: what is saved on it stays, and can be shared setting by setting afterwards.")
}
/// The refusal without it has no typed reason, so it is said before.
fn identity(host: &str) -> String {
    format!(
        "Git needs a name and an email address for the first change. They belong to the Git settings of the account that runs Subyard {}, and no plan of Subyard sets them.",
        on(host)
    )
}
fn keeps(host: &str) -> String {
    format!(
        "{} keeps the values that are saved on it, and these hide the shared ones.",
        host
    )
}
fn join(
    host: &str,
    read: &HostRead,
    member: &Host,
    joined: Joined,
    silent: Option<String>,
) -> Join {
    let mut lines = vec![keeps(host)];
    if joined.changes.is_empty() && joined.unknown.is_empty() && joined.unclear.is_empty() {
        lines.push("No value in force changes.".into());
    }
    let titles = |titles: &[String]| {
        let titles: Vec<_> = titles.iter().map(|title| format!("“{title}”")).collect();
        titles.join(", ")
    };
    if !joined.hides.is_empty() {
        let hides = titles(&joined.hides);
        lines.push(format!("The shared value stays hidden for {hides}."));
    }
    if !joined.unknown.is_empty() {
        lines.push(format!(
            "{} does not know these settings, so it is not known whether they change: {}.",
            member.name,
            titles(&joined.unknown)
        ));
    }
    if !joined.unclear.is_empty() {
        lines.push(format!(
            "These settings have a value from a place that this Veranda does not know, so it is not known whether they change: {}.",
            titles(&joined.unclear)
        ));
    }
    lines.push(format!(
        "If the shared settings have exceptions for the name “{}” from an earlier time, they count again. The plan then adds a file with the settings for this host.",
        read.host_id
    ));
    lines.extend(silent);
    let values = joined.changes.into_iter();
    Join {
        text: lines.join("\n"),
        needs: None,
        values: values.map(|change| (change.title, change.text)).collect(),
    }
}
fn why(host: &str, member: &Host, untold: Untold) -> String {
    let unknown = "It is not known which values change";
    match untold {
        Untold::Yard(yard) => format!("{unknown}: yard {yard} {} could not be read.", on(host)),
        Untold::NoYard => format!("{unknown}: {} reports no yard.", within(host)),
        Untold::Unread => format!(
            "{unknown}: no yard of {} could be read.",
            within(&member.name)
        ),
        Untold::Behind => format!(
            "{unknown}: {} does not know everything that is shared. {}",
            within(&member.name),
            texts::standing(member)
        ),
    }
}
