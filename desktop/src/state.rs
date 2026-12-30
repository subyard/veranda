//! Nonsecret presentation drafts. No trust or operation-plan capabilities persist.
use crate::follow_ups::{Left, Marks};
use crate::worker::Remainder;
use serde::{Deserialize, Serialize};
use std::time::Instant;
use veranda_lib::local_fleet::{NativeError, YardKey};

/// Version 2 keys state by host and yard identity. Version 1 is discarded.
const SCHEMA: u32 = 2;
/// Each host has a few kinds of them at most.
const MAX_LEFT: usize = 64;

/// Runtime address of an owner request: a connection and a yard's current name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub connection: Option<String>,
    pub yard: Option<String>,
}

/// What saved state belongs to: an owner host, or one yard on it. The host ID
/// defaults to the hostname, so two owners can report the same one; the
/// connection, None for the local owner, keeps them apart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateKey {
    pub connection: Option<String>,
    pub host: String,
    pub yard: Option<YardKey>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub scope: StateKey,
    pub field: String,
    pub value: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationNote {
    pub scope: StateKey,
    pub operation_id: String,
    pub command: String,
    /// Saved before execute is sent; a restart cannot imply a confirmed outcome.
    pub outcome: String,
    /// The release that an update makes active: what finishes it names the same one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
}

/// The colours that the user chose instead of those of the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
}
impl Appearance {
    /// The name of a choice in the menu; none follows the system.
    pub fn name(choice: Option<Self>) -> &'static str {
        match choice {
            None => "system",
            Some(Self::Light) => "light",
            Some(Self::Dark) => "dark",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        [Self::Light, Self::Dark]
            .into_iter()
            .find(|choice| Self::name(Some(*choice)) == name)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppState {
    #[serde(default, skip_serializing_if = "crate::update::Preferences::empty")]
    pub update: crate::update::Preferences,
    schema: u32,
    /// Left out at its default, so that an earlier Veranda still reads the document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
    /// The names, codes and words of Subyard stand beside the plain texts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub advanced: bool,
    pub drafts: Vec<Draft>,
    pub operations: Vec<OperationNote>,
    /// What is still to do on a host. Left out while there is nothing, as above.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follow_ups: Vec<Left>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            update: Default::default(),
            appearance: None,
            advanced: false,
            drafts: vec![],
            operations: vec![],
            follow_ups: vec![],
        }
    }
}

fn identity(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn text(value: &str) -> bool {
    value.len() <= 8192
        && nonsecret(value)
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

// A presentation storage boundary, not the owner setting validator. Values
// containing obvious credential material are never written to app-local drafts.
fn nonsecret(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    ![
        "-----begin private key-----",
        "-----begin openssh private key-----",
        "password=",
        "\"password\":",
        "passwd=",
        "access_token=",
        "\"access_token\":",
        "api_key=",
        "\"api_key\":",
        "\"apikey\":",
        "client_secret=",
        "\"client_secret\":",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}
/// What a new yard is to be named and to start from.
pub const CREATE_NAME: &str = "create:name";
pub const CREATE_PRESET: &str = "create:preset";
pub const PROFILE_SELECTION: &str = "profiles:selection";
/// One profile switched on or off, followed by its name.
pub const PROFILE_DRAFT: &str = "profile:";
fn profile_list_value(value: &str) -> bool {
    value.split_whitespace().all(identity)
}
impl StateKey {
    fn valid(&self) -> bool {
        self.connection.as_deref().is_none_or(identity)
            && identity(&self.host)
            && self.yard.as_ref().is_none_or(YardKey::valid)
    }
}

/// Credential-free Git locations only. Authentication belongs to the owner.
pub fn repository_url(value: &str) -> bool {
    if value.is_empty()
        || value.len() > 1024
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
        || value.contains(['?', '#', '%'])
    {
        return false;
    }
    if let Some(rest) = value.strip_prefix("https://") {
        let authority = rest.split('/').next().unwrap_or("");
        return !authority.is_empty() && !authority.contains('@') && rest.contains('/');
    }
    if let Some(rest) = value.strip_prefix("ssh://") {
        let authority = rest.split('/').next().unwrap_or("");
        return !authority.is_empty()
            && rest.contains('/')
            && authority
                .split('@')
                .next()
                .is_none_or(|user| !user.contains(':'));
    }
    value
        .split_once(':')
        .is_some_and(|(host, path)| host.contains('@') && !host.contains('/') && !path.is_empty())
}

impl AppState {
    pub fn decode(bytes: &[u8]) -> Result<Self, NativeError> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        if bytes.len() > 128 * 1024 {
            return Err(invalid());
        }
        let document: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if document["schema"]
            .as_u64()
            .is_some_and(|schema| schema < u64::from(SCHEMA))
        {
            return Ok(Self::default());
        }
        let state: Self = serde_json::from_value(document).map_err(|_| invalid())?;
        state.validate()?;
        Ok(state)
    }
    fn validate(&self) -> Result<(), NativeError> {
        if self
            .update
            .pending
            .iter()
            .flat_map(|(a, b)| [a, b])
            .chain(&self.update.skipped)
            .any(|s| veranda_lib::download::Version::parse(s).is_none())
            || self.schema != SCHEMA
            || self.drafts.len() > 128
            || self.operations.len() > 32
        {
            return Err(invalid());
        }
        for (index, draft) in self.drafts.iter().enumerate() {
            let allowed = matches!(
                draft.field.as_str(),
                "create:name"
                    | "create:preset"
                    | "sync:repository"
                    | "remote:destination"
                    | "profiles:selection"
            ) || draft.field.strip_prefix("setting:").is_some_and(|name| {
                identity(name)
                    && ![
                        "PASSWORD",
                        "PASSPHRASE",
                        "PRIVATE_KEY",
                        "ACCESS_TOKEN",
                        "API_KEY",
                        "SECRET",
                    ]
                    .iter()
                    .any(|marker| name.to_ascii_uppercase().contains(marker))
            }) || draft
                .field
                .strip_prefix(PROFILE_DRAFT)
                .is_some_and(identity);
            if !draft.scope.valid()
                || !allowed
                || !text(&draft.value)
                || draft.field == "profiles:selection" && !profile_list_value(&draft.value)
                || draft.field == "sync:repository"
                    && !draft.value.is_empty()
                    && !repository_url(&draft.value)
                || self.drafts[..index]
                    .iter()
                    .any(|other| other.scope == draft.scope && other.field == draft.field)
            {
                return Err(invalid());
            }
        }
        let left = &self.follow_ups;
        if left.len() > MAX_LEFT || left.iter().any(|left| !left.scope.valid() || !left.valid()) {
            return Err(invalid());
        }
        if self.operations.iter().any(|note| {
            !note.scope.valid()
                || !identity(&note.operation_id)
                || !identity(&note.command)
                || note.release.as_ref().is_some_and(|name| !identity(name))
                || !matches!(
                    note.outcome.as_str(),
                    "unknown" | "completed" | "failed" | "cancelled"
                )
        }) {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn encode(&self) -> Result<Vec<u8>, NativeError> {
        self.validate()?;
        let bytes = serde_json::to_vec(self).map_err(|_| invalid())?;
        if bytes.len() > 128 * 1024 {
            return Err(invalid());
        }
        Ok(bytes)
    }
    pub fn value<'a>(&'a self, scope: &StateKey, field: &str) -> Option<&'a str> {
        self.drafts
            .iter()
            .find(|draft| &draft.scope == scope && draft.field == field)
            .map(|draft| draft.value.as_str())
    }
    pub fn remember(
        &mut self,
        scope: StateKey,
        field: String,
        value: String,
    ) -> Result<(), NativeError> {
        let mut next = self.clone();
        if field == "profiles:selection" {
            // Consolidate only after validating the replacement, and commit atomically.
            if !profile_list_value(&value) {
                return Err(invalid());
            }
            next.drafts
                .retain(|draft| draft.scope != scope || !draft.field.starts_with(PROFILE_DRAFT));
        }
        if let Some(draft) = next
            .drafts
            .iter_mut()
            .find(|draft| draft.scope == scope && draft.field == field)
        {
            draft.value = value;
        } else {
            next.drafts.push(Draft {
                scope,
                field,
                value,
            });
        }
        next.encode()?;
        *self = next;
        Ok(())
    }
    /// Operations that nobody knows the outcome of.
    pub fn unknown(&self) -> impl DoubleEndedIterator<Item = &OperationNote> {
        self.operations
            .iter()
            .filter(|note| note.outcome == "unknown")
    }
    pub fn intent(&mut self, note: OperationNote) -> Result<(), NativeError> {
        let mut next = self.clone();
        if next
            .operations
            .iter()
            .any(|old| old.operation_id == note.operation_id)
        {
            return Err(invalid());
        }
        if next.operations.len() == 32 {
            let Some(index) = next
                .operations
                .iter()
                .position(|old| old.outcome != "unknown")
            else {
                return Err(NativeError::new(
                    "outcome_history_full",
                    "Dismiss an unknown outcome before starting another operation.",
                ));
            };
            next.operations.remove(index);
        }
        next.operations.push(note);
        next.encode()?;
        *self = next;
        Ok(())
    }
    /// Release only a definitively unsubmitted attempt. Unknown admitted work
    /// remains in history until an authoritative owner outcome is received.
    pub fn not_submitted(&mut self, id: &str, _proof: &crate::worker::NotSubmitted) {
        self.operations.retain(|note| note.operation_id != id);
    }
    /// Replaces the full-list draft of a yard by one draft per switched profile. A profile
    /// that has a draft keeps it, because it is newer. Returns false if the drafts have no
    /// room; then the list is dropped without a replacement.
    pub fn split_profile_selection<'a>(
        &mut self,
        scope: &StateKey,
        switches: impl Iterator<Item = (&'a String, bool)>,
    ) -> bool {
        self.drafts
            .retain(|draft| &draft.scope != scope || draft.field != PROFILE_SELECTION);
        let mut next = self.clone();
        for (name, active) in switches {
            let field = format!("{PROFILE_DRAFT}{name}");
            if next.value(scope, &field).is_none() {
                next.drafts.push(Draft {
                    scope: scope.clone(),
                    field,
                    value: active.to_string(),
                });
            }
        }
        let fits = next.encode().is_ok();
        if fits {
            *self = next;
        }
        fits
    }
    /// Drops the drafts of a yard that its owner already carries out. Returns whether any was.
    pub fn settle(&mut self, scope: &StateKey, done: impl Fn(&str, &str) -> bool) -> bool {
        let before = self.drafts.len();
        self.drafts
            .retain(|draft| &draft.scope != scope || !done(&draft.field, &draft.value));
        self.drafts.len() != before
    }
    /// Drops the drafts of these fields. Returns whether there were any.
    pub fn forget(&mut self, scope: &StateKey, fields: &[String]) -> bool {
        self.settle(scope, |field, _| fields.iter().any(|gone| gone == field))
    }
    /// Drops the drafts of a removed connection and what was left to do there. Its unknown
    /// outcomes stay until dismissed.
    pub fn forget_drafts(&mut self, connection: &str) {
        self.follow_ups
            .retain(|left| left.scope.connection.as_deref() != Some(connection));
        self.drafts
            .retain(|draft| draft.scope.connection.as_deref() != Some(connection));
    }
    /// Forgets an unknown outcome at the user's request. Nothing is retried.
    pub fn dismiss(&mut self, id: &str) {
        self.operations
            .retain(|note| note.operation_id != id || note.outcome != "unknown");
    }
    /// The update to this release is finished on the host, so its interrupted attempts are no
    /// longer unknown. Returns whether there were any.
    pub fn finished_update(&mut self, host: &StateKey, release: &str) -> bool {
        let mut found = false;
        for note in &mut self.operations {
            if note.outcome == "unknown"
                && matches!(&*note.command, "update" | "migrate")
                && note.release.as_deref() == Some(release)
                && (&note.scope.connection, &note.scope.host) == (&host.connection, &host.host)
            {
                note.outcome = "completed".into();
                found = true;
            }
        }
        found
    }
    /// Keeps what is still to do on a host, each step once.
    pub fn keep(&mut self, rest: &Remainder, marks: &Marks) {
        for follow_up in &rest.follow_ups {
            let left = Left::new(&rest.host, follow_up, marks, rest.ended);
            self.follow_ups
                .retain(|old| old.scope != left.scope || old.kind != left.kind);
            if self.follow_ups.len() == MAX_LEFT {
                self.follow_ups.remove(0);
            }
            self.follow_ups.push(left);
        }
    }
    /// Drops what was done on this computer meanwhile. Returns whether there was any.
    pub fn settle_follow_ups(&mut self, marks: &Marks) -> bool {
        self.drop_follow_ups(|left| left.done(marks))
    }
    /// The host answered. The session that did so ends what was left to do before it was opened.
    pub fn answered(&mut self, host: &StateKey, session_began: Instant) -> bool {
        self.drop_follow_ups(|left| left.scope == *host && left.ends_with(session_began))
    }
    /// The user says so.
    pub fn follow_up_done(&mut self, done: &Left) -> bool {
        self.drop_follow_ups(|left| left == done)
    }
    fn drop_follow_ups(&mut self, done: impl Fn(&Left) -> bool) -> bool {
        let before = self.follow_ups.len();
        self.follow_ups.retain(|left| !done(left));
        self.follow_ups.len() != before
    }
    pub fn outcome(&mut self, id: &str, outcome: &str) {
        if !matches!(outcome, "completed" | "failed" | "cancelled" | "unknown") {
            return;
        }
        if let Some(note) = self
            .operations
            .iter_mut()
            .find(|note| note.operation_id == id)
        {
            note.outcome = outcome.into();
        }
    }
}

fn invalid() -> NativeError {
    NativeError::new("invalid_desktop_state", "Veranda could not save or read the entries that you did not apply. Look at them again, or close Veranda and open it again.")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scope(yard: Option<&str>) -> StateKey {
        StateKey {
            connection: Some("remote".into()),
            host: "owner".into(),
            yard: yard.map(|name| YardKey::Name(name.into())),
        }
    }
    #[test]
    fn unicode_multiline_drafts_survive_scope_switch_and_restart() {
        let mut state = AppState::default();
        state
            .remember(
                scope(Some("default")),
                "setting:LABEL".into(),
                "مرحبا\nProject α".into(),
            )
            .unwrap();
        state
            .remember(scope(None), "create:name".into(), "named".into())
            .unwrap();
        let restored = AppState::decode(&state.encode().unwrap()).unwrap();
        assert_eq!(
            restored.value(&scope(Some("default")), "setting:LABEL"),
            Some("مرحبا\nProject α")
        );
        assert_eq!(restored.value(&scope(None), "create:name"), Some("named"));
    }
    #[test]
    fn a_yard_id_and_the_same_text_as_a_name_keep_separate_state_across_restart() {
        let id = "0b0e7a52-3c1d-4f6a-8b9c-0d1e2f3a4b5c";
        let key = |yard| StateKey {
            connection: Some("remote".into()),
            host: "owner".into(),
            yard: Some(yard),
        };
        let (by_id, by_name) = (key(YardKey::Id(id.into())), key(YardKey::Name(id.into())));
        let mut state = AppState::default();
        for (key, value) in [(&by_id, "id"), (&by_name, "name")] {
            state
                .remember(key.clone(), "setting:LABEL".into(), value.into())
                .unwrap();
        }
        let restored = AppState::decode(&state.encode().unwrap()).unwrap();
        assert_eq!(restored.value(&by_id, "setting:LABEL"), Some("id"));
        assert_eq!(restored.value(&by_name, "setting:LABEL"), Some("name"));
        assert!(state
            .remember(
                key(YardKey::Id("default".into())),
                "setting:LABEL".into(),
                "malformed".into()
            )
            .is_err());
    }
    #[test]
    fn state_of_the_name_keyed_schema_is_discarded_and_damaged_state_is_refused() {
        let old = br#"{"schema":1,"drafts":[{"scope":{"connection":null,"yard":"default"},"field":"setting:LABEL","value":"old"}],"operations":[]}"#;
        let state = AppState::decode(old).unwrap();
        assert!(state.drafts.is_empty());
        assert!(state.encode().is_ok());
        for damaged in [
            br#"{"schema":3,"drafts":[],"operations":[]}"#.as_slice(),
            br#"{"drafts":[],"operations":[]}"#,
            b"{",
        ] {
            assert!(AppState::decode(damaged).is_err());
        }
    }
    #[test]
    fn restart_preserves_unknown_without_any_executable_capability() {
        let mut state = AppState::default();
        state
            .intent(OperationNote {
                scope: scope(None),
                operation_id: "operation-1".into(),
                command: "init".into(),
                outcome: "unknown".into(),
                release: None,
            })
            .unwrap();
        assert_eq!(
            AppState::decode(&state.encode().unwrap())
                .unwrap()
                .operations[0]
                .outcome,
            "unknown"
        );
        assert!(AppState::decode(
            br#"{"schema":2,"drafts":[],"operations":[],"plan_id":"capability"}"#
        )
        .is_err());
        state.outcome("operation-1", "running");
        assert_eq!(state.operations[0].outcome, "unknown");
    }

    #[test]
    fn definite_nonstart_releases_history_but_admitted_unknown_survives_restart() {
        let mut state = AppState::default();
        let proof = crate::worker::NotSubmitted(NativeError::new(
            "arbitrary_static_error",
            "Not admitted.",
        ));
        for index in 0..40 {
            let id = format!("operation-{index}");
            state
                .intent(OperationNote {
                    scope: scope(None),
                    operation_id: id.clone(),
                    command: "init".into(),
                    outcome: "unknown".into(),
                    release: None,
                })
                .unwrap();
            state.not_submitted(&id, &proof);
            state = AppState::decode(&state.encode().unwrap()).unwrap();
            assert!(state.operations.is_empty());
        }
        state
            .intent(OperationNote {
                scope: scope(None),
                operation_id: "admitted".into(),
                command: "init".into(),
                outcome: "unknown".into(),
                release: None,
            })
            .unwrap();
        state.outcome("admitted", "unknown");
        let restored = AppState::decode(&state.encode().unwrap()).unwrap();
        assert_eq!(restored.operations.len(), 1);
        assert_eq!(restored.operations[0].outcome, "unknown");
    }
    #[test]
    fn full_unknown_history_and_invalid_intent_are_atomic() {
        let mut state = AppState::default();
        let note = |index| OperationNote {
            scope: scope(None),
            operation_id: format!("operation-{index}"),
            command: "init".into(),
            outcome: "unknown".into(),
            release: None,
        };
        for index in 0..32 {
            state.intent(note(index)).unwrap();
        }
        let before = state.encode().unwrap();
        assert_eq!(
            state.intent(note(32)).unwrap_err().code,
            "outcome_history_full"
        );
        assert_eq!(state.encode().unwrap(), before);
        state.outcome("operation-0", "completed");
        let before = state.encode().unwrap();
        let mut invalid = note(32);
        invalid.scope.host = "bad/owner".into();
        assert!(state.intent(invalid).is_err());
        assert_eq!(state.encode().unwrap(), before);
        state.intent(note(32)).unwrap();
        assert_eq!(state.operations.len(), 32);
        assert!(state
            .operations
            .iter()
            .any(|op| op.operation_id == "operation-32" && op.outcome == "unknown"));
    }
    #[test]
    fn dismissing_an_unknown_outcome_frees_its_place_and_touches_nothing_else() {
        let mut state = AppState::default();
        let note = |index| OperationNote {
            scope: scope(None),
            operation_id: format!("operation-{index}"),
            command: "init".into(),
            outcome: "unknown".into(),
            release: None,
        };
        for index in 0..32 {
            state.intent(note(index)).unwrap();
        }
        state.outcome("operation-1", "completed");
        state.dismiss("operation-1");
        state.dismiss("operation-0");
        let restored = AppState::decode(&state.encode().unwrap()).unwrap();
        assert_eq!(restored.operations.len(), 31);
        assert_eq!(restored.operations[0].operation_id, "operation-1");
        state.intent(note(32)).unwrap();
        assert!(state
            .operations
            .iter()
            .all(|note| note.operation_id != "operation-0"));
    }
    #[test]
    fn a_finished_update_settles_its_interrupted_attempts_on_that_host_only() {
        let (host, other) = (
            scope(None),
            StateKey {
                connection: None,
                ..scope(None)
            },
        );
        let mut state = AppState::default();
        for (id, scope, command, release) in [
            ("interrupted", &host, "update", Some("0.44.0-a")),
            ("another-update", &host, "update", Some("0.45.0-b")),
            ("unnamed", &host, "update", None),
            ("another-host", &other, "update", Some("0.44.0-a")),
            ("something-else", &host, "init", Some("0.44.0-a")),
        ] {
            state
                .intent(OperationNote {
                    scope: scope.clone(),
                    operation_id: id.into(),
                    command: command.into(),
                    outcome: "unknown".into(),
                    release: release.map(Into::into),
                })
                .unwrap();
        }
        // It is told after a restart too.
        let mut state = AppState::decode(&state.encode().unwrap()).unwrap();
        assert!(state.finished_update(&host, "0.44.0-a"));
        let left: Vec<_> = state.unknown().map(|note| &*note.operation_id).collect();
        assert_eq!(
            left,
            [
                "another-update",
                "unnamed",
                "another-host",
                "something-else"
            ]
        );
        assert!(!state.finished_update(&host, "0.44.0-a"));
    }
    #[test]
    fn a_removed_connection_leaves_no_drafts_but_its_unknown_outcomes() {
        let mut state = AppState::default();
        let local = StateKey {
            connection: None,
            ..scope(None)
        };
        for key in [local.clone(), scope(None), scope(Some("default"))] {
            state
                .remember(key, "setting:LABEL".into(), "kept".into())
                .unwrap();
        }
        state
            .intent(OperationNote {
                scope: scope(Some("default")),
                operation_id: "operation-1".into(),
                command: "init".into(),
                outcome: "unknown".into(),
                release: None,
            })
            .unwrap();
        state.forget_drafts("remote");
        let restored = AppState::decode(&state.encode().unwrap()).unwrap();
        assert_eq!(restored.drafts.len(), 1);
        assert_eq!(restored.value(&local, "setting:LABEL"), Some("kept"));
        assert_eq!(restored.operations.len(), 1);
    }
    #[test]
    fn credentials_and_invalid_fields_never_enter_persisted_drafts() {
        for url in [
            "https://user:password@example/repo",
            "https://example/repo?token=secret",
            "ssh://user:secret@example/repo",
            "https://user%3Asecret@example/repo",
        ] {
            assert!(!repository_url(url));
        }
        for url in [
            "https://example/repo.git",
            "ssh://git@example/repo.git",
            "git@example:repo.git",
        ] {
            assert!(repository_url(url));
        }
        let mut state = AppState::default();
        assert!(state
            .remember(scope(None), "privateKey".into(), "secret".into())
            .is_err());
        assert!(state
            .remember(
                scope(None),
                "sync:repository".into(),
                "https://example/repo?token=secret".into()
            )
            .is_err());
        assert!(state
            .remember(
                scope(None),
                "setting:LABEL".into(),
                "password=secret".into()
            )
            .is_err());
        assert!(state
            .remember(scope(None), "setting:ACCESS_TOKEN".into(), "opaque".into())
            .is_err());
        assert!(state.drafts.is_empty());
    }
}
