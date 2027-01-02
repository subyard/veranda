//! Connecting a host to the shared settings: the first one starts the list in an empty repository,
//! the others join it one after another. Everything here follows from the latest answers of the
//! hosts, so leaving in the middle needs no note of its own.
use super::page::apart;
use super::SharedHosts;
use crate::repository::{has_user, USER_MISSING};
use crate::wording::{on, within};
use veranda_lib::functions::Function;
use veranda_lib::shared::joining::{joins, Joined, Repository, Untold};
use veranda_lib::shared::plan::same_repository;
use veranda_lib::shared::state::{Away, Copy, Host, HostKey, HostRead, Link};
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

fn copy(host: &Host) -> Option<&Copy> {
    host.read().or(host.earlier())?.copy()
}
fn answer_comes(host: &Host) -> bool {
    let away = host.away();
    matches!(away, Some(Away::Checking | Away::NotRead | Away::Changing))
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
    /// Reads this host and those that follow the same repository once more.
    pub fn want_members(&mut self, key: &HostKey, address: &str) {
        let same = |host: &&Host| {
            let follows = copy(host).is_some_and(|it| same_repository(&it.address, address));
            host.key == *key || follows
        };
        let hosts = self.hosts().iter().filter(same);
        let keys: Vec<_> = hosts.map(|host| host.key.clone()).collect();
        for key in &keys {
            self.want(key);
        }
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

    /// What can be said before this host is connected to this address.
    pub fn joining(&self, key: &HostKey, address: &str, repository: Repository) -> Told {
        let Some(host) = self.host(key) else {
            return Told::Closed("This host is not there any more.".into());
        };
        let read = match (host.read(), host.away()) {
            (Some(read), _) => read,
            (None, Some(Away::Failed(why))) => return Told::Closed(why.clone()),
            _ => return Told::Reading,
        };
        match &read.link {
            Ok(Link::NotConnected | Link::Broken) => {}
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
        let others = || self.hosts().iter().filter(|other| other.key != *key);
        let members = || {
            others().filter(|other| {
                copy(other).is_some_and(|copy| same_repository(&copy.address, address))
            })
        };
        let mut reason = None;
        for member in members() {
            let Some(other) = member.read() else { continue };
            match joins(read, other) {
                Ok(joined) => return Told::Open(join(&host.name, read, member, joined)),
                Err(untold) => {
                    reason.get_or_insert_with(|| why(&host.name, member, other, untold));
                }
            }
        }
        // One that is still being read may follow it too.
        if others().any(|other| {
            answer_comes(other)
                && copy(other).is_none_or(|copy| same_repository(&copy.address, address))
        }) {
            return Told::Reading;
        }
        if let Some(reason) = reason {
            return Told::Closed(reason);
        }
        if let Some(member) = members().next() {
            let away = member.away().map(texts::away).unwrap_or_default();
            return Told::Closed(format!(
                "It is not known which values change: {} follows these settings and does not answer. {away}",
                within(&member.name)
            ));
        }
        Told::Open(Join {
            text: format!(
                "{} No host that Veranda can read follows this repository, so it is not known which of the other values change. The page shows each value and its place as soon as the host is connected.",
                keeps(&host.name)
            ),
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
fn join(host: &str, read: &HostRead, member: &Host, joined: Joined) -> Join {
    let mut lines = vec![keeps(host)];
    if joined.changes.is_empty() && joined.unknown.is_empty() {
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
    lines.push(format!(
        "If the shared settings have exceptions for the name “{}” from an earlier time, they count again. The plan then adds a file with the settings for this host.",
        read.host_id
    ));
    let values = joined.changes.into_iter();
    Join {
        text: lines.join("\n"),
        needs: None,
        values: values.map(|change| (change.title, change.text)).collect(),
    }
}
fn why(host: &str, member: &Host, other: &HostRead, untold: Untold) -> String {
    let unknown = "It is not known which values change";
    match untold {
        Untold::SameId(id) => format!(
            "{} and {} have the same name for Subyard, “{id}”. The shared settings keep exceptions by that name, so each would get those of the other. Give {} another computer name first.",
            host,
            within(&member.name),
            within(host)
        ),
        Untold::Yard(yard) => format!("{unknown}: yard {yard} {} could not be read.", on(host)),
        Untold::NoYard => format!("{unknown}: {} reports no yard.", within(host)),
        Untold::Behind => format!(
            "{unknown}: {} does not know everything that is shared. {}",
            within(&member.name),
            texts::standing_of(other)
        ),
    }
}
