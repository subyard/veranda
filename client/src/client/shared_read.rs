//! Reads a host for [`crate::shared`]: one session, one call per yard. Nothing here changes anything.
use super::*;
use crate::shared::state::{
    AppliedRead, Broken, Cause, Copy, HostRead, Layer, Link, News, Place, Reading, Running, Server,
    SettingValue, Stuck, WaitingChange, YardApplied, YardRead, YardState,
};
use std::collections::{BTreeMap, BTreeSet};

/// The host contacts its Git server.
const SERVER_TIMEOUT: Duration = Duration::from_secs(60);
/// The host reads eight yards at a time, each for at most 20 seconds.
const APPLIED_YARDS: usize = 8;
const APPLIED_TIMEOUT: Duration = Duration::from_secs(20);

/// What to ask beside the settings. Both take time: ask when the page opens, when the user refreshes
/// and after a change, never in the background.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlsoAsk {
    /// Whether the Git server has something newer. The host asks with its own key.
    pub server: bool,
    /// Whether the settings are applied in the yards.
    pub applied: bool,
    /// Which settings the host has not sent, after a save for all that did not go through.
    pub unsent: bool,
}

/// The settings whose value is the contents of a file. Every value of a host goes through here, and
/// contents go no further, whatever the host sent.
#[derive(Default)]
struct Files(BTreeSet<String>);
impl Files {
    fn of(yards: &[YardRead]) -> Self {
        let settings = yards.iter().filter_map(|yard| yard.settings.as_ref().ok());
        let files = settings.flatten().filter(|(_, reading)| reading.file);
        Self(files.map(|(name, _)| name.clone()).collect())
    }
    /// `None` is a value that the host does not show.
    fn shown(&self, name: &str, is_file: bool, value: Option<String>) -> SettingValue {
        match value {
            Some(text) if !is_file && !self.0.contains(name) => SettingValue::Text(text),
            _ => SettingValue::Hidden,
        }
    }
}

impl Client {
    /// Everything about the shared settings of one host. A part that could not be read says so; an
    /// error means that the host did not answer. Blocks.
    pub fn shared_host(
        &self,
        connection: Option<String>,
        ask: AlsoAsk,
    ) -> Result<HostRead, NativeError> {
        let session = self.session(SessionKey {
            connection,
            yard: None,
        })?;
        self.shared_read(&session, ask)
    }

    fn shared_read(&self, session: &Arc<Session>, ask: AlsoAsk) -> Result<HostRead, NativeError> {
        let fleet = self.owner_read(session)?;
        let mut link = self.shared_link(session)?;
        let mut yards = vec![];
        for yard in &fleet.owner.yards {
            yards.push(YardRead {
                name: yard.name.clone(),
                running: Running::of(&yard.state),
                settings: self.shared_settings(session, &yard.name)?,
            });
        }
        let files = Files::of(&yards);
        let connected = matches!(link, Ok(Link::Connected(_)));
        let server = match ask.server && connected {
            true => self.shared_server(session, &files, ask.unsent)?,
            false => Server::NotAsked,
        };
        if let (Ok(Link::Connected(copy)), Server::Answered(news)) = (&mut link, &server) {
            copy.settle(news);
        }
        let applied = match ask.applied {
            true => self.shared_applied(session, yards.len())?,
            false => AppliedRead::NotAsked,
        };
        Ok(HostRead {
            host_id: session.host_id.clone(),
            subyard: session.rpc.subyard.clone(),
            yards,
            link,
            server,
            kept: false,
            applied,
        })
    }

    fn shared_settings(
        &self,
        session: &Session,
        yard: &str,
    ) -> Result<Result<BTreeMap<String, Reading>, String>, NativeError> {
        // The session's own yard needs no parameter, even if the owner lacks yard selection.
        let (function, parameters) = if yard == session.current_yard {
            (Function::Settings, json!({}))
        } else {
            (Function::YardSettings, json!({ "yard": yard }))
        };
        let part = self.part_of(
            session,
            function,
            ("settings.list", parameters, QUERY_TIMEOUT),
            ("/yardName", yard),
            |list: SettingsList| {
                list.validate(yard)?;
                Ok(list.settings.iter().map(reading).collect())
            },
        )?;
        Ok(said(part))
    }

    fn shared_link(&self, session: &Session) -> Result<Result<Link, String>, NativeError> {
        let part = self.part(
            session,
            Function::Synchronization,
            "host.sync.status",
            ("/hostId", &session.host_id),
            |status: HostSyncStatus| {
                status.validate(&session.host_id)?;
                Ok(link(&status))
            },
        )?;
        // An unknown state is of a newer Subyard: read-only.
        Ok(said(part).and_then(|link| link.ok_or_else(|| Unavailable::update_veranda().text)))
    }

    fn shared_server(
        &self,
        session: &Session,
        files: &Files,
        unsent: bool,
    ) -> Result<Server, NativeError> {
        let part = self.part_of(
            session,
            Function::SettingsHistory,
            (
                "host.sync.history",
                json!({ "range": "incoming", "limit": 100, "refresh": true }),
                SERVER_TIMEOUT,
            ),
            ("", ""),
            |history: History| history.incoming(&session.host_id, files),
        )?;
        let mut server = match part {
            Part::Read(server) => server,
            Part::Unavailable(unavailable) => Server::Unavailable(unavailable.text),
            Part::Failed(_) => Server::Failed(Cause::Other),
        };
        if let Server::Answered(news) = &mut server {
            if unsent && news.ahead > 0 {
                news.unsent = Some(self.shared_unsent(session, files, news.ahead)?);
            }
        }
        Ok(server)
    }
    /// What the host has not sent. Nothing is listed unless the server answers once more.
    fn shared_unsent(
        &self,
        session: &Session,
        files: &Files,
        ahead: u64,
    ) -> Result<BTreeMap<String, Option<SettingValue>>, NativeError> {
        let part = self.part_of(
            session,
            Function::SettingsHistory,
            (
                "host.sync.history",
                json!({ "range": "outgoing", "limit": 100, "refresh": true }),
                SERVER_TIMEOUT,
            ),
            ("", ""),
            |history: History| history.outgoing(&session.host_id, files, ahead),
        )?;
        Ok(match part {
            Part::Read(unsent) => unsent,
            Part::Unavailable(_) | Part::Failed(_) => BTreeMap::new(),
        })
    }

    fn shared_applied(&self, session: &Session, yards: usize) -> Result<AppliedRead, NativeError> {
        let rounds = u32::try_from(yards.div_ceil(APPLIED_YARDS)).unwrap_or(u32::MAX);
        let limit = APPLIED_TIMEOUT.saturating_mul(rounds.saturating_add(1));
        let part = self.part_of(
            session,
            Function::SettingsApplied,
            ("settings.applied", json!({}), limit),
            ("", ""),
            |applied: WireApplied| applied.accept(),
        )?;
        Ok(match part {
            Part::Read(applied) => applied,
            Part::Unavailable(unavailable) => AppliedRead::Unavailable(unavailable.text),
            Part::Failed(error) => AppliedRead::Failed(error.message),
        })
    }
}

/// The value, or what the page says in its place.
fn said<T>(part: Part<T>) -> Result<T, String> {
    match part {
        Part::Read(value) => Ok(value),
        Part::Unavailable(unavailable) => Err(unavailable.text),
        Part::Failed(error) => Err(error.message),
    }
}

fn reading(setting: &Setting) -> (String, Reading) {
    let file = setting.kind == SettingKind::File;
    let files = Files::default();
    let value = |text: &Option<String>| files.shown(&setting.name, file, text.clone());
    let mut known = !matches!(setting.kind, SettingKind::Unknown(_))
        && !matches!(setting.value_type, SettingType::Unknown(_));
    let mut layers = vec![];
    for level in &setting.provenance {
        match level.status {
            ProvenanceStatus::Unset => continue,
            ProvenanceStatus::Effective | ProvenanceStatus::Overridden => {}
            ProvenanceStatus::Unknown(_) => known = false,
        }
        layers.push(Layer {
            place: Place::of(&level.scope, &level.role),
            value: value(&level.value),
        });
    }
    layers.sort_by_key(|layer| layer.place);
    let set = !layers.is_empty() || setting.value.is_some();
    let is_path = matches!(
        setting.value_type(),
        "absolute-path" | "regular-file" | "executable"
    );
    let of_host = setting.scopes.contains(&SettingScope::Host);
    let read = Reading {
        title: crate::words::title(&setting.name).0,
        file,
        adds_up: setting.merge != "replace",
        yes_no: setting.value_type() == "boolean",
        shareable: Reading::scopes_allow(&setting.scopes, setting.syncable),
        editable: setting.editable && known,
        own: setting.editable && known && !is_path && of_host,
        application: setting.application.clone(),
        value: set.then(|| value(&setting.value)),
        layers,
    };
    (setting.name.clone(), read)
}

impl HostRead {
    /// Whether a page that shows this setting shows the same as this answer.
    pub fn agrees(&self, setting: &Setting) -> bool {
        let (name, shown) = reading(setting);
        let same =
            |(_, now): (_, &Reading)| (&now.value, &now.layers) == (&shown.value, &shown.layers);
        let agrees = self.readings(&name).any(same);
        agrees
    }
}

impl HostSyncStatus {
    /// Why the copy on the host cannot be used.
    pub fn broken(&self) -> Option<Broken> {
        match self.registration {
            SyncRegistration::Broken => return Some(Broken::Unreadable),
            SyncRegistration::Configured => {}
            SyncRegistration::NotConfigured | SyncRegistration::Unknown(_) => return None,
        }
        match &self.git {
            Some(git) if git.available => self.recovery_required.then_some(Broken::Interrupted),
            Some(git) if !git.head.is_empty() => Some(Broken::Unlinked),
            _ => Some(Broken::Unreadable),
        }
    }
}

/// `None` for a state that this Veranda does not know.
fn link(status: &HostSyncStatus) -> Option<Link> {
    match status.registration {
        SyncRegistration::NotConfigured => return Some(Link::NotConnected),
        SyncRegistration::Unknown(_) => return None,
        SyncRegistration::Broken | SyncRegistration::Configured => {}
    }
    if let Some(why) = status.broken() {
        return Some(Link::Broken(why));
    }
    let git = status.git.as_ref()?;
    if git.upstream.is_empty() {
        return Some(Link::Broken(Broken::Unlinked));
    }
    let changed = [git.staged, git.unstaged, git.untracked, git.conflicts];
    let touched = changed.iter().any(|count| *count > 0);
    let stuck = if touched || git.worktree != "clean" {
        Some(Stuck::Changed)
    } else if git.relation == "diverged" || (git.ahead > 0 && git.behind > 0) {
        Some(Stuck::Diverged)
    } else {
        None
    };
    Some(Link::Connected(Copy {
        address: git.remote.clone(),
        behind: git.behind,
        unsent: git.ahead > 0,
        stuck,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct History {
    schema_version: u32,
    ahead: u64,
    behind: u64,
    fetch: String,
    fetch_failure: Option<String>,
    commits: Vec<HistoryCommit>,
    more: bool,
    truncated: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryCommit {
    id: String,
    time: String,
    writer_host_id: Option<String>,
    settings: Vec<HistorySetting>,
    #[serde(default)]
    settings_omitted: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistorySetting {
    name: String,
    kind: String,
    scope: String,
    host_id: Option<String>,
    yard: Option<String>,
    change: String,
    after: Option<String>,
    value_available: bool,
    #[serde(default)]
    value_truncated: bool,
}
impl History {
    fn check(&self) -> Result<(), NativeError> {
        if self.schema_version != 1
            || self.commits.len() > 100
            || self.commits.iter().any(|commit| {
                !text(&commit.time, 64)
                    || !text(&commit.id, 64)
                    || commit
                        .writer_host_id
                        .as_ref()
                        .is_some_and(|id| !text(id, 255))
                    || commit.settings.len() > 64
                    || commit.settings.iter().any(|setting| {
                        !transport::identity(&setting.name)
                            || setting
                                .after
                                .as_ref()
                                .is_some_and(|value| !list_text(value))
                    })
            })
        {
            return Err(transport::invalid());
        }
        Ok(())
    }
    /// Whether that is every change.
    fn is_whole(&self, expected: u64) -> bool {
        let omits = |commit: &HistoryCommit| commit.settings_omitted > 0;
        !self.more
            && !self.truncated
            && !self.commits.iter().any(omits)
            && u64::try_from(self.commits.len()) == Ok(expected)
    }
    fn incoming(self, host: &str, files: &Files) -> Result<Server, NativeError> {
        self.check()?;
        match self.fetch.as_str() {
            "fresh" => {}
            "failed" => {
                return Ok(Server::Failed(Cause::of_fetch(
                    self.fetch_failure.as_deref(),
                )))
            }
            // No usable server, or an answer of a newer Subyard: nothing is known about the server.
            _ => return Ok(Server::Failed(Cause::Other)),
        }
        let changes = |commits: Vec<HistoryCommit>| {
            let commits = commits.into_iter();
            commits.map(|commit| commit.change(host, files)).collect()
        };
        Ok(Server::Answered(News {
            ahead: self.ahead,
            behind: self.behind,
            complete: self.is_whole(self.behind),
            changes: changes(self.commits),
            unsent: None,
        }))
    }
    /// The shared settings of these changes, each as the newest one leaves it. Nothing if that is not all.
    fn outgoing(
        self,
        host: &str,
        files: &Files,
        ahead: u64,
    ) -> Result<BTreeMap<String, Option<SettingValue>>, NativeError> {
        self.check()?;
        let mut unsent = BTreeMap::new();
        if self.fetch == "fresh" && self.is_whole(ahead) {
            for commit in self.commits {
                for (name, value) in commit.change(host, files).shared {
                    unsent.entry(name).or_insert(value);
                }
            }
        }
        Ok(unsent)
    }
}
/// Whom a setting in the history belongs to.
enum Owner {
    Everybody,
    ThisHost,
    Another,
    /// The entry does not say it.
    Unclear,
}
impl HistorySetting {
    fn owner(&self, host: &str) -> Owner {
        let known = match self.scope.as_str() {
            "shared" => return Owner::Everybody,
            "host" => true,
            "yard" => self.yard.is_some(),
            _ => false,
        };
        match &self.host_id {
            Some(id) if known && id == host => Owner::ThisHost,
            Some(_) if known => Owner::Another,
            _ => Owner::Unclear,
        }
    }
    /// The value afterwards; `None` if it was removed.
    fn after(self, files: &Files) -> (String, Option<SettingValue>) {
        let shows = self.value_available && !self.value_truncated;
        let is_file = self.kind != "scalar";
        let value = match self.change.as_str() {
            "deleted" => None,
            _ => Some(files.shown(&self.name, is_file, self.after.filter(|_| shows))),
        };
        (self.name, value)
    }
}
impl HistoryCommit {
    fn change(self, host: &str, files: &Files) -> WaitingChange {
        let mut change = WaitingChange {
            time: self.time,
            host: self.writer_host_id,
            shared: BTreeMap::new(),
            own: BTreeSet::new(),
        };
        for setting in self.settings {
            match setting.owner(host) {
                Owner::Everybody => {
                    let (name, value) = setting.after(files);
                    change.shared.insert(name, value);
                }
                Owner::Another => {}
                // What is not clear counts as its own.
                Owner::ThisHost | Owner::Unclear => {
                    change.own.insert(setting.name);
                }
            }
        }
        change
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireApplied {
    schema_version: u32,
    yards: Vec<WireYard>,
    inventory_valid: bool,
    tracked: Vec<String>,
}
#[derive(Deserialize)]
struct WireYard {
    yard: String,
    state: String,
    differences: Vec<WireDifference>,
    unknown: Vec<String>,
}
#[derive(Deserialize)]
struct WireDifference {
    name: String,
}
impl WireApplied {
    fn accept(self) -> Result<AppliedRead, NativeError> {
        let bounded = |count: usize| count <= MAX_ARRAY_ITEMS;
        if self.schema_version != 1
            || !bounded(self.yards.len())
            || !bounded(self.tracked.len())
            || !self
                .yards
                .iter()
                .all(|yard| bounded(yard.differences.len()) && bounded(yard.unknown.len()))
        {
            return Err(transport::invalid());
        }
        let yards = self.yards.into_iter().map(|yard| {
            let answer = YardApplied {
                state: match yard.state.as_str() {
                    "compared" => YardState::Compared,
                    "stopped" => YardState::Stopped,
                    "missing" => YardState::Missing,
                    _ => YardState::Unread,
                },
                differences: yard
                    .differences
                    .into_iter()
                    .map(|difference| difference.name)
                    .collect(),
                unknown: yard.unknown.into_iter().collect(),
            };
            (yard.yard, answer)
        });
        Ok(AppliedRead::Read {
            yards: yards.collect(),
            complete: self.inventory_valid,
            tracked: self.tracked.into_iter().collect(),
        })
    }
}

#[cfg(test)]
#[path = "shared_read_tests.rs"]
mod tests;
