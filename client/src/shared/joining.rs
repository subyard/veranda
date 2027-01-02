//! A host that is connected to the shared settings: whether it starts the list in an empty repository
//! or joins one, and which of its values change by that. The plan of a host that joins names the files
//! that arrive and not the values, so they are worked out here from the answers of two hosts.
use super::plan::Request;
use super::state::*;
use super::texts;

/// The user says it: the refusal of Subyard has no typed reason that would tell the two apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repository {
    /// It was just created at the Git service.
    Empty,
    /// Another host started the list.
    HasList,
}

pub fn connect(address: &str, repository: Repository) -> Request {
    let mut words = vec!["sync".to_owned(), "connect".into(), address.into()];
    if repository == Repository::Empty {
        words.push("--init".into());
    }
    Request {
        yard: None,
        command: "config".into(),
        arguments: words,
    }
}
impl Request {
    /// The address that this connects its host to.
    pub fn connects(&self) -> Option<(&str, Repository)> {
        let words: Vec<_> = self.arguments.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["sync", "connect", address, rest @ ..] if self.command == "config" => {
                let empty = rest.contains(&"--init");
                let repository = if empty {
                    Repository::Empty
                } else {
                    Repository::HasList
                };
                Some((address, repository))
            }
            _ => None,
        }
    }
}

/// A value in force that is another one afterwards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub name: String,
    pub title: String,
    pub yards: Vec<String>,
    /// The shared value.
    pub after: SettingValue,
    /// Both values in words, with the yards if it is not every one.
    pub text: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    pub changes: Vec<Change>,
    /// Titles of settings whose shared value is hidden by another one of the host.
    pub hides: Vec<String>,
    /// Titles of settings with a value from a place that this Veranda does not know, so that it cannot
    /// tell which one is stronger.
    pub unclear: Vec<String>,
    /// Titles of settings that the other host does not know, so that nobody tells whether they are
    /// shared.
    pub unknown: Vec<String>,
}
/// Why it cannot be told what changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Untold {
    /// This yard of the host that joins was not read.
    Yard(String),
    NoYard,
    /// No yard of the other host could be read.
    Unread,
    /// The other host does not know everything that is on the Git server.
    Behind,
}

/// What the Git server told this host a moment ago, if that and its own answer are all that is shared.
pub fn knows(member: &HostRead) -> Result<&News, Untold> {
    if !member.yards.iter().any(|yard| yard.settings.is_ok()) {
        return Err(Untold::Unread);
    }
    match (&member.server, member.copy()) {
        (Server::Answered(news), Some(copy)) if member.is_fresh() => {
            let all = news.behind == 0 || news.complete;
            let clean = !copy.unsent && copy.stuck.is_none();
            (all && clean).then_some(news)
        }
        _ => None,
    }
    .ok_or(Untold::Behind)
}

/// What changes on `host` when it joins the repository that `member` follows. Exceptions are kept by the
/// host ID, so the caller has to know that no other host has the same one.
pub fn joins(host: &HostRead, member: &HostRead) -> Result<Joined, Untold> {
    if let Some(yard) = host.yards.iter().find(|yard| yard.settings.is_err()) {
        return Err(Untold::Yard(yard.name.clone()));
    }
    if host.yards.is_empty() {
        return Err(Untold::NoYard);
    }
    let news = knows(member)?;
    let waiting = |name: &str| {
        let mut changes = news.changes.iter().filter(|_| news.behind > 0);
        changes.find_map(|change| change.shared.get(name).cloned())
    };
    let mut joined = Joined::default();
    let settings = host
        .yards
        .iter()
        .filter_map(|yard| yard.settings.as_ref().ok());
    let names: std::collections::BTreeSet<_> = settings.flat_map(|all| all.keys()).collect();
    for name in names {
        let Some(any) = host.any(name).filter(|any| any.shareable) else {
            continue;
        };
        let shared = match (waiting(name), member.any(name)) {
            (Some(value), _) => value,
            (None, Some(reading)) => reading.at(Place::Shared).cloned(),
            (None, None) => {
                joined.unknown.push(any.title.clone());
                continue;
            }
        };
        let Some(after) = shared else { continue };
        let mut changes: Vec<(Option<&SettingValue>, Vec<String>)> = vec![];
        let (mut hides, mut unclear) = (false, false);
        for (yard, reading) in host.readings(name) {
            let before = reading.value.as_ref();
            let has = |is: fn(Place) -> bool| reading.layers.iter().any(|layer| is(layer.place));
            let own = has(|place| place > Place::Shared);
            if has(|place| place == Place::Elsewhere) {
                unclear |= reading.adds_up || !SettingValue::same(before, Some(&after));
            } else if own && !reading.adds_up {
                hides |= !SettingValue::same(before, Some(&after));
            } else if reading.adds_up || !SettingValue::same(before, Some(&after)) {
                match changes.iter_mut().find(|(value, _)| *value == before) {
                    Some((_, yards)) => yards.push(yard.name.clone()),
                    None => changes.push((before, vec![yard.name.clone()])),
                }
            }
        }
        if unclear {
            joined.unclear.push(any.title.clone());
        }
        if hides {
            joined.hides.push(any.title.clone());
        }
        for (before, yards) in changes {
            let part = yards.len() < host.yards.len();
            joined.changes.push(Change {
                name: name.clone(),
                title: any.title.clone(),
                text: texts::changes(any, before, &after, part.then_some(&yards)),
                yards,
                after: after.clone(),
            });
        }
    }
    for titles in [&mut joined.hides, &mut joined.unclear] {
        titles.sort_by_key(|title| title.to_lowercase());
    }
    joined
        .changes
        .sort_by_key(|change| change.title.to_lowercase());
    Ok(joined)
}
