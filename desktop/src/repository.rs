//! The repository with the shared settings of a host, and the keys and secrets of the host.
use crate::status::Icon;
use crate::wording::plural;
use veranda_lib::client::{HostSyncStatus, SyncCredentials, SyncPeer};
use veranda_lib::functions::{Subyard, UNKNOWN};
use veranda_lib::history::{ChangedSetting, Commit, Fetch, FetchFailure, History};
use veranda_lib::hosts::KnownHost;
use veranda_lib::shared::state::Broken;
use veranda_lib::shared::texts;

/// What an address has to look like.
pub const ADDRESS_RULE: &str = "Use an SSH or HTTPS address without a password or token, such as git@git.example:team/settings.git.";
pub const USER_MISSING: &str = "Subyard shows this address without the name of the user. Write it in front of the server, as in git@git.example:team/settings.git, if the Git service needs one.";
/// An address of SSH needs a user for nearly every Git service; HTTPS has none here.
pub fn has_user(address: &str) -> bool {
    address.starts_with("https://") || address.contains('@')
}
/// The draft of the address of the repository.
pub const ADDRESS: &str = "sync:repository";

/// Why the synchronization actions are disabled, if they are.
#[derive(Debug, PartialEq, Eq)]
pub struct SyncNotes {
    pub git: Option<&'static str>,
    pub credentials: Option<&'static str>,
}
pub fn sync_notes(sync: &HostSyncStatus, subyard: &Subyard) -> SyncNotes {
    let note = |known: bool, text| match (known, subyard.newer()) {
        (true, _) => None,
        (false, true) => Some(UNKNOWN),
        (false, false) => Some(text),
    };
    let automation = note(
        sync.automation() == "manual",
        "Nothing can be sent or received: Veranda does not know how this host exchanges its settings and secrets.",
    );
    SyncNotes {
        git: automation.or(note(
            sync.registration() != "unknown",
            "Nothing can be sent or received: the host reports a state of its repository that Veranda does not know.",
        )),
        credentials: automation.or(note(
            sync.credentials().state() != "unknown",
            "Nothing can be exchanged: the host reports a state of its secrets that Veranda does not know.",
        )),
    }
}

/// How the settings that a host keeps in its copy of the repository stand to the shared ones. The
/// Overview and the Repository page both say this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shared {
    NotSetUp,
    /// Its copy cannot be used.
    Broken(Broken),
    Unknown,
    /// Files of the copy contradict each other.
    Contradicting,
    /// An earlier receive was interrupted.
    Interrupted,
    Differs {
        ahead: usize,
        behind: usize,
    },
    /// That many newer changes; 0 if the host does not say how many.
    Waiting(usize),
    /// That many changes of the host; 0 if they are not saved in its copy yet.
    NotShared(usize),
    Same,
    NotCompared,
}

/// The answer of the Git server, if it gave one when the user asked for it.
fn answered(look: Option<&History>) -> Option<&History> {
    look.filter(|look| look.fetch == Fetch::Fresh && look.available)
}

/// `look` is a later answer than the one in `sync`, which the host gives without the Git server.
pub fn shared(sync: &HostSyncStatus, look: Option<&History>) -> Shared {
    let git = match (sync.registration(), sync.git()) {
        ("not-configured", _) => return Shared::NotSetUp,
        ("configured" | "broken", git) => match (sync.broken(), git) {
            (Some(why @ (Broken::Unreadable | Broken::Unlinked)), _) => return Shared::Broken(why),
            (_, Some(git)) => git,
            (_, None) => return Shared::Unknown,
        },
        _ => return Shared::Unknown,
    };
    if git.conflicts() > 0 || git.worktree() == "conflicted" {
        return Shared::Contradicting;
    }
    if sync.recovery_required() {
        return Shared::Interrupted;
    }
    let look = answered(look);
    let (ahead, behind) = look.map_or((git.ahead(), git.behind()), |look| {
        (look.ahead, look.behind)
    });
    let (ahead, behind) = (ahead as usize, behind as usize);
    let changed = git.staged() + git.unstaged() + git.untracked() > 0 || git.worktree() == "dirty";
    let said = if look.is_some() { "" } else { git.relation() };
    let compared = look.is_some()
        || (said == "up-to-date" && !git.upstream().is_empty() && !git.last_fetch().is_empty());
    if said == "diverged" || (ahead > 0 && behind > 0) {
        Shared::Differs { ahead, behind }
    } else if behind > 0 || said == "behind" {
        Shared::Waiting(behind)
    } else if ahead > 0 || said == "ahead" || changed {
        Shared::NotShared(ahead)
    } else if compared && git.worktree() == "clean" {
        Shared::Same
    } else {
        Shared::NotCompared
    }
}

/// When the Git server was last asked, as the host knows.
pub fn last_look<'a>(sync: &'a HostSyncStatus, look: Option<&'a History>) -> Option<&'a str> {
    let time = answered(look).map(|look| &*look.last_fetch);
    time.or_else(|| sync.git().map(|git| git.last_fetch()))
        .filter(|time| !time.is_empty())
}

/// What the first row of the page says, and which of its actions make sense.
#[derive(Debug, PartialEq, Eq)]
pub struct Overall {
    pub icon: Icon,
    pub title: String,
    pub detail: String,
    pub connect: bool,
    pub receive: bool,
    pub save: bool,
    /// Its own changes can only be set aside.
    pub take: bool,
}
pub fn overall(shared: Shared) -> Overall {
    let (icon, title, detail) = match shared {
        Shared::NotSetUp => (
            Icon::Info,
            "No repository is connected".into(),
            "Connect a private Git repository to keep the history of your settings and to share them with other hosts. Nothing is sent or fetched by itself.".into(),
        ),
        Shared::Broken(why) => {
            let (what, way) = texts::broken(why);
            (Icon::Error, what.into(), way.into())
        }
        Shared::Unknown => (Icon::Unknown, "The state of the shared settings is unknown".into(), String::new()),
        Shared::Contradicting => (
            Icon::Error,
            "A change is not finished".into(),
            "Files in the copy on this host contradict each other. Receiving and saving are off until that is settled on the host.".into(),
        ),
        Shared::Interrupted => {
            let (what, way) = texts::broken(Broken::Interrupted);
            (Icon::Error, what.into(), way.into())
        }
        Shared::Differs { ahead, behind } => (
            Icon::Error,
            "The settings saved on this host differ from the shared copy".into(),
            match ahead + behind {
                0 => "They cannot be combined by themselves. Take the shared version to go on; the changes of this host are set aside there.".into(),
                _ => format!(
                    "{} made here and {behind} elsewhere, and they cannot be combined by themselves. Take the shared version to go on; the changes of this host are set aside there.",
                    plural(ahead, "change")
                ),
            },
        ),
        Shared::Waiting(behind) => (
            Icon::Attention,
            match behind {
                0 => "Newer changes are waiting in the shared copy".into(),
                1 => "1 newer change is waiting in the shared copy".into(),
                _ => format!("{behind} newer changes are waiting in the shared copy"),
            },
            "Receiving them never overwrites a change made on this host.".into(),
        ),
        Shared::NotShared(0) => (
            Icon::Attention,
            "Files in the copy on this host were changed".into(),
            "They are not part of a saved change, so they cannot be shared. Taking the shared version sets them aside.".into(),
        ),
        Shared::NotShared(ahead) => (
            Icon::Attention,
            match ahead {
                1 => "1 change of this host is not shared".into(),
                _ => format!("{ahead} changes of this host are not shared"),
            },
            "Save it to the shared settings to use it on other hosts.".into(),
        ),
        Shared::Same => (
            Icon::Ok,
            "Up to date with the shared copy".into(),
            "Receiving never overwrites a change made on this host.".into(),
        ),
        Shared::NotCompared => (
            Icon::Unknown,
            "Not compared with the shared copy".into(),
            String::new(),
        ),
    };
    Overall {
        icon,
        title,
        detail,
        connect: matches!(
            shared,
            Shared::NotSetUp | Shared::Broken(Broken::Unreadable)
        ),
        receive: matches!(
            shared,
            Shared::Interrupted
                | Shared::Waiting(_)
                | Shared::NotShared(_)
                | Shared::Same
                | Shared::NotCompared
        ),
        save: matches!(shared, Shared::NotShared(1..) | Shared::NotCompared),
        take: matches!(shared, Shared::Differs { .. } | Shared::NotShared(0)),
    }
}

/// What the lists of changes stand on. `last` is the time of the last look, ready to read.
pub fn looked(fetch: Fetch, last: Option<&str>) -> String {
    let as_of = || match last {
        Some(time) => format!("This is as of the last look at the Git server, {time}."),
        None => "The Git server was not asked yet.".into(),
    };
    let failure = match fetch {
        Fetch::Fresh => {
            let time = last.unwrap_or("now");
            return format!("The Git server was asked {time}. Nothing was changed on the host.");
        }
        Fetch::Earlier => {
            return format!(
                "{} Refresh asks the Git server and changes nothing on the host.",
                as_of()
            )
        }
        Fetch::Nowhere => return "There is no Git server to ask.".into(),
        Fetch::Unknown => return as_of(),
        Fetch::Failed(FetchFailure::Network) => "The Git server did not answer.",
        Fetch::Failed(FetchFailure::SignIn) => {
            "The Git server did not accept the key of the host, or that key is locked with a passphrase."
        }
        Fetch::Failed(FetchFailure::KeyLocked) => "The key of the host for the Git server is locked.",
        Fetch::Failed(FetchFailure::ServerKey) => {
            "The Git server did not show the key that the host knows. Nothing was sent to it."
        }
        Fetch::Failed(FetchFailure::Other) => "The Git server could not be asked.",
    };
    format!("{failure} {}", as_of())
}

#[derive(Debug, PartialEq, Eq)]
pub struct ChangeLine {
    pub name: String,
    pub text: String,
}
/// One saved change. All its texts come from the repository.
#[derive(Debug, PartialEq, Eq)]
pub struct ChangeRow {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub settings: Vec<ChangeLine>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Outgoing,
    Incoming,
    Saved,
}
impl List {
    pub const ALL: [Self; 3] = [Self::Outgoing, Self::Incoming, Self::Saved];
    pub fn title(self) -> &'static str {
        match self {
            Self::Outgoing => "Made on this host, not shared yet",
            Self::Incoming => "Waiting in the shared copy",
            Self::Saved => "On this host",
        }
    }
    /// The changes of this list, and how many there are if the host says it.
    pub fn of(self, history: &History) -> (Vec<&Commit>, Option<u64>) {
        match self {
            Self::Outgoing => (history.outgoing.iter().collect(), Some(history.ahead)),
            Self::Incoming => (history.incoming.iter().collect(), Some(history.behind)),
            Self::Saved => {
                let shared =
                    |commit: &&Commit| history.outgoing.iter().all(|own| own.id != commit.id);
                (history.saved.iter().filter(shared).collect(), None)
            }
        }
    }
    /// What the end of a list says about the changes that are not in it.
    pub fn rest(self, history: &History, shown: usize) -> Option<String> {
        let (_, all) = self.of(history);
        match all {
            Some(all) => {
                let more = (all as usize).saturating_sub(shown);
                (more > 0).then(|| format!("and {more} more"))
            }
            None => history
                .more
                .then(|| "Older changes are in the repository.".into()),
        }
    }
}

/// `clock` brings a time onto this computer.
pub fn change_row(
    commit: &Commit,
    host: &str,
    clock: &dyn Fn(&str) -> String,
    advanced: bool,
) -> ChangeRow {
    let mut said = vec![clock(&commit.time)];
    // It is what the change says of itself, not proof.
    match commit.writer_host_id.as_deref() {
        Some(writer) if writer == host => said.push("made on this host".into()),
        Some(writer) => said.push(format!("made on {writer}")),
        None => {}
    }
    let mut settings: Vec<_> = commit
        .settings
        .iter()
        .map(|setting| change_line(setting, host, advanced))
        .collect();
    if commit.settings_omitted > 0 {
        settings.push(ChangeLine {
            name: format!(
                "and {} more",
                plural(commit.settings_omitted as usize, "setting")
            ),
            text: String::new(),
        });
    }
    if settings.is_empty() {
        let files = commit.paths.len() + commit.paths_omitted as usize;
        said.push(format!("changes {}, no setting", plural(files, "file")));
    }
    if advanced {
        said.push(commit.id.clone());
    }
    let title = veranda_lib::words::trim(&commit.subject);
    ChangeRow {
        id: commit.id.clone(),
        title: match (title.is_empty(), commit.subject_truncated) {
            (true, _) => "Change without a title".into(),
            (_, true) => format!("{title}…"),
            _ => title.into(),
        },
        detail: said.join(" · "),
        settings,
    }
}

fn change_line(setting: &ChangedSetting, host: &str, advanced: bool) -> ChangeLine {
    let elsewhere = setting.host_id.as_deref().filter(|id| *id != host);
    let place = match (&*setting.scope, &setting.yard) {
        ("shared", _) => crate::wording::SHARED.into(),
        (_, Some(yard)) => match elsewhere {
            Some(id) => format!("yard {yard} on {id}"),
            None => format!("yard {yard}"),
        },
        ("host", None) => elsewhere.unwrap_or("this host").into(),
        _ => "somewhere else".to_owned(),
    };
    let end = if setting.value_truncated { "…" } else { "" };
    let value = |value: &Option<String>| match value.as_deref() {
        None => "not set".to_owned(),
        Some("") => "empty".into(),
        Some(value) => format!("{value}{end}"),
    };
    let change = match (&*setting.kind, setting.value_available) {
        ("scalar", true) => format!("{} → {}", value(&setting.before), value(&setting.after)),
        ("file", _) => "a file, its contents are not shown".into(),
        _ => match &*setting.change {
            "added" => "set, its value is not shown".into(),
            "deleted" => "not set any more".into(),
            _ => "changed, its value is not shown".into(),
        },
    };
    ChangeLine {
        name: crate::wording::named(&setting.name),
        text: match advanced {
            true => format!("{} · {place} · {change}", setting.name),
            false => format!("{place} · {change}"),
        },
    }
}

/// The facts under "Repository details".
pub fn details(sync: &HostSyncStatus, look: Option<&History>) -> Vec<(String, String)> {
    let Some(git) = sync.git() else {
        return vec![];
    };
    let (ahead, behind) = answered(look).map_or((git.ahead(), git.behind()), |look| {
        (look.ahead, look.behind)
    });
    let compared = match shared(sync, look) {
        Shared::NotCompared | Shared::Broken(_) | Shared::Unknown => "not known".into(),
        _ if ahead + behind == 0 => "no change on either side".into(),
        _ => format!(
            "{} here, {behind} elsewhere",
            plural(ahead as usize, "change")
        ),
    };
    let changed = git.staged() + git.unstaged() + git.untracked();
    let files = match (changed, git.conflicts()) {
        (0, 0) => "none".into(),
        (changed, 0) => plural(changed as usize, "file"),
        (changed, conflicts) => format!(
            "{} and {conflicts} in conflict",
            plural(changed as usize, "file")
        ),
    };
    let or = |text: &str| if text.is_empty() { "not known" } else { text }.to_owned();
    [
        ("Repository", or(git.remote())),
        ("Branch", or(git.branch())),
        ("Compared with the shared copy", compared),
        ("Changed and not saved", files),
        ("Updates", "only when you ask".into()),
    ]
    .into_iter()
    .map(|(name, text)| (name.to_owned(), text))
    .collect()
}

/// How the last exchange of secrets with another host went. The Overview and the page of keys
/// both say this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exchange {
    Done,
    Failed,
    Never,
    /// It was tried and nobody knows how it ended.
    Open,
}
pub fn exchange(peer: &SyncPeer) -> Exchange {
    if peer.failed() {
        Exchange::Failed
    } else if peer.last_success() <= 0 {
        Exchange::Never
    } else if peer.last_attempt() > peer.last_success() || peer.consecutive_failures() > 0 {
        Exchange::Open
    } else {
        Exchange::Done
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct KeyRow {
    pub icon: Icon,
    pub title: String,
    pub detail: String,
}
fn key_row(icon: Icon, title: impl Into<String>, detail: impl Into<String>) -> KeyRow {
    KeyRow {
        icon,
        title: title.into(),
        detail: detail.into(),
    }
}

pub fn peer_row(peer: &SyncPeer, clock: &dyn Fn(i64) -> String) -> KeyRow {
    if !peer.trusted() {
        return key_row(
            Icon::Info,
            peer.name(),
            "not trusted, so no secrets are shared",
        );
    }
    let mut said = vec![if peer.manual_only() {
        "syncs only when asked".to_owned()
    } else {
        "syncs by itself".into()
    }];
    let icon = match exchange(peer) {
        Exchange::Done => Icon::Ok,
        Exchange::Failed => {
            said.push("the last exchange failed".into());
            Icon::Attention
        }
        Exchange::Never => Icon::Unknown,
        Exchange::Open => {
            said.push("no result of the last exchange".into());
            Icon::Unknown
        }
    };
    said.push(match peer.last_success() {
        ..=0 => "no exchange yet".into(),
        time => format!("last success {}", clock(time)),
    });
    let failures = peer.consecutive_failures() as usize;
    if failures > 0 {
        said.push(plural(failures, "failure"));
        if peer.next_retry() > 0 {
            said.push(format!("next try {}", clock(peer.next_retry())));
        }
    }
    key_row(icon, peer.name(), said.join(" · "))
}

pub fn secret_rows(credentials: &SyncCredentials) -> Vec<KeyRow> {
    if credentials.state() != "available" {
        return vec![key_row(
            Icon::Unknown,
            "The host does not say which secrets it has",
            "",
        )];
    }
    let (records, conflicts) = (credentials.records(), credentials.conflicts());
    let mut rows = vec![if records == 0 {
        key_row(Icon::Info, "No secrets yet", "")
    } else {
        let stored = if records == 1 { "is" } else { "are" };
        key_row(
            Icon::Info,
            format!(
                "{} {stored} stored on this host",
                plural(records as usize, "secret")
            ),
            "Yards on this host may use them.",
        )
    }];
    if conflicts > 0 {
        let title = match conflicts {
            1 => "1 secret was changed on two hosts at once".into(),
            _ => format!("{conflicts} secrets were changed on two hosts at once"),
        };
        let detail = "Yards keep using the last value that was checked.";
        rows.push(key_row(Icon::Attention, title, detail));
    }
    rows
}

/// A server in the list of the host itself.
pub fn known_row(known: &KnownHost, clock: &dyn Fn(&str) -> String) -> KeyRow {
    let read = match &known.cached_at {
        Some(time) => format!(
            "{} as of {}",
            plural(known.yard_count as usize, "yard"),
            clock(time)
        ),
        None => "its yards were not read yet".into(),
    };
    let (icon, key) = match known.pinned() {
        Some(true) => (Icon::Ok, "its key is known"),
        Some(false) => (Icon::Attention, "its key is not confirmed"),
        None => (Icon::Unknown, "the state of its key is unknown"),
    };
    let detail = format!("{} · {read} · {key}", known.endpoint);
    key_row(icon, &*known.host_id, detail)
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
