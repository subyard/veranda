//! Editor lifetime follows deliberate selection, never background inventory freshness.
use crate::state::Scope;
use veranda_lib::client::{HostSyncStatus, Provenance, Setting};
use veranda_lib::functions::{Function, Subyard, UNKNOWN};
use veranda_lib::local_fleet::YardReadiness;
#[derive(Default)]
pub struct FormLifetime {
    key: Option<(u64, Scope)>,
}
impl FormLifetime {
    pub fn change(&mut self, generation: u64, scope: &Scope) -> bool {
        if self
            .key
            .as_ref()
            .is_some_and(|(old_generation, old_scope)| {
                *old_generation == generation && old_scope == scope
            })
        {
            return false;
        }
        self.key = Some((generation, scope.clone()));
        true
    }
}
/// Whether the controls for reviewed changes work, and the text for the disabled ones if the
/// host does not offer such changes.
pub struct Gate {
    pub open: bool,
    pub reason: Option<String>,
}
impl Gate {
    pub fn new(subyard: &Subyard, function: Function, ready: bool) -> Self {
        let reason = subyard.offers(function).err().map(|answer| answer.text);
        Self {
            open: ready && reason.is_none(),
            reason,
        }
    }
}
/// Whether a setting can be changed at one level. Every editor of settings asks this.
#[derive(Debug, PartialEq, Eq)]
pub enum SettingChange {
    Allowed,
    /// The owner keeps it, or Veranda excludes its type.
    Refused,
    /// Its type, kind, application or the state of a level is one that Veranda does not know, so
    /// sending a value back could change it.
    Unknown,
}
pub fn setting_change(setting: &Setting, level: &str) -> SettingChange {
    let excluded = matches!(
        setting.value_type(),
        "absolute-path" | "regular-file" | "executable"
    );
    let states = setting.provenance().iter().map(Provenance::status);
    if !setting.editable() || !setting.scopes().contains(&level) || excluded {
        SettingChange::Refused
    } else if [setting.value_type(), setting.kind(), setting.application()]
        .into_iter()
        .chain(states)
        .any(|value| value == "unknown")
    {
        SettingChange::Unknown
    } else {
        SettingChange::Allowed
    }
}
/// How one setting is shown for a host or yard.
pub struct SettingAccess {
    pub editable: bool,
    /// Why it is read-only, if an update of Veranda would change that.
    pub note: Option<&'static str>,
}
pub fn setting_access(setting: &Setting, scope: &Scope, subyard: &Subyard) -> SettingAccess {
    let level = if scope.yard.is_some() { "yard" } else { "host" };
    let change = setting_change(setting, level);
    SettingAccess {
        note: (change == SettingChange::Unknown && subyard.newer()).then_some(UNKNOWN),
        editable: change == SettingChange::Allowed,
    }
}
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
        "Sync actions are disabled because the owner reports an unknown automation policy.",
    );
    SyncNotes {
        git: automation.or(note(
            sync.registration() != "unknown",
            "Git actions are disabled because the owner reports an unknown registration.",
        )),
        credentials: automation.or(note(
            sync.credentials().state() != "unknown",
            "Sync now is disabled because the owner reports an unknown credential state.",
        )),
    }
}
/// Presentation preserves owner ordering and invisible names; it does not decide policy.
pub fn profile_selection(
    state: &crate::state::AppState,
    scope: &crate::state::StateKey,
    present: bool,
    requested: &[String],
    effective: &[String],
) -> Vec<String> {
    if let Some(value) = state.value(scope, crate::state::PROFILE_SELECTION) {
        // AppState validates the list before admitting it.
        return value.split_whitespace().map(str::to_owned).collect();
    }
    let mut chosen = if present { requested } else { effective }.to_vec();
    for draft in &state.drafts {
        if &draft.scope == scope {
            if let Some(name) = draft.field.strip_prefix(crate::state::PROFILE_DRAFT) {
                match draft.value.as_str() {
                    "true" => toggle_profile(&mut chosen, name, true),
                    "false" => toggle_profile(&mut chosen, name, false),
                    _ => (),
                }
            }
        }
    }
    chosen
}
pub fn toggle_profile(chosen: &mut Vec<String>, name: &str, active: bool) {
    if !active {
        chosen.retain(|value| value != name);
    } else if !chosen.iter().any(|value| value == name) {
        chosen.push(name.into());
    }
}
/// Facts of the owner's last check worth reading in a yard list. None means
/// nothing to report, including a yard that was never checked.
pub fn readiness_summary(readiness: &YardReadiness) -> Option<String> {
    let mut facts = Vec::new();
    if readiness.security_fail {
        facts.push("security failure".to_owned());
    }
    match readiness.findings {
        0 => {}
        1 => facts.push("1 finding".into()),
        count => facts.push(format!("{count} findings")),
    }
    if readiness.unknown > 0 {
        facts.push(format!("{} unknown", readiness.unknown));
    }
    if !matches!(readiness.freshness.as_str(), "absent" | "current") {
        facts.push(format!("check {}", readiness.freshness.label()));
    }
    (!facts.is_empty()).then(|| facts.join(", "))
}
/// The Overview line, which also names the time of the check.
pub fn readiness_detail(readiness: &YardReadiness) -> String {
    let summary = readiness_summary(readiness);
    if summary.is_none() && readiness.freshness.as_str() == "absent" {
        return "Readiness: not checked yet".into();
    }
    format!(
        "Readiness: {}{}",
        summary.as_deref().unwrap_or("no findings"),
        readiness
            .observed_at
            .as_ref()
            .map_or_else(String::new, |time| format!(" · Checked: {time}"))
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readiness_is_plain_text_and_an_absent_check_is_not_alarming() {
        let readiness = |value| serde_json::from_value::<YardReadiness>(value).unwrap();
        for (value, summary, detail) in [
            (
                serde_json::json!({"freshness":"absent","findings":0,"unknown":0}),
                None,
                "Readiness: not checked yet",
            ),
            (
                serde_json::json!({"freshness":"current","observedAt":"T","findings":0,"unknown":0}),
                None,
                "Readiness: no findings · Checked: T",
            ),
            (
                serde_json::json!({"freshness":"current","findings":1,"unknown":0}),
                Some("1 finding"),
                "Readiness: 1 finding",
            ),
            (
                serde_json::json!({"freshness":"stale","observedAt":"T","findings":2,"unknown":3,"securityFail":true}),
                Some("security failure, 2 findings, 3 unknown, check stale"),
                "Readiness: security failure, 2 findings, 3 unknown, check stale · Checked: T",
            ),
            (
                serde_json::json!({"freshness":"outdated","findings":0,"unknown":0}),
                Some("check outdated"),
                "Readiness: check outdated",
            ),
            (
                serde_json::json!({"freshness":"future-freshness","findings":0,"unknown":0}),
                Some("check unknown"),
                "Readiness: check unknown",
            ),
        ] {
            let readiness = readiness(value);
            assert_eq!(readiness_summary(&readiness).as_deref(), summary);
            assert_eq!(readiness_detail(&readiness), detail);
        }
    }
    #[test]
    fn reads_and_inactive_hints_retain_editors_until_deliberate_navigation() {
        let host = Scope {
            connection: Some("owner".into()),
            yard: None,
        };
        let mut lifetime = FormLifetime::default();
        assert!(lifetime.change(1, &host));
        for _ in 0..100 {
            assert!(!lifetime.change(1, &host));
        }
        assert!(lifetime.change(2, &host)); // Explicit reselection gets new callbacks.
        let yard = Scope {
            connection: host.connection,
            yard: Some("default".into()),
        };
        assert!(lifetime.change(3, &yard));
        assert!(!lifetime.change(3, &yard));
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    use crate::state::{AppState, StateKey, PROFILE_SELECTION};
    use veranda_lib::local_fleet::YardKey;
    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).into()).collect()
    }
    #[test]
    fn ordered_intent_survives_hidden_catalog_entries_refresh_and_restart() {
        let scope = StateKey {
            connection: None,
            host: "owner".into(),
            yard: Some(YardKey::Name("default".into())),
        };
        let mut state = AppState::default();
        let requested = names(&["hidden", "a", "a", "filtered"]);
        assert_eq!(
            profile_selection(&state, &scope, true, &requested, &names(&["a"])),
            requested
        );
        assert!(profile_selection(&state, &scope, true, &[], &names(&["default"])).is_empty());
        assert_eq!(
            profile_selection(&state, &scope, false, &[], &names(&["default"])),
            names(&["default"])
        );
        state
            .remember(scope.clone(), "profile:orphan".into(), "true".into())
            .unwrap();
        state
            .remember(scope.clone(), "profile:filtered".into(), "false".into())
            .unwrap();
        let mut chosen = profile_selection(&state, &scope, true, &requested, &[]);
        assert_eq!(chosen, names(&["hidden", "a", "a", "orphan"]));
        toggle_profile(&mut chosen, "a", true); // Existing duplicates survive checking.
        assert_eq!(chosen, names(&["hidden", "a", "a", "orphan"]));
        toggle_profile(&mut chosen, "a", false);
        toggle_profile(&mut chosen, "new", true);
        assert_eq!(chosen, names(&["hidden", "orphan", "new"]));
        state
            .remember(scope.clone(), PROFILE_SELECTION.into(), chosen.join(" "))
            .unwrap();
        let restored = AppState::decode(&state.encode().unwrap()).unwrap();
        assert_eq!(
            profile_selection(&restored, &scope, false, &[], &names(&["changed-default"])),
            chosen
        );
        state
            .remember(scope.clone(), PROFILE_SELECTION.into(), "".into())
            .unwrap();
        assert!(profile_selection(&state, &scope, false, &[], &names(&["default"])).is_empty());
    }
    #[test]
    fn legacy_consolidation_is_atomic_at_storage_limit_and_preserves_other_scopes() {
        let scope = StateKey {
            connection: None,
            host: "owner".into(),
            yard: Some(YardKey::Name("default".into())),
        };
        let other = StateKey {
            connection: None,
            host: "owner".into(),
            yard: Some(YardKey::Name("other".into())),
        };
        let mut state = AppState::default();
        state
            .remember(other.clone(), "profile:orphan".into(), "true".into())
            .unwrap();
        state
            .remember(scope.clone(), "setting:LABEL".into(), "keep".into())
            .unwrap();
        for i in 0..126 {
            state
                .remember(scope.clone(), format!("profile:p{i}"), "true".into())
                .unwrap();
        }
        let before = state.encode().unwrap();
        assert!(state
            .remember(scope.clone(), PROFILE_SELECTION.into(), "bad/name".into())
            .is_err());
        assert_eq!(state.encode().unwrap(), before);
        let chosen = profile_selection(&state, &scope, true, &[], &[]);
        state
            .remember(scope.clone(), PROFILE_SELECTION.into(), chosen.join(" "))
            .unwrap();
        assert_eq!(state.drafts.len(), 3);
        assert_eq!(state.value(&other, "profile:orphan"), Some("true"));
        assert_eq!(state.value(&scope, "setting:LABEL"), Some("keep"));
        let before = state.encode().unwrap();
        for value in ["password=secret".to_string(), vec!["a"; 4097].join(" ")] {
            assert!(state
                .remember(scope.clone(), PROFILE_SELECTION.into(), value)
                .is_err());
            assert_eq!(state.encode().unwrap(), before);
        }
    }
    #[test]
    fn long_ordered_drafts_fit_the_original_text_budget_without_json_overhead() {
        let scope = StateKey {
            connection: None,
            host: "owner".into(),
            yard: Some(YardKey::Name("default".into())),
        };
        for chosen in [vec!["a".to_owned(); 1025], vec!["legacy".to_owned(); 1000]] {
            let mut state = AppState::default();
            state
                .remember(scope.clone(), PROFILE_SELECTION.into(), chosen.join(" "))
                .unwrap();
            let restored = AppState::decode(&state.encode().unwrap()).unwrap();
            let mut edited = profile_selection(&restored, &scope, true, &[], &[]);
            assert_eq!(edited, chosen);
            toggle_profile(&mut edited, &chosen[0], true);
            assert_eq!(edited, chosen);
            toggle_profile(&mut edited, "new", true);
            assert_eq!(&edited[..chosen.len()], &chosen);
            state
                .remember(scope.clone(), PROFILE_SELECTION.into(), edited.join(" "))
                .unwrap();
            let restored = AppState::decode(&state.encode().unwrap()).unwrap();
            assert_eq!(
                profile_selection(&restored, &scope, false, &[], &names(&["changed"])),
                edited
            );
        }
        let mut state = AppState::default();
        let boundary = vec!["a"; 4096].join(" ") + " "; // Exactly8192 bytes, all valid names.
        assert_eq!(boundary.len(), 8192);
        state
            .remember(scope.clone(), PROFILE_SELECTION.into(), boundary.clone())
            .unwrap();
        let before = state.encode().unwrap();
        assert!(state
            .remember(scope.clone(), PROFILE_SELECTION.into(), boundary + "a")
            .is_err());
        assert_eq!(state.encode().unwrap(), before);
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;
    use serde_json::{json, Value};
    use veranda_lib::vocabulary::CONTRACT_REVISION;

    fn subyard(revision: u32) -> Subyard {
        Subyard::new("0.44.0", revision, vec![])
    }

    #[test]
    fn a_disabled_control_has_a_text_only_if_the_host_does_not_offer_its_function() {
        let needs = Function::Changes.needs().iter();
        let all: Vec<_> = needs.map(|need| need.as_str().to_owned()).collect();
        let complete = Subyard::new("0.43.0", CONTRACT_REVISION, all);
        for ready in [true, false] {
            let gate = Gate::new(&complete, Function::Changes, ready);
            assert_eq!((gate.open, gate.reason), (ready, None));
            let gate = Gate::new(&subyard(CONTRACT_REVISION), Function::Changes, ready);
            assert!(!gate.open);
            assert_eq!(
                gate.reason.as_deref(),
                Some("This server does not offer this.")
            );
        }
    }

    #[test]
    fn a_setting_that_is_not_understood_is_read_only_and_names_the_update_of_veranda() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../contract/yard-rpc/v1/fixtures/settings-list.json"
        ))
        .unwrap();
        let yard = Scope {
            connection: None,
            yard: Some("default".into()),
        };
        let access = |change: Value, revision| {
            let mut setting = fixture["result"]["settings"][0].clone();
            for (field, value) in change.as_object().unwrap() {
                setting[field] = value.clone();
            }
            let setting: Setting = serde_json::from_value(setting).unwrap();
            let access = setting_access(&setting, &yard, &subyard(revision));
            (access.editable, access.note)
        };
        let newer = CONTRACT_REVISION + 1;
        assert_eq!(access(json!({}), newer), (true, None));
        let levels = |status| json!([{"scope": "yard", "role": "scalar settings", "status": status, "value": "1"}]);
        assert_eq!(
            access(json!({"provenance": levels("overridden")}), newer),
            (true, None)
        );
        for unknown in [
            json!({"type": "future"}),
            json!({"kind": "future"}),
            json!({"application": "future"}),
            json!({"provenance": levels("future")}),
        ] {
            assert_eq!(access(unknown.clone(), CONTRACT_REVISION), (false, None));
            assert_eq!(access(unknown, newer), (false, Some(UNKNOWN)));
        }
        // An update of Veranda does not change what the owner keeps to itself.
        for change in [
            json!({"type": "future", "editable": false}),
            json!({"type": "future", "scopes": ["host"]}),
            json!({"type": "executable"}),
            json!({"type": "executable", "application": "future"}),
        ] {
            assert_eq!(access(change, newer), (false, None));
        }
    }
}
