//! Which environment profiles a yard selects, and the one change that saves a draft of it.
//!
//! Subyard decides a profile by settings levels in rising precedence. A full list
//! (`ENVIRONMENT_PROFILES`) replaces everything below its level. `ENVIRONMENT_PROFILES_ADD` and
//! `ENVIRONMENT_PROFILES_REMOVE` change what the lower levels decided and the full list of their
//! own level; at one level, remove wins. Veranda writes those two in the yard's own settings.
use crate::presentation::{profile_selection, setting_change, toggle_profile, SettingChange};
use crate::state::{AppState, StateKey, PROFILE_DRAFT, PROFILE_SELECTION};
use veranda_lib::client::{Profile, Selection, Setting};
use veranda_lib::functions::UNKNOWN;
use veranda_lib::protocol::SelectionAction;

pub const LIST: &str = "ENVIRONMENT_PROFILES";
const ADD: &str = "ENVIRONMENT_PROFILES_ADD";
const REMOVE: &str = "ENVIRONMENT_PROFILES_REMOVE";
/// The role of the settings that `config set --scope yard --local` writes. The yard also has
/// Git settings, a lower level of the same scope.
const LOCAL_ROLE: &str = "scalar settings";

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
    mode: Mode,
    names: Vec<String>,
}

impl Default for ProfileForm {
    fn default() -> Self {
        Self {
            chosen: vec![],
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
        Self {
            chosen,
            mode,
            names,
        }
    }
    pub fn selected(&self, name: &str) -> bool {
        self.chosen.iter().any(|chosen| chosen == name)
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
    /// How a change is saved, for the page.
    pub fn note(&self) -> &str {
        match &self.mode {
            Mode::List => {
                "A change saves the full list for this yard and takes effect after Apply settings."
            }
            Mode::Levels(_) => {
                "A change is saved for this yard only and takes effect after Apply settings."
            }
            Mode::Blocked(reason) => reason,
        }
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
                "Profiles cannot be changed without the settings of this yard.\n{reason}"
            ))
        }
    };
    let unreadable = || {
        blocked("The owner does not report which profiles this yard adds or removes itself. Profiles cannot be changed here.")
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
    let refused = || {
        blocked("The owner does not allow changing the profiles of this yard. Profiles cannot be changed here.")
    };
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
        return blocked("The owner session was started with a fixed profile list, which overrides every saved choice. Profiles cannot be changed here.");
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

fn words(value: &str) -> Vec<String> {
    value.split_whitespace().map(str::to_owned).collect()
}

fn reach(scope: &str) -> &str {
    match scope {
        "shared" => "all hosts",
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
