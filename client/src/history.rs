//! `host.sync.history`: the changes of the shared settings that a host saved, has not shared yet
//! or could receive.
use crate::local_fleet::NativeError;
use crate::transport;
use serde::Deserialize;

/// How many changes one list has at most.
pub(crate) const LISTED: usize = 20;

/// One answer of the host: a list of changes and how the copy on the host stands.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    schema_version: u32,
    registration: String,
    available: bool,
    head: String,
    upstream: String,
    pub ahead: u64,
    behind: u64,
    pub fetch: String,
    fetch_failure: Option<String>,
    last_fetch: String,
    commits: Vec<Commit>,
    more: bool,
}

/// One saved change. Its texts come from everybody who can write to the repository.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub id: String,
    pub time: String,
    pub subject: String,
    pub subject_truncated: bool,
    /// The host that made it, as the change states it. Anyone can write any name.
    pub writer_host_id: Option<String>,
    pub paths: Vec<ChangedPath>,
    pub paths_omitted: u64,
    pub settings: Vec<ChangedSetting>,
    pub settings_omitted: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ChangedPath {
    path: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedSetting {
    pub name: String,
    pub kind: String,
    pub scope: String,
    pub host_id: Option<String>,
    pub yard: Option<String>,
    pub change: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Whether the host tells the values.
    pub value_available: bool,
    #[serde(default)]
    pub value_truncated: bool,
}

/// What the lists were made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetch {
    /// The Git server was asked for this answer.
    Fresh,
    /// The last look at the Git server.
    Earlier,
    Failed(FetchFailure),
    /// There is no Git server to ask.
    Nowhere,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchFailure {
    Network,
    SignIn,
    KeyLocked,
    ServerKey,
    Other,
}

#[derive(Clone, Debug)]
pub struct History {
    /// The host has a usable copy of the repository.
    pub available: bool,
    /// Numbers of changes that only the host has, and that only the shared copy has.
    pub ahead: u64,
    pub behind: u64,
    pub fetch: Fetch,
    /// When the Git server was last asked; empty if never.
    pub last_fetch: String,
    pub incoming: Vec<Commit>,
    pub outgoing: Vec<Commit>,
    /// All changes in the copy of the host, the outgoing ones among them.
    pub saved: Vec<Commit>,
    /// There are older ones.
    pub more: bool,
}

impl Page {
    pub(crate) fn accept(mut self) -> Result<Self, NativeError> {
        let valid = self.schema_version == 1
            && short(&self.registration, 8192)
            && short(&self.head, 64)
            && short(&self.upstream, 64)
            && short(&self.fetch, 128)
            && short(&self.last_fetch, 128)
            && may(&self.fetch_failure, 128)
            && self.commits.len() <= 100
            && self.commits.iter().all(Commit::valid);
        if !valid {
            return Err(transport::invalid());
        }
        self.commits.iter_mut().for_each(Commit::clean);
        Ok(self)
    }
    fn fetched(&self) -> Fetch {
        match &*self.fetch {
            "fresh" => Fetch::Fresh,
            "offline-cached" => Fetch::Earlier,
            "unavailable" => Fetch::Nowhere,
            "failed" => Fetch::Failed(match self.fetch_failure.as_deref() {
                Some("network") => FetchFailure::Network,
                Some("auth") => FetchFailure::SignIn,
                Some("key-locked") => FetchFailure::KeyLocked,
                Some("host-key") => FetchFailure::ServerKey,
                _ => FetchFailure::Other,
            }),
            _ => Fetch::Unknown,
        }
    }
}

/// The contract counts characters.
fn short(value: &str, limit: usize) -> bool {
    value.chars().take(limit + 1).count() <= limit
}
fn may(value: &Option<String>, limit: usize) -> bool {
    value.as_ref().is_none_or(|value| short(value, limit))
}

impl Commit {
    fn valid(&self) -> bool {
        !self.id.is_empty()
            && short(&self.id, 64)
            && short(&self.time, 64)
            && short(&self.subject, 256)
            && may(&self.writer_host_id, 255)
            && self.paths.len() <= 64
            && self.paths.iter().all(|changed| short(&changed.path, 1024))
            && self.settings.len() <= 64
            && self.settings.iter().all(|setting| {
                !setting.name.is_empty()
                    && short(&setting.name, 128)
                    && short(&setting.kind, 128)
                    && short(&setting.scope, 128)
                    && short(&setting.change, 128)
                    && may(&setting.host_id, 8192)
                    && may(&setting.yard, 8192)
                    && may(&setting.before, 512)
                    && may(&setting.after, 512)
            })
    }
    /// A line stays a line, whatever was written into the repository.
    fn clean(&mut self) {
        let line = |text: &mut String| {
            if text.contains(char::is_control) {
                *text = text.replace(char::is_control, " ");
            }
        };
        line(&mut self.subject);
        self.writer_host_id.iter_mut().for_each(line);
        for setting in &mut self.settings {
            line(&mut setting.name);
            let texts = [
                &mut setting.host_id,
                &mut setting.yard,
                &mut setting.before,
                &mut setting.after,
            ];
            texts.into_iter().flatten().for_each(line);
        }
    }
}

impl History {
    /// `incoming` decides how the copy stands: it alone was asked for with the Git server.
    pub(crate) fn new(incoming: Page, outgoing: Option<Page>, saved: Page) -> Self {
        Self {
            available: incoming.available,
            ahead: incoming.ahead,
            behind: incoming.behind,
            fetch: incoming.fetched(),
            last_fetch: incoming.last_fetch,
            incoming: incoming.commits,
            outgoing: outgoing.map_or_else(Vec::new, |page| page.commits),
            saved: saved.commits,
            more: saved.more,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn fixture() -> Value {
        let text = include_str!("../../contract/yard-rpc/v1/fixtures/host-sync-history.json");
        serde_json::from_str::<Value>(text).unwrap()["result"].clone()
    }
    fn read(value: Value) -> Result<Page, NativeError> {
        serde_json::from_value::<Page>(value)
            .map_err(|_| transport::invalid())
            .and_then(Page::accept)
    }

    #[test]
    fn the_answer_with_the_git_server_decides_how_the_copy_stands() {
        let incoming = read(fixture()).unwrap();
        let mut older = fixture();
        older["behind"] = json!(0);
        older["fetch"] = json!("offline-cached");
        older["more"] = json!(true);
        let history = History::new(incoming, None, read(older).unwrap());
        assert_eq!((history.ahead, history.behind), (1, 1));
        assert_eq!(history.fetch, Fetch::Failed(FetchFailure::Network));
        assert!(history.more && history.outgoing.is_empty());
        let change = &history.incoming[0].settings;
        assert_eq!(change[0].after.as_deref(), Some("images:debian/13"));
        assert!(!change[1].value_available && change[1].before.is_none());
    }

    #[test]
    fn a_reason_or_state_of_a_later_release_stays_readable() {
        for (fetch, reason, expected) in [
            ("failed", "later", Fetch::Failed(FetchFailure::Other)),
            (
                "failed",
                "key-locked",
                Fetch::Failed(FetchFailure::KeyLocked),
            ),
            ("later", "auth", Fetch::Unknown),
            ("fresh", "", Fetch::Fresh),
        ] {
            let mut answer = fixture();
            answer["fetch"] = json!(fetch);
            answer["fetchFailure"] = json!(reason);
            assert_eq!(read(answer).unwrap().fetched(), expected);
        }
    }

    #[test]
    fn a_text_is_one_line_and_not_longer_than_the_contract_allows() {
        let mut answer = fixture();
        answer["commits"][0]["subject"] = json!("a\nb\u{7}");
        assert_eq!(read(answer).unwrap().commits[0].subject, "a b ");
        let mut answer = fixture();
        answer["commits"][0]["subject"] = json!("ä".repeat(256));
        assert!(read(answer.clone()).is_ok());
        // What is drawn with more characters is counted as it was received.
        let long = "a".repeat(254) + "\u{200c}\u{202e}";
        answer["commits"][0]["subject"] = json!(long);
        assert_eq!(read(answer).unwrap().commits[0].subject, long);
        for (place, value) in [
            ("/commits/0/subject", json!("a".repeat(257))),
            ("/commits/0/id", json!("")),
            ("/commits/0/settings/0/after", json!("a".repeat(513))),
            ("/schemaVersion", json!(2)),
        ] {
            let mut answer = fixture();
            *answer.pointer_mut(place).unwrap() = value;
            assert!(read(answer).is_err(), "{place}");
        }
    }
}
