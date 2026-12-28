//! The settings of a host or a yard: what a row says, where a value comes from and which editor
//! can change it.
use crate::profiles::{is_profile_setting, LIST};
use crate::state::{AppState, Scope, StateKey};
use crate::wording::{self, plural};
use veranda_lib::client::{Provenance, Setting};
use veranda_lib::functions::{Subyard, UNKNOWN};
use veranda_lib::words::{capital, hidden, trim};

/// The role of the settings that `config set --local` writes. A level also has Git settings,
/// which are kept in the repository.
pub const LOCAL_ROLE: &str = "scalar settings";

/// The draft of a setting is saved under this and its name.
pub const DRAFT: &str = "setting:";

/// The level that the open page changes.
pub fn level(scope: &Scope) -> &'static str {
    if scope.yard.is_some() {
        "yard"
    } else {
        "host"
    }
}

/// Whether a setting can be changed at one level. Every editor of settings asks this.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Allowed,
    /// The host keeps it, or Veranda excludes its type.
    Refused,
    /// Its type, kind, application or the state of a level is one that Veranda does not know, so
    /// sending a value back could change it.
    Unknown,
}
pub fn change(setting: &Setting, level: &str) -> Change {
    let excluded = matches!(
        setting.value_type(),
        "absolute-path" | "regular-file" | "executable"
    );
    let states = setting.provenance().iter().map(Provenance::status);
    if !setting.editable() || !setting.scopes().contains(&level) || excluded {
        Change::Refused
    } else if [setting.value_type(), setting.kind(), setting.application()]
        .into_iter()
        .chain(states)
        .any(|value| value == "unknown")
    {
        Change::Unknown
    } else {
        Change::Allowed
    }
}

fn built_in(level: &Provenance) -> bool {
    level.scope() == "default"
}

/// Whether the value comes from anywhere but Subyard itself; `None` if the host does not say it.
pub fn changed(setting: &Setting) -> Option<bool> {
    let levels = setting.provenance();
    if levels.iter().any(|level| level.status() == "unknown") || levels.is_empty() {
        return None;
    }
    let mut used = levels.iter().filter(|level| level.status() == "effective");
    // Without a value in force every level is unset: nobody changed it.
    Some(used.any(|level| !built_in(level)))
}

/// Whether the page of this object lists a setting. The environments have a page of their own.
pub fn belongs(setting: &Setting, level: &str) -> bool {
    let scopes = setting.scopes();
    !is_profile_setting(setting.name())
        && (level == "yard" || scopes.contains(&level) || scopes.contains(&"shared"))
}

/// The heading that a setting stands under. The host names the part of Subyard it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Topic {
    Network,
    Yard,
    Tools,
    TestMachines,
    Host,
    Secrets,
    Other,
}
impl Topic {
    pub const ALL: [Self; 7] = [
        Self::Network,
        Self::Yard,
        Self::Tools,
        Self::TestMachines,
        Self::Host,
        Self::Secrets,
        Self::Other,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Network => "Network",
            Self::Yard => "Yard",
            Self::Tools => "Environments and tools",
            Self::TestMachines => "Test machines",
            Self::Host => "Host",
            Self::Secrets => "Secrets",
            Self::Other => "Other",
        }
    }
    fn of(owner: &str) -> Self {
        match owner {
            "host-network" | "web-preview" => Self::Network,
            "yard-runtime" | "yard-resources" | "yard-storage" | "yard-identity"
            | "yard-security" => Self::Yard,
            "environment-profile" | "agent-integration" | "coding-tool-integration" => Self::Tools,
            "test-vms" => Self::TestMachines,
            "host-storage" | "host-security" | "boot-power" | "remote-connection" => Self::Host,
            _ if owner.starts_with("profile:") => Self::Tools,
            _ if owner.starts_with("credential-") => Self::Secrets,
            _ => Self::Other,
        }
    }
}

/// A value as the user reads it.
fn shown(setting: &Setting, value: Option<&str>) -> String {
    let Some(value) = value else {
        return "not shown".into();
    };
    match (setting.value_type(), value) {
        ("boolean", "1") => return "yes".into(),
        ("boolean", "0") => return "no".into(),
        _ => {}
    }
    let mut lines = value.lines().map(trim).filter(|line| !line.is_empty());
    match (lines.next(), lines.count()) {
        (None, _) => "empty".into(),
        (Some(line), 0) => line.into(),
        (Some(_), more) => plural(more + 1, "line"),
    }
}
fn now(setting: &Setting) -> String {
    let set = setting
        .provenance()
        .iter()
        .any(|level| level.status() != "unset");
    if setting.value().is_none() && !set {
        "not set".into()
    } else {
        shown(setting, setting.value())
    }
}

/// When a saved value is used.
fn effect(setting: &Setting) -> &'static str {
    match setting.application() {
        "next command" => "takes effect with the next action of Subyard",
        "yard init" | "config apply" => "takes effect after “Apply settings”",
        _ => "this Veranda does not know when it takes effect",
    }
}

/// What a list row says about one setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingRow {
    pub name: String,
    pub title: String,
    pub detail: String,
    pub value: String,
    pub changed: bool,
    /// The user wrote a value that is not saved on the host yet.
    pub draft: bool,
    pub topic: Topic,
    /// What the search looks at.
    text: String,
}

/// What Subyard says about a setting stands with it where its title does not say the same.
fn with_words(setting: &Setting, text: String) -> String {
    match wording::described(setting) {
        Some(said) => format!("{text}\n{said}"),
        None => text,
    }
}

/// Every name of a setting, for the search.
pub fn words_of(setting: &Setting) -> String {
    let name = setting.name();
    let summary = setting.summary().unwrap_or_default();
    let words = veranda_lib::words::setting(name);
    format!("{}\n{name}\n{words}\n{summary}", wording::setting(setting))
}

/// The settings of an object in the order of the page.
pub fn rows(
    settings: &[Setting],
    scope: &Scope,
    state: &AppState,
    key: &StateKey,
) -> Vec<SettingRow> {
    let level = level(scope);
    let listed = settings.iter().filter(|setting| belongs(setting, level));
    let mut rows: Vec<_> = listed
        .map(|setting| {
            let (name, value) = (setting.name(), now(setting));
            let title = wording::setting(setting);
            let field = format!("{DRAFT}{name}");
            let raw = setting.value().unwrap_or_default();
            SettingRow {
                name: name.into(),
                detail: if state.advanced {
                    with_words(setting, format!("{name} · {}", effect(setting)))
                } else {
                    with_words(setting, capital(effect(setting)))
                },
                changed: changed(setting) == Some(true),
                draft: change(setting, level) == Change::Allowed
                    && state.value(key, &field).is_some(),
                topic: Topic::of(setting.owner()),
                // The other names are found although they are not shown.
                text: format!("{}\n{value}\n{raw}", words_of(setting)).to_lowercase(),
                title,
                value,
            }
        })
        .collect();
    rows.sort_by_key(|row| row.topic);
    rows
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    Changed,
    All,
}
impl SettingRow {
    pub fn passes(&self, filter: Filter) -> bool {
        filter == Filter::All || self.changed || self.draft
    }
    pub fn found(&self, query: &str) -> bool {
        self.text.contains(&query.trim().to_lowercase())
    }
}

/// What stands in place of an empty list.
pub fn nothing(rows: &[SettingRow], filter: Filter, query: &str) -> String {
    let query = query.trim();
    let elsewhere = rows.iter().filter(|row| row.found(query)).count();
    match (query, filter, elsewhere) {
        ("", Filter::Changed, _) => "All settings are at their defaults.".into(),
        ("", Filter::All, _) => "There are no settings here.".into(),
        (_, Filter::Changed, more @ 1..) => format!(
            "No changed setting matches “{query}”. All settings have {more} that {}.",
            if more == 1 { "does" } else { "do" }
        ),
        _ => format!("No setting matches “{query}”."),
    }
}

/// One level that has a value for a setting; the first one wins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub place: String,
    pub value: String,
    pub used: bool,
    /// What holds after the value of this level is reset, if it can be.
    pub reset: Option<String>,
}

/// How a value is entered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Editor {
    /// Values and what the user reads for them.
    Choice(Vec<(String, String)>),
    Line,
    Text,
}

/// One setting with everything that its dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingView {
    pub title: String,
    pub origin: String,
    pub layers: Vec<Layer>,
    pub effect: String,
    pub editor: Option<Editor>,
    /// Why there is no editor.
    pub locked: Option<String>,
    /// It is locked because Veranda has no editor for it.
    pub missing: Option<String>,
    pub range: Option<String>,
    /// The value in force, as an editor starts with it.
    pub value: String,
    /// What this level has saved on the host.
    own: Option<String>,
}
impl SettingView {
    /// Whether the text is a change for this level. A value that comes from elsewhere can be
    /// saved here too, so that it stays when the other one changes.
    pub fn changes(&self, text: &str) -> bool {
        self.own.as_deref() != Some(text)
    }
}

/// The name of a place that can hold a value.
fn place(level: &Provenance, scope: &Scope, host: &str) -> String {
    let who = match level.scope() {
        "default" => return "Built-in default".into(),
        "command" => return "This session of Subyard".into(),
        "yard" => scope
            .yard
            .as_ref()
            .map_or("This yard".into(), |yard| format!("Yard {yard}")),
        "host" => host.into(),
        "shared" => capital(wording::SHARED),
        _ => return "A level that this Veranda does not know".into(),
    };
    match level.role() {
        LOCAL_ROLE | "file settings" => format!("{who} · saved on this host"),
        role if role.starts_with("Git ") => format!("{who} · shared settings"),
        _ => who,
    }
}
/// The same, and with advanced details how Subyard names it.
fn source(level: &Provenance, scope: &Scope, host: &str, advanced: bool) -> String {
    let place = place(level, scope, host);
    match level.role() {
        _ if !advanced => place,
        "" => format!("{place} · {}", level.scope()),
        role => format!("{place} · {} ({role})", level.scope()),
    }
}

/// Settings of these types can hold several lines.
fn multiline(setting: &Setting) -> bool {
    matches!(
        setting.value_type(),
        "multiline" | "mount-list" | "link-list"
    )
}

pub fn view(
    setting: &Setting,
    scope: &Scope,
    host: &str,
    subyard: &Subyard,
    advanced: bool,
) -> SettingView {
    let level = level(scope);
    let allowed = change(setting, level);
    let yes_no = [("1", "yes"), ("0", "no")].map(|(value, text)| (value.into(), text.into()));
    // An editor would not show such a character, and its text would read as another value.
    let chosen = setting.value_type() == "boolean" || !setting.choices().is_empty();
    let concealed = !chosen
        && [setting.value(), own(setting, level)]
            .into_iter()
            .flatten()
            .any(|value| value.contains(hidden));
    let editor = (allowed == Change::Allowed && !concealed).then(|| match setting.choices() {
        _ if setting.value_type() == "boolean" => Editor::Choice(yes_no.to_vec()),
        [] if multiline(setting) => Editor::Text,
        [] => Editor::Line,
        choices => Editor::Choice(choices.iter().map(|v| (v.clone(), v.clone())).collect()),
    });
    let file = setting.kind() == "file" || setting.value_type() == "regular-file";
    let missing = (allowed == Change::Refused && file).then(|| {
        "This setting is a file, and Subyard does not offer its contents to Veranda.".to_owned()
    });
    let locked = match allowed {
        Change::Allowed if concealed => Some(
            "Its value has invisible characters, so it cannot be changed here. It can be reset where this page saved it.".into(),
        ),
        Change::Allowed => None,
        Change::Unknown if subyard.newer() => Some(UNKNOWN.into()),
        Change::Unknown => Some("This server describes the setting in a way that this Veranda does not know, so it cannot be changed here.".into()),
        Change::Refused if missing.is_some() => None,
        Change::Refused if setting.editable() && !setting.scopes().contains(&level) => {
            Some(if scope.yard.is_some() {
                "It holds for the whole host and cannot be set for one yard.".into()
            } else {
                "It is set for each yard by itself.".to_owned()
            })
        }
        Change::Refused if setting.editable() => {
            Some("Veranda does not change paths and programs of a host.".into())
        }
        Change::Refused => Some("Subyard sets this itself. It cannot be changed.".into()),
    };
    let set: Vec<_> = setting
        .provenance()
        .iter()
        .rev()
        .filter(|level| level.status() != "unset")
        .collect();
    let layers = set.iter().enumerate().map(|(index, layer)| {
        let own = layer.scope() == level && layer.role() == LOCAL_ROLE;
        let reset = (own && allowed == Change::Allowed).then(|| match set.get(index + 1) {
            // Resetting a hidden value changes nothing that is in use.
            _ if layer.status() != "effective" => "Reset removes this hidden value.".into(),
            Some(below) => format!(
                "Reset goes back to {} from: {}",
                shown(setting, below.value()),
                place(below, scope, host)
            ),
            None => "Without it the setting is not set.".to_owned(),
        });
        Layer {
            place: source(layer, scope, host, advanced),
            value: shown(setting, layer.value()),
            used: layer.status() == "effective",
            reset,
        }
    });
    let object = scope.yard.as_ref().map_or_else(
        || host.to_owned(),
        |yard| format!("yard {yard} {}", wording::on(host)),
    );
    let numbers = matches!(setting.value_type(), "integer" | "port");
    let limited = numbers && (setting.minimum(), setting.maximum()) != (0, 0);
    SettingView {
        title: wording::setting(setting),
        origin: if advanced {
            format!("{} · now for {object}: {}", setting.name(), now(setting))
        } else {
            format!("Now for {object}: {}", now(setting))
        },
        layers: layers.collect(),
        effect: with_words(setting, format!("{}.", capital(effect(setting)))),
        editor,
        locked,
        missing,
        range: limited.then(|| format!("{} to {}", setting.minimum(), setting.maximum())),
        value: setting.value().unwrap_or_default().into(),
        own: own(setting, level).map(str::to_owned),
    }
}

pub fn set_arguments(name: &str, value: &str, scope: &Scope) -> Vec<String> {
    ["set", name, value, "--scope", level(scope), "--local"]
        .map(String::from)
        .into()
}
pub fn unset_arguments(name: &str, scope: &Scope) -> Vec<String> {
    ["unset", name, "--scope", level(scope), "--local"]
        .map(String::from)
        .into()
}

/// The value that this level has saved on the host.
fn own<'a>(setting: &'a Setting, level: &str) -> Option<&'a str> {
    let mut layers = setting.provenance().iter();
    let own = layers.find(|layer| layer.scope() == level && layer.role() == LOCAL_ROLE)?;
    own.value().filter(|_| own.status() != "unset")
}

/// Ends the drafts that the host carries out already. Returns whether there were any.
pub fn settle(settings: &[Setting], scope: &Scope, state: &mut AppState, key: &StateKey) -> bool {
    state.settle(key, |field, value| {
        let name = field.strip_prefix(DRAFT);
        name.and_then(|name| settings.iter().find(|setting| setting.name() == name))
            .is_some_and(|setting| own(setting, level(scope)) == Some(value))
    })
}

/// Whether the settings of a yard include its environments, which have a page of their own.
pub fn environments(settings: &[Setting]) -> bool {
    settings.iter().any(|setting| setting.name() == LIST)
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
