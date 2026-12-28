//! Which environment profiles a yard selects, and the one change that saves a draft of it.
//!
//! Subyard decides a profile by settings levels in rising precedence. A full list
//! (`ENVIRONMENT_PROFILES`) replaces everything below its level. `ENVIRONMENT_PROFILES_ADD` and
//! `ENVIRONMENT_PROFILES_REMOVE` change what the lower levels decided and the full list of their
//! own level; at one level, remove wins. Veranda writes those two in the yard's own settings.
use crate::settings::{change as setting_change, Change as SettingChange, LOCAL_ROLE};
use crate::state::{AppState, StateKey, PROFILE_DRAFT, PROFILE_SELECTION};
use crate::status::Icon;
use veranda_lib::client::{Profile, Selection, Setting};
use veranda_lib::functions::UNKNOWN;
use veranda_lib::protocol::SelectionAction;

pub const LIST: &str = "ENVIRONMENT_PROFILES";
const ADD: &str = "ENVIRONMENT_PROFILES_ADD";
const REMOVE: &str = "ENVIRONMENT_PROFILES_REMOVE";
/// Settings with their own surface on the Profiles page.
pub fn is_profile_setting(name: &str) -> bool {
    matches!(name, LIST | ADD | REMOVE)
}

/// What the yard's own two settings say, and what holds without them.
struct Levels {
    add: Vec<String>,
    remove: Vec<String>,
    /// The profiles that are on without the yard's own additions and removals.
    base: Vec<String>,
}

enum Mode {
    /// The owner has no single additions and removals: a full list is saved.
    List,
    Levels(Levels),
    /// The levels exist, but no change of this yard's settings can be made; why.
    Blocked(String),
}

/// The profile switches of one yard with the user's draft.
pub struct ProfileForm {
    chosen: Vec<String>,
    /// The same without the draft.
    saved: Vec<String>,
    mode: Mode,
    names: Vec<String>,
}

impl Default for ProfileForm {
    fn default() -> Self {
        Self {
            chosen: vec![],
            saved: vec![],
            mode: Mode::List,
            names: vec![],
        }
    }
}

impl ProfileForm {
    /// `settings` is the text shown in place of the settings if there are none; `newer` tells
    /// that the owner's Subyard is newer than this Veranda.
    pub fn new(
        profiles: &[Profile],
        selection: &Selection,
        settings: Result<&[Setting], String>,
        newer: bool,
        state: &AppState,
        key: &StateKey,
    ) -> Self {
        let mode = mode(profiles, selection, settings, newer);
        let names: Vec<_> = profiles
            .iter()
            .map(|profile| profile.name().to_owned())
            .collect();
        let chosen = match &mode {
            Mode::List => profile_selection(
                state,
                key,
                selection.present(),
                selection.requested(),
                selection.effective(),
            ),
            Mode::Blocked(_) => selection.effective().to_vec(),
            Mode::Levels(levels) => names
                .iter()
                .filter(
                    |name| match state.value(key, &format!("{PROFILE_DRAFT}{name}")) {
                        Some("true") => true,
                        Some("false") => false,
                        _ => levels.on(name),
                    },
                )
                .cloned()
                .collect(),
        };
        let saved = match &mode {
            Mode::List if selection.present() => selection.requested().to_vec(),
            Mode::List | Mode::Blocked(_) => selection.effective().to_vec(),
            Mode::Levels(levels) => names
                .iter()
                .filter(|name| levels.on(name))
                .cloned()
                .collect(),
        };
        Self {
            chosen,
            saved,
            mode,
            names,
        }
    }
    pub fn selected(&self, name: &str) -> bool {
        self.chosen.iter().any(|chosen| chosen == name)
    }
    fn saved(&self, name: &str) -> bool {
        self.saved.iter().any(|saved| saved == name)
    }
    pub fn blocked(&self) -> Option<&str> {
        match &self.mode {
            Mode::Blocked(reason) => Some(reason),
            _ => None,
        }
    }
    /// Changes the draft; returns the field and value that save it.
    pub fn toggle(&mut self, name: &str, active: bool) -> (String, String) {
        toggle_profile(&mut self.chosen, name, active);
        match self.mode {
            Mode::List => (PROFILE_SELECTION.into(), self.chosen.join(" ")),
            _ => (format!("{PROFILE_DRAFT}{name}"), active.to_string()),
        }
    }
    /// The arguments of the one `config` plan that saves the draft for this yard. None if
    /// the yard already has it.
    pub fn change(&self) -> Option<Vec<String>> {
        let mut arguments = vec!["set".to_owned()];
        match &self.mode {
            Mode::Blocked(_) => return None,
            Mode::List => arguments.extend([LIST.into(), self.chosen.join(" ")]),
            Mode::Levels(levels) => {
                let (add, remove) = levels.with(&self.names, |name| self.selected(name));
                // The owner writes all pairs of one plan together.
                for (setting, old, new) in
                    [(ADD, &levels.add, add), (REMOVE, &levels.remove, remove)]
                {
                    if *old != new {
                        arguments.extend([setting.into(), new.join(" ")]);
                    }
                }
                if arguments.len() == 1 {
                    return None;
                }
            }
        }
        arguments.extend(["--scope", "yard", "--local"].map(String::from));
        Some(arguments)
    }
    /// Turns a full list drafted for an engine without the levels into one draft per switched
    /// profile. None if there is no such list; false if the drafts had no room for it.
    pub fn convert(
        &self,
        selection: &Selection,
        state: &mut AppState,
        key: &StateKey,
    ) -> Option<bool> {
        let Mode::Levels(_) = &self.mode else {
            return None;
        };
        let list = words(state.value(key, PROFILE_SELECTION)?);
        let reported = selection.effective();
        let on = list.iter().filter(|name| !reported.contains(name));
        let off = reported.iter().filter(|name| !list.contains(name));
        let switches = on
            .map(|name| (name, true))
            .chain(off.map(|name| (name, false)));
        Some(state.split_profile_selection(key, switches))
    }
    /// Ends the drafts that the yard already has. Returns whether there were any.
    pub fn settle(&self, state: &mut AppState, key: &StateKey) -> bool {
        let Mode::Levels(levels) = &self.mode else {
            return false;
        };
        // A profile that the owner does not list says nothing about its draft.
        state.settle(key, |field, value| {
            field.strip_prefix(PROFILE_DRAFT).is_some_and(|name| {
                self.names.iter().any(|known| known == name) && levels.on(name).to_string() == value
            })
        })
    }
}

impl Levels {
    fn on(&self, name: &str) -> bool {
        let has = |names: &[String]| names.iter().any(|value| value == name);
        !has(&self.remove) && (has(&self.add) || has(&self.base))
    }
    /// Both settings after the switches in `wanted`. Every name that needs no change stays as
    /// it is, also one in both settings or one that the owner does not list as a profile.
    fn with(&self, names: &[String], wanted: impl Fn(&str) -> bool) -> (Vec<String>, Vec<String>) {
        let (mut add, mut remove) = (self.add.clone(), self.remove.clone());
        for name in names {
            let wanted = wanted(name);
            if wanted == self.on(name) {
                continue;
            }
            let below = self.base.contains(name);
            toggle_profile(&mut add, name, wanted && !below);
            toggle_profile(&mut remove, name, !wanted && below);
        }
        (add, remove)
    }
}

fn mode(
    profiles: &[Profile],
    selection: &Selection,
    settings: Result<&[Setting], String>,
    newer: bool,
) -> Mode {
    let blocked = |reason: &str| Mode::Blocked(reason.into());
    let settings = match settings {
        Ok(settings) => settings,
        // Without them a full list could replace choices that are not shown.
        Err(reason) => {
            return Mode::Blocked(format!(
                "Environments cannot be changed without the settings of this yard. {reason}"
            ))
        }
    };
    let unreadable = || {
        blocked("This server does not say which environments the yard itself turns on or off, so they cannot be changed here.")
    };
    let unknown = || {
        if newer {
            blocked(UNKNOWN)
        } else {
            unreadable()
        }
    };
    // A level that Veranda does not know decides about a profile; no change may override it.
    if profiles
        .iter()
        .flat_map(Profile::provenance)
        .any(|level| matches!(level.action(), SelectionAction::Unknown(_)))
    {
        return unknown();
    }
    let find = |name| settings.iter().find(|setting| setting.name() == name);
    let refused = || blocked("This server does not allow changing the environments of this yard.");
    // Every setting that a change would write.
    let written = |settings: &[&Setting]| {
        let changes = settings.iter().map(|setting| {
            match setting_change(setting, "yard") {
                // The change is a list of names.
                SettingChange::Allowed if setting.value_type() != "name-list" => {
                    SettingChange::Unknown
                }
                change => change,
            }
        });
        let changes: Vec<_> = changes.collect();
        if changes.contains(&SettingChange::Refused) {
            Err(refused())
        } else if changes.contains(&SettingChange::Unknown) {
            Err(unknown())
        } else {
            Ok(())
        }
    };
    let (add, remove) = match (find(ADD), find(REMOVE)) {
        (None, None) => {
            return find(LIST).map_or_else(unreadable, |list| {
                written(&[list]).map_or_else(|blocked| blocked, |()| Mode::List)
            })
        }
        (Some(add), Some(remove)) => (add, remove),
        _ => return refused(),
    };
    if let Err(blocked) = written(&[add, remove]) {
        return blocked;
    }
    if selection
        .provenance()
        .iter()
        .any(|level| level.scope() == "command" && level.status() != "unset")
    {
        return blocked("Subyard was started with a fixed list of environments, which hides every saved choice. They cannot be changed here.");
    }
    let own = |scope: &str, role: &str| scope == "yard" && role == LOCAL_ROLE;
    let mut lists = [vec![], vec![]];
    for (setting, names) in [add, remove].into_iter().zip(&mut lists) {
        let Some(level) = setting
            .provenance()
            .iter()
            .find(|level| own(level.scope(), level.role()))
        else {
            return unreadable();
        };
        *names = match (level.value(), level.status()) {
            (Some(value), _) => words(value),
            // The owner reports an empty setting as overridden, without a value.
            (None, "unset" | "overridden") => vec![],
            // A value above the contract's size limit is in effect but left out.
            _ => return unreadable(),
        };
    }
    let [add, remove] = lists;
    // A profile that no level names has no levels, but a selected one has, and so have the
    // default profiles.
    if profiles
        .iter()
        .all(|profile| profile.provenance().is_empty())
        || profiles.iter().any(|profile| {
            profile.provenance().is_empty()
                && selection
                    .effective()
                    .iter()
                    .any(|name| name == profile.name())
        })
    {
        return unreadable();
    }
    let mut base = vec![];
    for profile in profiles {
        let mut below = false;
        for level in profile.provenance() {
            let own = own(level.scope(), level.role());
            match level.action() {
                // A value that was withheld must not be overwritten as if it were empty.
                SelectionAction::Add if own => {
                    if !add.iter().any(|name| name == profile.name()) {
                        return unreadable();
                    }
                }
                SelectionAction::Remove if own => {
                    if !remove.iter().any(|name| name == profile.name()) {
                        return unreadable();
                    }
                }
                SelectionAction::Default | SelectionAction::List | SelectionAction::Add => {
                    below = true;
                }
                SelectionAction::Excluded | SelectionAction::Remove => below = false,
                SelectionAction::Unknown(_) => return unknown(),
            }
        }
        if below {
            base.push(profile.name().to_owned());
        }
    }
    Mode::Levels(Levels { add, remove, base })
}

/// Keeps the order of the host and names that it does not list.
fn profile_selection(
    state: &AppState,
    scope: &StateKey,
    present: bool,
    requested: &[String],
    effective: &[String],
) -> Vec<String> {
    if let Some(value) = state.value(scope, PROFILE_SELECTION) {
        // AppState validates the list before admitting it.
        return value.split_whitespace().map(str::to_owned).collect();
    }
    let mut chosen = if present { requested } else { effective }.to_vec();
    for draft in &state.drafts {
        if &draft.scope == scope {
            if let Some(name) = draft.field.strip_prefix(PROFILE_DRAFT) {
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
fn toggle_profile(chosen: &mut Vec<String>, name: &str, active: bool) {
    if !active {
        chosen.retain(|value| value != name);
    } else if !chosen.iter().any(|value| value == name) {
        chosen.push(name.into());
    }
}

fn words(value: &str) -> Vec<String> {
    value.split_whitespace().map(str::to_owned).collect()
}

/// What a list row says about one environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentRow {
    pub name: String,
    pub detail: String,
    /// The tick, with the draft of the user.
    pub on: bool,
    /// The tick can be changed.
    pub free: bool,
    /// What the host found in the running yard.
    pub state: (Icon, &'static str),
    /// The button that sets it up in the yard.
    pub setup: Option<&'static str>,
}

/// The environments of a yard in the order of the host. `current` tells that nothing changed
/// since they were read.
pub fn rows(profiles: &[Profile], form: &ProfileForm, current: bool) -> Vec<EnvironmentRow> {
    let row = |profile: &Profile| {
        let name = profile.name();
        let used = profile.effective() && form.saved(name);
        let on = form.selected(name);
        let detail = if !profile.eligible() {
            match profile.eligibility() {
                "exclusive-role" | "dedicated-role-required" => {
                    "Only for a yard that was created with it."
                }
                "lifecycle-only" => "Cannot be turned on by itself.",
                _ => "Not available for this yard.",
            }
            .into()
        } else if on != form.saved(name) {
            format!("Will be turned {}.", if on { "on" } else { "off" })
        } else if !on {
            "Off.".into()
        } else {
            turned_on(profile)
        };
        let state = if !profile.eligible() {
            (Icon::Stopped, "Not available")
        } else if !current {
            (Icon::Unknown, "being checked")
        } else {
            in_the_yard(profile, used, on)
        };
        let setup = match profile.convergence() {
            "changes-required" => Some("Set up…"),
            "current" => Some("Set up again…"),
            _ => None,
        };
        EnvironmentRow {
            name: name.into(),
            detail,
            on,
            free: profile.eligible() && form.blocked().is_none(),
            state,
            setup: setup.filter(|_| used && on && profile.eligible() && profile.provisionable()),
        }
    };
    profiles.iter().map(row).collect()
}
/// Who turned it on: the last level that says so wins.
fn turned_on(profile: &Profile) -> String {
    let levels = profile.provenance().iter().rev();
    let mut deciding = levels.filter(|level| {
        matches!(
            level.action(),
            SelectionAction::Add | SelectionAction::List | SelectionAction::Default
        )
    });
    match deciding.next() {
        Some(level) if *level.action() == SelectionAction::Default => {
            "Turned on by default.".into()
        }
        Some(level) => format!("Turned on for {}.", reach(level.scope())),
        None => "Turned on.".into(),
    }
}
/// What the host found in the yard, in words that no one takes for the tick. `used` tells that the
/// environment is turned on, `on` that it is or will be.
fn in_the_yard(profile: &Profile, used: bool, on: bool) -> (Icon, &'static str) {
    match (profile.convergence(), profile.diagnostic()) {
        ("current", _) if used => (Icon::Ok, "In the yard"),
        ("current", _) => (Icon::Stopped, "Still in the yard"),
        ("changes-required", _) if used => (Icon::Attention, "Needs setup"),
        ("changes-required", _) if on => (Icon::Stopped, "Not in the yard yet"),
        ("changes-required", _) => (Icon::Stopped, "Not in the yard"),
        ("not-applicable", _) => (Icon::Info, "Nothing to set up"),
        (_, Some("yard-not-running" | "yard-unavailable")) => {
            (Icon::Stopped, "Known when the yard runs")
        }
        // A host need not look for what is turned off.
        _ if !used => (Icon::Stopped, "Not checked yet"),
        _ => (Icon::Unknown, "Cannot be checked"),
    }
}

/// "+android −github" for what a draft changes; None if it changes nothing.
pub fn difference(profiles: &[Profile], form: &ProfileForm) -> Option<String> {
    let changed = profiles.iter().filter_map(|profile| {
        let on = form.selected(profile.name());
        let sign = if on { '+' } else { '−' };
        (on != form.saved(profile.name())).then(|| format!("{sign}{}", profile.name()))
    });
    let changed: Vec<_> = changed.collect();
    (!changed.is_empty()).then(|| changed.join(" "))
}
/// The fields that hold the draft of a selection.
pub fn drafts(state: &AppState, key: &StateKey) -> Vec<String> {
    let own = state.drafts.iter().filter(|draft| {
        draft.scope == *key
            && (draft.field == PROFILE_SELECTION || draft.field.starts_with(PROFILE_DRAFT))
    });
    own.map(|draft| draft.field.clone()).collect()
}

fn reach(scope: &str) -> &str {
    match scope {
        "shared" => crate::wording::SHARED,
        "host" => "this host",
        "yard" => "this yard",
        "command" => "this session",
        _ => "another level",
    }
}

/// Single choices that a full list of a higher level hides. None if there are none.
pub fn hidden_choices(profiles: &[Profile]) -> Option<String> {
    let mut hidden = vec![];
    let mut list = "";
    for profile in profiles {
        let levels = profile.provenance();
        let Some(last) = levels.iter().rposition(|level| {
            matches!(
                level.action(),
                SelectionAction::List | SelectionAction::Excluded
            )
        }) else {
            continue;
        };
        for level in &levels[..last] {
            let action = match level.action() {
                SelectionAction::Add => "on",
                SelectionAction::Remove => "off",
                _ => continue,
            };
            list = levels[last].scope();
            hidden.push(format!(
                "{} {action} for {}",
                profile.name(),
                reach(level.scope())
            ));
        }
    }
    (!hidden.is_empty()).then(|| {
        format!(
            "A full list saved for {} hides these choices: {}.",
            reach(list),
            hidden.join(", ")
        )
    })
}

#[cfg(test)]
#[path = "profiles_tests.rs"]
mod tests;
#[cfg(test)]
mod selection_tests {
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
