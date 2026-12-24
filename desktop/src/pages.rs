//! GTK keeps draft widgets alive while authoritative facts and action gates change.
use gtk::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use subyard_veranda::presentation::{profile_selection, toggle_profile, FormLifetime};
use subyard_veranda::state::{repository_url, AppState, Scope, StateKey, PROFILE_SELECTION};
use subyard_veranda::worker::Details;
use veranda_lib::client::{Fact, HostSyncStatus, Profile, Provenance, Setting};

#[derive(Clone)]
pub enum Action {
    Draft(String, String),
    Plan(Scope, String, Vec<String>),
    Session(Option<String>, String, bool),
    Error(String),
}
pub type Callback = Rc<dyn Fn(Action)>;

#[derive(Clone, Copy)]
pub struct PageContext<'a> {
    pub generation: u64,
    pub scope: &'a Scope,
    /// Where this scope's drafts are saved.
    pub key: &'a StateKey,
    pub state: &'a AppState,
}

struct SettingRow {
    root: gtk::Box,
    fact: gtk::Label,
    editor: gtk::TextView,
    set: gtk::Button,
    unset: gtk::Button,
}
struct ProfileRow {
    root: gtk::Box,
    fact: gtk::Label,
    check: gtk::CheckButton,
    provision: gtk::Button,
}
struct Creation {
    entry: gtk::Entry,
    preset: gtk::DropDown,
    options: Rc<RefCell<Vec<String>>>,
    create: gtk::Button,
    admitted: Rc<Cell<bool>>,
}
struct Synchronization {
    fact: gtk::Label,
    git: gtk::Label,
    credentials: gtk::Label,
    repository: gtk::Entry,
    actions: Vec<gtk::Button>,
}
/// An Overview action. The buttons exist once, so a refresh or another selection
/// keeps their focus and accessible objects.
struct ActionButton {
    button: gtk::Button,
    /// Offered for hosts (false), yards (true) or both.
    yard: Option<bool>,
    plans: bool,
}
#[derive(Default)]
struct Forms {
    lifetime: FormLifetime,
    settings: HashMap<String, SettingRow>,
    profiles: HashMap<String, ProfileRow>,
    selected: Rc<RefCell<Vec<String>>>,
    selection: Option<gtk::Label>,
    apply_profiles: Option<gtk::Button>,
    creation: Option<Creation>,
    synchronization: Option<Synchronization>,
}

pub struct Pages {
    pub actions: gtk::Box,
    pub creation: gtk::Box,
    pub profiles: gtk::Box,
    pub settings: gtk::Box,
    pub sync: gtk::Box,
    pub operation: gtk::Box,
    pub operation_text: gtk::Label,
    operation_scroll: gtk::ScrolledWindow,
    pub outcomes: gtk::Box,
    pub outcomes_scroll: gtk::ScrolledWindow,
    action_buttons: Vec<ActionButton>,
    /// The selection the kept action buttons act on.
    action_target: Rc<RefCell<Option<(Scope, Callback)>>>,
    pub execute: gtk::Button,
    pub discard: gtk::Button,
    pub cancel: gtk::Button,
    forms: RefCell<Forms>,
    updating: Rc<Cell<bool>>,
    diagnostic_facts: gtk::Label,
}
fn column() -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, 12)
}
fn clear(column: &gtk::Box) {
    while let Some(child) = column.first_child() {
        column.remove(&child);
    }
}
fn label(column: &gtk::Box, text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_selectable(true);
    column.append(&label);
    label
}
fn button(column: &gtk::Box, title: &str, callback: &Callback, action: Action) -> gtk::Button {
    let button = gtk::Button::with_mnemonic(title);
    button.set_halign(gtk::Align::Start);
    let callback = callback.clone();
    button.connect_clicked(move |_| callback(action.clone()));
    column.append(&button);
    button
}
fn plan(scope: &Scope, command: &str, args: &[&str]) -> Action {
    Action::Plan(
        scope.clone(),
        command.into(),
        args.iter().map(|s| (*s).into()).collect(),
    )
}
fn provenance(values: &[Provenance]) -> String {
    values
        .iter()
        .map(|p| {
            format!(
                "{} · {} · {}: {}",
                p.scope(),
                p.role(),
                p.status(),
                p.value().unwrap_or("Unavailable")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn entry(
    column: &gtk::Box,
    title: &str,
    value: &str,
    field: &str,
    callback: &Callback,
) -> gtk::Entry {
    let entry = gtk::Entry::builder().text(value).max_length(1024).build();
    entry.update_property(&[gtk::accessible::Property::Label(title)]);
    let caption = gtk::Label::new(Some(title));
    caption.set_xalign(0.0);
    caption.set_mnemonic_widget(Some(&entry));
    column.append(&caption);
    column.append(&entry);
    let callback = callback.clone();
    let field = field.to_owned();
    entry.connect_changed(move |entry| {
        callback(Action::Draft(field.clone(), entry.text().to_string()))
    });
    entry
}
fn supports(caps: &[String], cap: &str) -> bool {
    caps.iter().any(|value| value == cap)
}
fn editable(setting: &Setting, scope: &Scope) -> bool {
    setting.editable()
        && !matches!(
            setting.value_type(),
            "absolute-path" | "regular-file" | "executable" | "unknown"
        )
        && setting
            .scopes()
            .iter()
            .any(|s| *s == if scope.yard.is_some() { "yard" } else { "host" })
}
fn setting_fact(setting: &Setting) -> String {
    format!("{} · {} · {}\nEffective: {}\nDefault: {}\nApplication: {} · Owner: {}\nAvailable scopes: {}\nOptional: {} · Range: {}…{} · Choices: {}\n{}", setting.name(), setting.kind(), setting.value_type(), if setting.value_available() { setting.value().unwrap_or("") } else { "Unavailable" }, setting.default().unwrap_or("Unavailable"), setting.application(), setting.owner(), setting.scopes().join(", "), setting.optional(), setting.minimum(), setting.maximum(), setting.choices().join(", "), provenance(setting.provenance()))
}
fn profile_fact(profile: &Profile) -> String {
    let convergence = match profile.convergence() {
        "current" => "Applied",
        "changes-required" => "Changes required",
        "not-applicable" => "N/A",
        _ => "Unknown",
    };
    format!(
        "Requested: {} · Effective: {}\nReason: {} · Source: {}\nObserved convergence: {convergence}\nEligibility: {}\n{}\nDescriptor version: {}\nResources: {}",
        profile.requested(), profile.effective(), profile.reason(), profile.source_group(),
        profile.eligibility(),
        profile.diagnostic().unwrap_or(""),
        profile.descriptor_version().unwrap_or("Unavailable"),
        profile.resources().join(", ")
    )
}
fn diagnostics(facts: &[Fact]) -> String {
    facts
        .iter()
        .map(|fact| {
            format!(
                "{}: {}",
                fact.label(),
                if fact.value().is_empty() {
                    "Unavailable"
                } else {
                    fact.value()
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Pages {
    pub fn new(stack: &gtk::Stack) -> Self {
        let profiles = column();
        let settings = column();
        let diagnostics = column();
        let sync = column();
        for (name, widget) in [
            ("Profiles", &profiles),
            ("Sync", &sync),
            ("Diagnostics", &diagnostics),
            ("Settings", &settings),
        ] {
            let scroll = gtk::ScrolledWindow::builder().child(widget).build();
            stack.add_titled(&scroll, Some(name), name);
        }
        let diagnostic_facts = label(&diagnostics, "Unavailable");
        let operation = column();
        let operation_text = gtk::Label::new(None);
        operation_text.set_xalign(0.0);
        operation_text.set_wrap(true);
        operation_text.set_selectable(true);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&operation_text)
            .max_content_height(220)
            .propagate_natural_height(true)
            .build();
        operation.append(&scroll);
        let outcomes = column();
        let outcomes_scroll = gtk::ScrolledWindow::builder()
            .child(&outcomes)
            .max_content_height(220)
            .propagate_natural_height(true)
            .build();
        let row = gtk::Box::new(Orientation::Horizontal, 12);
        let execute = gtk::Button::with_mnemonic("_Execute reviewed plan");
        let discard = gtk::Button::with_mnemonic("_Discard plan");
        let cancel = gtk::Button::with_mnemonic("Cancel _operation");
        row.append(&execute);
        row.append(&discard);
        row.append(&cancel);
        operation.append(&row);
        operation.append(&outcomes_scroll);
        operation.set_visible(false);
        let actions = gtk::Box::new(Orientation::Horizontal, 8);
        let action_target = Rc::new(RefCell::new(None::<(Scope, Callback)>));
        let action_buttons = [
            ("_Shell", None, "shell", false),
            ("_Copy shell command", None, "shell", true),
            ("_Start", Some(true), "start", false),
            ("S_top", Some(true), "stop", false),
            ("_Reconcile", Some(true), "init", false),
            ("_Resources (htop)", Some(false), "resources", false),
        ]
        .into_iter()
        .map(|(title, yard, name, copy)| {
            let plans = yard == Some(true);
            let button = gtk::Button::with_mnemonic(title);
            let target = action_target.clone();
            button.connect_clicked(move |_| {
                let Some((scope, callback)) = target.borrow().clone() else {
                    return;
                };
                callback(if plans {
                    plan(&scope, name, &[])
                } else {
                    Action::Session(None, name.into(), copy)
                });
            });
            actions.append(&button);
            ActionButton {
                button,
                yard,
                plans,
            }
        })
        .collect();
        Self {
            actions,
            creation: column(),
            profiles,
            settings,
            sync,
            operation,
            operation_text,
            operation_scroll: scroll,
            outcomes,
            outcomes_scroll,
            action_buttons,
            action_target,
            execute,
            discard,
            cancel,
            forms: RefCell::new(Forms::default()),
            updating: Rc::new(Cell::new(false)),
            diagnostic_facts,
        }
    }
    fn context(&self, generation: u64, scope: &Scope) {
        let mut forms = self.forms.borrow_mut();
        if forms.lifetime.change(generation, scope) {
            // Deliberate navigation alone replaces form widgets. Same-scope
            // refresh never detaches an editor or writes its text buffer.
            clear(&self.profiles);
            clear(&self.settings);
            clear(&self.sync);
            clear(&self.creation);
            let lifetime = std::mem::take(&mut forms.lifetime);
            *forms = Forms {
                lifetime,
                ..Forms::default()
            };
        }
        self.creation.set_visible(scope.yard.is_none());
    }
    fn visibility(&self, stack: &gtk::Stack, scope: &Scope, caps: Option<&[String]>) {
        let available = |cap| caps.is_none_or(|caps| supports(caps, cap));
        for (name, visible) in [
            (
                "Profiles",
                scope.yard.is_some() && available("profile-list-v1"),
            ),
            (
                "Sync",
                scope.yard.is_none() && available("host-sync-status-v1"),
            ),
            ("Settings", available("settings-list-v1")),
        ] {
            stack
                .page(&stack.child_by_name(name).unwrap())
                .set_visible(visible);
        }
    }
    pub fn unavailable(
        &self,
        stack: &gtk::Stack,
        generation: u64,
        scope: &Scope,
        message: &str,
        mutable: bool,
    ) {
        self.context(generation, scope);
        self.visibility(stack, scope, None);
        self.diagnostic_facts.set_text(message);
        let forms = self.forms.borrow();
        if let Some(selection) = &forms.selection {
            selection
                .set_text("Effective profile selection: Unavailable. Draft selection retained.");
        }
        for (name, row) in &forms.settings {
            row.fact
                .set_text(&format!("{name} · Unavailable. Draft retained."));
            row.editor.set_sensitive(mutable);
            row.set.set_sensitive(false);
            row.unset.set_sensitive(false);
        }
        for row in forms.profiles.values() {
            row.fact.set_text("Observed convergence: Unavailable");
            row.check.set_sensitive(mutable);
            row.provision.set_sensitive(false);
        }
        if let Some(button) = &forms.apply_profiles {
            button.set_sensitive(false);
        }
        if let Some(creation) = &forms.creation {
            creation.entry.set_sensitive(mutable);
            creation.admitted.set(false);
            creation.create.set_sensitive(false);
        }
        if let Some(sync) = &forms.synchronization {
            sync.fact.set_text("Configuration Git · Unavailable");
            sync.git.set_text("Cached Git status · Unavailable");
            sync.credentials
                .set_text("Credentials · REDACTED · Unavailable");
            sync.repository.set_sensitive(mutable);
            for button in &sync.actions {
                button.set_sensitive(false);
            }
        }
    }
    pub fn render_actions(
        &self,
        scope: &Scope,
        caps: &[String],
        enabled: bool,
        mutable: bool,
        callback: &Callback,
    ) {
        let plans = enabled
            && mutable
            && supports(caps, "operation-exact-plan-v1")
            && supports(caps, "operation-steps-v1");
        let sessions = enabled && supports(caps, "session-prepare-v1");
        *self.action_target.borrow_mut() = Some((scope.clone(), callback.clone()));
        for action in &self.action_buttons {
            action
                .button
                .set_visible(action.yard.is_none_or(|yard| yard == scope.yard.is_some()));
            action
                .button
                .set_sensitive(if action.plans { plans } else { sessions });
        }
    }
    /// Without a known owner there is nothing to act on.
    pub fn hide_actions(&self) {
        self.action_target.borrow_mut().take();
        for action in &self.action_buttons {
            action.button.set_visible(false);
        }
    }
    pub fn set_operation_text(&self, text: &str) {
        crate::rows::set_text(&self.operation_text, text);
        self.operation_scroll.set_visible(!text.is_empty());
    }
    pub fn render(
        &self,
        stack: &gtk::Stack,
        context: PageContext<'_>,
        details: &Details,
        enabled: bool,
        mutable: bool,
        callback: Callback,
    ) {
        let PageContext {
            generation,
            scope,
            key,
            state,
        } = context;
        self.context(generation, scope);
        self.visibility(stack, scope, Some(details.capabilities()));
        let caps = details.capabilities();
        let plans = enabled
            && mutable
            && supports(caps, "operation-exact-plan-v1")
            && supports(caps, "operation-steps-v1");
        self.render_actions(scope, caps, enabled, mutable, &callback);
        self.updating.set(true);
        let mut forms = self.forms.borrow_mut();
        match details {
            Details::Yard(details) => {
                let selection = forms
                    .selection
                    .get_or_insert_with(|| label(&self.profiles, ""));
                selection.set_text(&format!(
                    "Requested profile selection: {}\nEffective profile selection: {}\nSelection present: {}{}\n{}",
                    details.selection().requested().join(" "),
                    details.selection().effective().join(" "),
                    details.selection().present(),
                    if details.selection().present() { "" } else { " (absent; editing owner defaults)" },
                    provenance(details.selection().provenance())
                ));
                let current: BTreeSet<_> = details
                    .profiles()
                    .iter()
                    .map(|p| p.name().to_owned())
                    .collect();
                *forms.selected.borrow_mut() = profile_selection(
                    state,
                    key,
                    details.selection().present(),
                    details.selection().requested(),
                    details.selection().effective(),
                );
                forms.profiles.retain(|name, row| {
                    if current.contains(name) || row.check.has_focus() {
                        true
                    } else {
                        self.profiles.remove(&row.root);
                        false
                    }
                });
                for (name, row) in &forms.profiles {
                    if !current.contains(name) {
                        row.fact.set_text("Profile unavailable");
                        row.check.set_sensitive(false);
                        row.provision.set_sensitive(false);
                    }
                }
                for profile in details.profiles() {
                    if !forms.profiles.contains_key(profile.name()) {
                        let root = column();
                        let check = gtk::CheckButton::with_label(profile.name());
                        check.set_active(
                            forms
                                .selected
                                .borrow()
                                .iter()
                                .any(|name| name == profile.name()),
                        );
                        let chosen = forms.selected.clone();
                        let name = profile.name().to_owned();
                        let cb = callback.clone();
                        let updating = self.updating.clone();
                        check.connect_toggled(move |check| {
                            if updating.get() {
                                return;
                            }
                            toggle_profile(&mut chosen.borrow_mut(), &name, check.is_active());
                            cb(Action::Draft(
                                PROFILE_SELECTION.into(),
                                chosen.borrow().join(" "),
                            ));
                        });
                        root.append(&check);
                        let fact = label(&root, "");
                        let provision = button(
                            &root,
                            "Review _provision",
                            &callback,
                            plan(scope, "provision", &[profile.name()]),
                        );
                        self.profiles.append(&root);
                        forms.profiles.insert(
                            profile.name().into(),
                            ProfileRow {
                                root,
                                fact,
                                check,
                                provision,
                            },
                        );
                    }
                    let row = &forms.profiles[profile.name()];
                    row.fact.set_text(&profile_fact(profile));
                    row.check.set_sensitive(mutable && profile.eligible());
                    row.provision.set_visible(profile.provisionable());
                    row.provision
                        .set_sensitive(plans && profile.provisionable() && profile.eligible());
                    if !row.check.has_focus() {
                        row.check.set_active(
                            forms
                                .selected
                                .borrow()
                                .iter()
                                .any(|name| name == profile.name()),
                        );
                    }
                }
                if forms.apply_profiles.is_none() {
                    let apply = gtk::Button::with_mnemonic("Review profile _selection");
                    let cb = callback.clone();
                    let scope = scope.clone();
                    let chosen = forms.selected.clone();
                    apply.connect_clicked(move |_| {
                        cb(plan(
                            &scope,
                            "config",
                            &[
                                "set",
                                "ENVIRONMENT_PROFILES",
                                &chosen
                                    .borrow()
                                    .iter()
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(" "),
                                "--scope",
                                "yard",
                                "--local",
                            ],
                        ))
                    });
                    self.profiles.append(&apply);
                    forms.apply_profiles = Some(apply);
                }
                forms.apply_profiles.as_ref().unwrap().set_sensitive(plans);
                self.settings(
                    &mut forms,
                    &context,
                    details.settings(),
                    plans,
                    mutable,
                    &callback,
                );
                self.diagnostic_facts
                    .set_text(&diagnostics(details.diagnostics()));
            }
            Details::Host(details) => {
                self.settings(
                    &mut forms,
                    &context,
                    details.settings(),
                    plans,
                    mutable,
                    &callback,
                );
                self.diagnostic_facts
                    .set_text(&diagnostics(details.diagnostics()));
                self.create(
                    &mut forms,
                    &context,
                    details.profiles(),
                    plans
                        && supports(caps, "yard-bootstrap-v1")
                        && supports(caps, "profile-list-v1"),
                    mutable,
                    &callback,
                );
                self.synchronize(
                    &mut forms,
                    &context,
                    details.sync(),
                    plans && supports(caps, "host-sync-status-v1"),
                    mutable,
                    &callback,
                );
            }
        }
        self.updating.set(false);
    }
    fn settings(
        &self,
        forms: &mut Forms,
        context: &PageContext<'_>,
        settings: &[Setting],
        plans: bool,
        mutable: bool,
        callback: &Callback,
    ) {
        let scope = context.scope;
        let state = context.state;
        let current: BTreeSet<_> = settings.iter().map(|s| s.name()).collect();
        // A removed focused editor remains a visibly unavailable local draft.
        // Unfocused removed rows can be retired, keeping the cache bounded.
        forms.settings.retain(|name, row| {
            if current.contains(name.as_str()) || row.editor.has_focus() {
                true
            } else {
                self.settings.remove(&row.root);
                false
            }
        });
        for (name, row) in &forms.settings {
            if !current.contains(name.as_str()) {
                row.fact
                    .set_text(&format!("{name} · Unavailable. Draft retained."));
                row.set.set_sensitive(false);
                row.unset.set_sensitive(false);
            }
        }
        for setting in settings {
            if setting.name() == "ENVIRONMENT_PROFILES" {
                continue;
            }
            if !forms.settings.contains_key(setting.name()) {
                let root = column();
                let fact = label(&root, "");
                let editor = gtk::TextView::new();
                editor.set_wrap_mode(gtk::WrapMode::WordChar);
                editor.set_accepts_tab(false);
                editor.set_height_request(72);
                editor.set_top_margin(8);
                editor.set_bottom_margin(8);
                let field = format!("setting:{}", setting.name());
                editor.buffer().set_text(
                    state
                        .value(context.key, &field)
                        .unwrap_or_else(|| setting.value().unwrap_or("")),
                );
                editor.update_property(&[gtk::accessible::Property::Label(&format!(
                    "Draft {}",
                    setting.name()
                ))]);
                let cb = callback.clone();
                editor.buffer().connect_changed(move |buffer| {
                    cb(Action::Draft(
                        field.clone(),
                        buffer
                            .text(&buffer.start_iter(), &buffer.end_iter(), true)
                            .to_string(),
                    ))
                });
                root.append(&editor);
                let actions = gtk::Box::new(Orientation::Horizontal, 8);
                let set = gtk::Button::with_mnemonic("Review _set");
                let text = editor.clone();
                let name = setting.name().to_owned();
                let scope2 = scope.clone();
                let cb = callback.clone();
                let level = if scope.yard.is_some() { "yard" } else { "host" };
                set.connect_clicked(move |_| {
                    let buffer = text.buffer();
                    let value = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
                    cb(plan(
                        &scope2,
                        "config",
                        &["set", &name, &value, "--scope", level, "--local"],
                    ));
                });
                actions.append(&set);
                let unset = button(
                    &actions,
                    "Review _unset",
                    callback,
                    plan(
                        scope,
                        "config",
                        &["unset", setting.name(), "--scope", level, "--local"],
                    ),
                );
                root.append(&actions);
                self.settings.append(&root);
                forms.settings.insert(
                    setting.name().into(),
                    SettingRow {
                        root,
                        fact,
                        editor,
                        set,
                        unset,
                    },
                );
            }
            let row = &forms.settings[setting.name()];
            row.fact.set_text(&setting_fact(setting));
            let can_edit = editable(setting, scope);
            row.editor.set_visible(can_edit);
            row.editor.set_sensitive(mutable);
            row.set.set_visible(can_edit);
            row.unset.set_visible(can_edit);
            row.set.set_sensitive(plans && can_edit);
            row.unset.set_sensitive(plans && can_edit);
        }
    }
    fn create(
        &self,
        forms: &mut Forms,
        context: &PageContext<'_>,
        profiles: &[Profile],
        admitted: bool,
        mutable: bool,
        callback: &Callback,
    ) {
        let scope = context.scope;
        let state = context.state;
        if forms.creation.is_none() {
            label(&self.creation, "Create named yard · choose a reported preset. Review and execute its init plan explicitly.");
            let entry = entry(
                &self.creation,
                "Yard name",
                state.value(context.key, "create:name").unwrap_or(""),
                "create:name",
                callback,
            );
            let options = Rc::new(RefCell::new(Vec::<String>::new()));
            let preset = gtk::DropDown::from_strings(&[]);
            preset.update_property(&[gtk::accessible::Property::Label("Reported yard preset")]);
            self.creation.append(&preset);
            let create = gtk::Button::with_mnemonic("Review _create yard");
            self.creation.append(&create);
            let gate = Rc::new(Cell::new(false));
            let cb = callback.clone();
            let choices = options.clone();
            let updating = self.updating.clone();
            let button = create.clone();
            let gate2 = gate.clone();
            preset.connect_selected_notify(move |preset| {
                if updating.get() {
                    return;
                }
                let choices = choices.borrow();
                button.set_sensitive(
                    gate2.get() && choices.get(preset.selected() as usize).is_some(),
                );
                if let Some(value) = choices.get(preset.selected() as usize) {
                    cb(Action::Draft("create:preset".into(), value.clone()));
                }
            });
            let cb = callback.clone();
            let scope = scope.clone();
            let name = entry.clone();
            let choices = options.clone();
            let dropdown = preset.clone();
            create.connect_clicked(move |_| {
                let yard = name.text().to_string();
                if yard.is_empty() {
                    cb(Action::Error(
                        "Enter a named yard and choose a reported preset.".into(),
                    ));
                    return;
                }
                if let Some(profile) = choices.borrow().get(dropdown.selected() as usize) {
                    cb(plan(
                        &Scope {
                            connection: scope.connection.clone(),
                            yard: Some(yard),
                        },
                        "init",
                        &["--profile", profile],
                    ));
                }
            });
            forms.creation = Some(Creation {
                entry,
                preset,
                options,
                create,
                admitted: gate,
            });
        }
        let creation = forms.creation.as_ref().unwrap();
        creation.entry.set_sensitive(mutable);
        creation.admitted.set(admitted);
        let options: Vec<_> = profiles
            .iter()
            .filter(|p| p.has_yard_preset())
            .map(|p| p.name().to_owned())
            .collect();
        if *creation.options.borrow() != options {
            let previous = creation
                .options
                .borrow()
                .get(creation.preset.selected() as usize)
                .cloned()
                .or_else(|| state.value(context.key, "create:preset").map(str::to_owned));
            let strings: Vec<_> = options.iter().map(String::as_str).collect();
            creation
                .preset
                .set_model(Some(&gtk::StringList::new(&strings)));
            creation.preset.set_selected(
                previous
                    .as_ref()
                    .and_then(|old| options.iter().position(|name| name == old))
                    .map_or(
                        if previous.is_some() || options.is_empty() {
                            gtk::INVALID_LIST_POSITION
                        } else {
                            0
                        },
                        |index| index as u32,
                    ),
            );
            *creation.options.borrow_mut() = options;
        }
        creation.create.set_sensitive(
            admitted
                && creation
                    .options
                    .borrow()
                    .get(creation.preset.selected() as usize)
                    .is_some(),
        );
    }
    fn synchronize(
        &self,
        forms: &mut Forms,
        context: &PageContext<'_>,
        sync: &HostSyncStatus,
        plans: bool,
        mutable: bool,
        callback: &Callback,
    ) {
        let scope = context.scope;
        let state = context.state;
        if forms.synchronization.is_none() {
            let fact = label(&self.sync, "");
            let git = label(&self.sync, "");
            let repository = entry(
                &self.sync,
                "Credential-free Git repository (SSH or HTTPS)",
                state.value(context.key, "sync:repository").unwrap_or(""),
                "sync:repository",
                callback,
            );
            let connect = gtk::Button::with_mnemonic("Review _Connect Git");
            let cb = callback.clone();
            let scope2 = scope.clone();
            let text = repository.clone();
            connect.connect_clicked(move |_| { let url = text.text(); if repository_url(&url) { cb(plan(&scope2, "config", &["sync", "connect", &url])); } else { cb(Action::Error("Use a credential-free SSH or HTTPS repository URL. Authentication is managed by the owner.".into())); } });
            self.sync.append(&connect);
            let pull = button(
                &self.sync,
                "Review _Pull",
                callback,
                plan(scope, "config", &["sync", "pull"]),
            );
            let push = button(
                &self.sync,
                "Review P_ush",
                callback,
                plan(scope, "config", &["sync", "push"]),
            );
            self.sync
                .append(&gtk::Separator::new(Orientation::Horizontal));
            let credentials = label(&self.sync, "");
            let keys = button(
                &self.sync,
                "Review _Sync now",
                callback,
                plan(scope, "keys", &["sync", "--all", "--now"]),
            );
            forms.synchronization = Some(Synchronization {
                fact,
                git,
                credentials,
                repository,
                actions: vec![connect, pull, push, keys],
            });
        }
        let form = forms.synchronization.as_ref().unwrap();
        let manual = sync.automation() == "manual";
        form.repository.set_sensitive(mutable && manual);
        for button in &form.actions {
            button.set_sensitive(plans && manual);
        }
        form.fact.set_text(&format!("Configuration Git\nRegistration: {}\nAutomation: {} · Offline: {}\nHost ID: {}\nPending ID: {} · Recovery required: {}\nGeneration: {}\nApplied commit: {}", sync.registration(), sync.automation(), sync.offline(), sync.host_id(), sync.host_id_pending(), sync.recovery_required(), sync.generation(), sync.applied_commit()));
        if !manual {
            form.fact.set_text(&format!("{}\nSync actions are disabled because the owner reports an unknown automation policy.", form.fact.text()));
        }
        form.git.set_text(&sync.git().map_or_else(|| "Cached Git status · Unavailable".into(), |git| format!("Cached Git status · Available: {}\nRemote: {}\nBranch: {}\nUpstream: {}\nHEAD: {}\nRelation: {} · Worktree: {}\nAhead: {} · Behind: {} · Conflicts: {}\nStaged: {} · Unstaged: {} · Untracked: {}\nLast fetch: {}", git.available(), git.remote(), git.branch(), git.upstream(), git.head(), git.relation(), git.worktree(), git.ahead(), git.behind(), git.conflicts(), git.staged(), git.unstaged(), git.untracked(), git.last_fetch())));
        let credentials = sync.credentials();
        let mut text = format!(
            "Credentials · REDACTED\nState: {} · Records: {} · Conflicts: {}",
            credentials.state(),
            credentials.records(),
            credentials.conflicts()
        );
        for peer in credentials.peers() {
            text.push_str(&format!("\n\n{} · {}\nTrusted: {} · Manual only: {}\nLast attempt: {} · Last success: {}\nFailures: {} · Failed: {} · Next retry: {}", peer.name(), peer.role(), peer.trusted(), peer.manual_only(), peer.last_attempt(), peer.last_success(), peer.consecutive_failures(), peer.failed(), peer.next_retry()));
        }
        form.credentials.set_text(&text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    #[ignore = "requires isolated GTK display; run exact owning test single-threaded"]
    fn unknown_automation_disables_sync_actions_and_explains_why() {
        gtk::init().unwrap();
        let pages = Pages::new(&gtk::Stack::new());
        let mut forms = Forms::default();
        let scope = Scope {
            connection: None,
            yard: None,
        };
        let key = StateKey {
            connection: None,
            host: "owner".into(),
            yard: None,
        };
        let state = AppState::default();
        let context = PageContext {
            generation: 1,
            scope: &scope,
            key: &key,
            state: &state,
        };
        let callback: Callback = Rc::new(|_| {});
        let mut fixture: Value = serde_json::from_str(include_str!(
            "../../contract/yard-rpc/v1/fixtures/host-sync-status.json"
        ))
        .unwrap();
        for (automation, enabled) in [
            ("manual", true),
            ("future-automation", false),
            ("manual", true),
        ] {
            fixture["result"]["automation"] = json!(automation);
            let sync: HostSyncStatus = serde_json::from_value(fixture["result"].clone()).unwrap();
            pages.synchronize(&mut forms, &context, &sync, true, true, &callback);
            let form = forms.synchronization.as_ref().unwrap();
            assert_eq!(form.repository.is_sensitive(), enabled);
            assert_eq!(form.actions.len(), 4);
            for action in &form.actions {
                assert_eq!(
                    action.is_sensitive(),
                    enabled,
                    "{automation}: {:?}",
                    action.label()
                );
            }
            assert_eq!(form.fact.text().contains("Sync actions are disabled because the owner reports an unknown automation policy."), !enabled);
        }
    }

    #[test]
    fn future_profile_values_are_visible_as_unknown() {
        let mut fixture: Value = serde_json::from_str(include_str!(
            "../../contract/yard-rpc/v1/fixtures/profile-list.json"
        ))
        .unwrap();
        let value = &mut fixture["result"]["profiles"][0];
        value["convergence"] = json!("future-convergence");
        value["eligibility"] = json!("future-eligibility");
        value["diagnostic"] = json!("future-diagnostic");
        value["descriptorVersion"] = json!(2);
        let profile: Profile = serde_json::from_value(value.clone()).unwrap();
        let fact = profile_fact(&profile);
        assert!(fact.contains("Observed convergence: Unknown"));
        assert!(fact.contains("Eligibility: unknown\nunknown"));
        assert!(fact.contains("Descriptor version: unknown"));
        assert!(!fact.contains("future-"));
    }

    #[test]
    fn future_setting_types_are_visible_and_read_only() {
        let mut fixture: Value = serde_json::from_str(include_str!(
            "../../contract/yard-rpc/v1/fixtures/settings-list.json"
        ))
        .unwrap();
        let value = &mut fixture["result"]["settings"][0];
        for field in ["kind", "type", "application"] {
            value[field] = json!("future-value");
        }
        let setting: Setting = serde_json::from_value(value.clone()).unwrap();
        let fact = setting_fact(&setting);
        assert!(fact.contains("SSH_PORT · unknown · unknown"));
        assert!(fact.contains("Application: unknown"));
        assert!(!fact.contains("future-"));
        assert!(!editable(
            &setting,
            &Scope {
                connection: None,
                yard: Some("default".into())
            }
        ));
    }
}
