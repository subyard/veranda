//! GTK keeps draft widgets alive while authoritative facts and action gates change.
use crate::placeholder::Section;
use crate::rows::allow;
use gtk::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use subyard_veranda::presentation::{
    setting_access, sync_notes, FormLifetime, Gate, SettingAccess,
};
use subyard_veranda::profiles::{hidden_choices, is_profile_setting, ProfileForm};
use subyard_veranda::state::{repository_url, AppState, Scope, StateKey};
use subyard_veranda::worker::Details;
use veranda_lib::client::{Fact, HostSyncStatus, Part, Profile, Profiles, Provenance, Setting};
use veranda_lib::functions::{Function, Subyard};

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
    /// The user wrote the text; otherwise it is the owner's value and follows it.
    draft: Rc<Cell<bool>>,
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
    git_actions: [gtk::Button; 3],
    keys: gtk::Button,
}
/// An Overview action. The buttons exist once, so a refresh or another selection
/// keeps their focus and accessible objects.
struct ActionButton {
    button: gtk::Button,
    /// Offered for hosts (false), yards (true) or both.
    yard: Option<bool>,
    plans: bool,
}
/// Reviewed changes of a rendered page.
struct Changes<'a> {
    gate: Gate,
    /// Drafts can be saved.
    mutable: bool,
    subyard: &'a Subyard,
}
#[derive(Default)]
struct Forms {
    lifetime: FormLifetime,
    settings: HashMap<String, SettingRow>,
    profiles: HashMap<String, ProfileRow>,
    selected: Rc<RefCell<ProfileForm>>,
    selection: Option<gtk::Label>,
    apply_profiles: Option<gtk::Button>,
    creation: Option<Creation>,
    synchronization: Option<Synchronization>,
}
/// Facts and actions end with a failed read; editors keep their drafts.
impl Forms {
    fn profiles_unavailable(&self, mutable: bool) {
        if let Some(selection) = &self.selection {
            selection
                .set_text("Effective profile selection: Unavailable. Draft selection retained.");
        }
        for row in self.profiles.values() {
            row.fact.set_text("Observed convergence: Unavailable");
            row.check.set_sensitive(mutable);
            row.provision.set_sensitive(false);
        }
        if let Some(button) = &self.apply_profiles {
            button.set_sensitive(false);
        }
    }
    fn settings_unavailable(&self, mutable: bool) {
        for (name, row) in &self.settings {
            row.fact
                .set_text(&format!("{name} · Unavailable. Draft retained."));
            row.editor.set_sensitive(mutable);
            row.set.set_sensitive(false);
            row.unset.set_sensitive(false);
        }
    }
    fn creation_unavailable(&self, mutable: bool) {
        if let Some(creation) = &self.creation {
            creation.entry.set_sensitive(mutable);
            creation.admitted.set(false);
            creation.create.set_sensitive(false);
        }
    }
    fn synchronization_unavailable(&self, mutable: bool) {
        if let Some(sync) = &self.synchronization {
            sync.fact.set_text("Configuration Git · Unavailable");
            sync.git.set_text("Cached Git status · Unavailable");
            sync.credentials
                .set_text("Credentials · REDACTED · Unavailable");
            sync.repository.set_sensitive(mutable);
            for button in sync.git_actions.iter().chain([&sync.keys]) {
                button.set_sensitive(false);
            }
        }
    }
}

pub struct Pages {
    pub actions: gtk::Box,
    pub creation: Section,
    profiles: Section,
    settings: Section,
    sync: Section,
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
fn buffer_text(buffer: &gtk::TextBuffer) -> String {
    let (start, end) = buffer.bounds();
    buffer.text(&start, &end, true).into()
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
        let profiles = Section::new();
        let settings = Section::new();
        let diagnostics = column();
        let sync = Section::new();
        for (name, widget) in [
            ("Profiles", &profiles.root),
            ("Sync", &sync.root),
            ("Diagnostics", &diagnostics),
            ("Settings", &settings.root),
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
            creation: Section::new(),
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
            clear(&self.profiles.content);
            clear(&self.settings.content);
            clear(&self.sync.content);
            clear(&self.creation.content);
            let lifetime = std::mem::take(&mut forms.lifetime);
            *forms = Forms {
                lifetime,
                ..Forms::default()
            };
        }
        self.creation.root.set_visible(scope.yard.is_none());
    }
    /// A tab depends on what is selected, never on the Subyard of the host.
    fn visibility(&self, stack: &gtk::Stack, scope: &Scope) {
        for (name, visible) in [
            ("Profiles", scope.yard.is_some()),
            ("Sync", scope.yard.is_none()),
        ] {
            stack
                .page(&stack.child_by_name(name).unwrap())
                .set_visible(visible);
        }
    }
    /// No details are known. `subyard` is what the host reported, if it was read before.
    pub fn unavailable(
        &self,
        stack: &gtk::Stack,
        generation: u64,
        scope: &Scope,
        message: &str,
        mutable: bool,
        subyard: Option<&Subyard>,
    ) {
        self.context(generation, scope);
        self.visibility(stack, scope);
        self.diagnostic_facts.set_text(message);
        let forms = self.forms.borrow();
        forms.profiles_unavailable(mutable);
        forms.settings_unavailable(mutable);
        forms.creation_unavailable(mutable);
        forms.synchronization_unavailable(mutable);
        for (section, function) in [
            (&self.profiles, Function::Profiles),
            (&self.settings, Function::Settings),
            (&self.sync, Function::Synchronization),
            (&self.creation, Function::YardCreation),
        ] {
            match subyard.map(|subyard| subyard.offers(function)) {
                Some(Err(answer)) => section.unavailable(&answer.text),
                _ => section.available(),
            }
        }
    }
    pub fn render_actions(
        &self,
        scope: &Scope,
        subyard: &Subyard,
        enabled: bool,
        mutable: bool,
        callback: &Callback,
    ) {
        let changes = Gate::new(subyard, Function::Changes, enabled && mutable);
        let sessions = Gate::new(subyard, Function::Sessions, enabled);
        *self.action_target.borrow_mut() = Some((scope.clone(), callback.clone()));
        for action in &self.action_buttons {
            action
                .button
                .set_visible(action.yard.is_none_or(|yard| yard == scope.yard.is_some()));
            let gate = if action.plans { &changes } else { &sessions };
            allow(&action.button, gate, true);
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
            generation, scope, ..
        } = context;
        self.context(generation, scope);
        self.visibility(stack, scope);
        let subyard = details.subyard();
        let changes = Changes {
            gate: Gate::new(subyard, Function::Changes, enabled && mutable),
            mutable,
            subyard,
        };
        self.render_actions(scope, subyard, enabled, mutable, &callback);
        self.updating.set(true);
        let mut forms = self.forms.borrow_mut();
        match details {
            Details::Yard(details) => {
                let settings = details.settings().value().map(Vec::as_slice);
                match self.profiles.part(details.profiles()) {
                    Some(list) => {
                        self.profiles(&mut forms, &context, list, settings, &changes, &callback);
                    }
                    None => forms.profiles_unavailable(mutable),
                }
                self.settings(
                    &mut forms,
                    &context,
                    details.settings(),
                    &changes,
                    &callback,
                );
                self.diagnostic_facts
                    .set_text(&match details.diagnostics().value() {
                        Ok(facts) => diagnostics(facts),
                        Err(text) => text,
                    });
            }
            Details::Host(details) => {
                self.settings(
                    &mut forms,
                    &context,
                    details.settings(),
                    &changes,
                    &callback,
                );
                self.diagnostic_facts
                    .set_text(&diagnostics(details.diagnostics()));
                let creation = subyard.offers(Function::YardCreation);
                if let Err(answer) = creation {
                    self.creation.unavailable(&answer.text);
                    forms.creation_unavailable(mutable);
                } else if let Some(profiles) = self.creation.part(details.profiles()) {
                    self.create(&mut forms, &context, profiles, &changes, &callback);
                } else {
                    forms.creation_unavailable(mutable);
                }
                match self.sync.part(details.sync()) {
                    Some(sync) => {
                        self.synchronize(&mut forms, &context, sync, &changes, &callback);
                    }
                    None => forms.synchronization_unavailable(mutable),
                }
            }
        }
        self.updating.set(false);
    }
    fn profiles(
        &self,
        forms: &mut Forms,
        context: &PageContext<'_>,
        list: &Profiles,
        settings: Result<&[Setting], String>,
        changes: &Changes<'_>,
        callback: &Callback,
    ) {
        let (scope, state, key) = (context.scope, context.state, context.key);
        let (profiles, reported) = (&list.profiles, &list.selection);
        let selection = forms
            .selection
            .get_or_insert_with(|| label(&self.profiles.content, ""));
        let present = reported.present();
        selection.set_text(&format!(
            "Requested profile selection: {}\nEffective profile selection: {}\nSelection present: {present}{}\n{}",
            reported.requested().join(" "),
            reported.effective().join(" "),
            if present { "" } else { " (absent; editing owner defaults)" },
            provenance(reported.provenance())
        ));
        let current: BTreeSet<_> = profiles.iter().map(|p| p.name().to_owned()).collect();
        let form = ProfileForm::new(
            profiles,
            reported,
            settings,
            changes.subyard.newer(),
            state,
            key,
        );
        let mut text = selection.text().to_string();
        for line in hidden_choices(profiles)
            .iter()
            .map(String::as_str)
            .chain([form.note()])
        {
            text.push('\n');
            text.push_str(line);
        }
        selection.set_text(&text);
        let blocked = form.blocked().is_some();
        *forms.selected.borrow_mut() = form;
        forms.profiles.retain(|name, row| {
            if current.contains(name) || row.check.has_focus() {
                true
            } else {
                self.profiles.content.remove(&row.root);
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
        for profile in profiles {
            if !forms.profiles.contains_key(profile.name()) {
                let root = column();
                let check = gtk::CheckButton::with_label(profile.name());
                check.set_active(forms.selected.borrow().selected(profile.name()));
                let chosen = forms.selected.clone();
                let name = profile.name().to_owned();
                let cb = callback.clone();
                let updating = self.updating.clone();
                check.connect_toggled(move |check| {
                    if updating.get() {
                        return;
                    }
                    let (field, value) = chosen.borrow_mut().toggle(&name, check.is_active());
                    cb(Action::Draft(field, value));
                });
                root.append(&check);
                let fact = label(&root, "");
                let provision = button(
                    &root,
                    "Review _provision",
                    callback,
                    plan(scope, "provision", &[profile.name()]),
                );
                self.profiles.content.append(&root);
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
            row.check
                .set_sensitive(changes.mutable && !blocked && profile.eligible());
            row.provision.set_visible(profile.provisionable());
            let usable = profile.provisionable() && profile.eligible();
            allow(&row.provision, &changes.gate, usable);
            if !row.check.has_focus() {
                row.check
                    .set_active(forms.selected.borrow().selected(profile.name()));
            }
        }
        if forms.apply_profiles.is_none() {
            let apply = gtk::Button::with_mnemonic("Review profile _selection");
            let cb = callback.clone();
            let scope = scope.clone();
            let chosen = forms.selected.clone();
            apply.connect_clicked(move |_| {
                let change = chosen.borrow().change();
                cb(match change {
                    Some(arguments) => Action::Plan(scope.clone(), "config".into(), arguments),
                    None => Action::Error(
                        "The yard already has this profile selection. Nothing to review.".into(),
                    ),
                })
            });
            self.profiles.content.append(&apply);
            forms.apply_profiles = Some(apply);
        }
        allow(
            forms.apply_profiles.as_ref().unwrap(),
            &changes.gate,
            !blocked,
        );
    }
    fn settings(
        &self,
        forms: &mut Forms,
        context: &PageContext<'_>,
        settings: &Part<Vec<Setting>>,
        changes: &Changes<'_>,
        callback: &Callback,
    ) {
        let Some(settings) = self.settings.part(settings) else {
            forms.settings_unavailable(changes.mutable);
            return;
        };
        let scope = context.scope;
        let state = context.state;
        let current: BTreeSet<_> = settings.iter().map(|s| s.name()).collect();
        // A removed focused editor remains a visibly unavailable local draft.
        // Unfocused removed rows can be retired, keeping the cache bounded.
        forms.settings.retain(|name, row| {
            if current.contains(name.as_str()) || row.editor.has_focus() {
                true
            } else {
                self.settings.content.remove(&row.root);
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
            if is_profile_setting(setting.name()) {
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
                let saved = state.value(context.key, &field);
                let draft = Rc::new(Cell::new(saved.is_some()));
                editor.buffer().set_text(saved.unwrap_or_default());
                editor.update_property(&[gtk::accessible::Property::Label(&format!(
                    "Draft {}",
                    setting.name()
                ))]);
                let cb = callback.clone();
                let updating = self.updating.clone();
                let written = draft.clone();
                editor.buffer().connect_changed(move |buffer| {
                    if updating.get() {
                        return;
                    }
                    written.set(true);
                    cb(Action::Draft(field.clone(), buffer_text(buffer)))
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
                    let value = buffer_text(&text.buffer());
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
                self.settings.content.append(&root);
                forms.settings.insert(
                    setting.name().into(),
                    SettingRow {
                        root,
                        fact,
                        editor,
                        draft,
                        set,
                        unset,
                    },
                );
            }
            let row = &forms.settings[setting.name()];
            let SettingAccess { editable, note } = setting_access(setting, scope, changes.subyard);
            let mut fact = setting_fact(setting);
            if let Some(line) = note {
                fact.push('\n');
                fact.push_str(line);
            }
            row.fact.set_text(&fact);
            let value = setting.value().unwrap_or("");
            if !row.draft.get() && buffer_text(&row.editor.buffer()) != value {
                row.editor.buffer().set_text(value);
            }
            row.editor.set_visible(editable);
            row.editor.set_sensitive(changes.mutable);
            for button in [&row.set, &row.unset] {
                button.set_visible(editable);
                allow(button, &changes.gate, editable);
            }
        }
    }
    fn create(
        &self,
        forms: &mut Forms,
        context: &PageContext<'_>,
        profiles: &[Profile],
        changes: &Changes<'_>,
        callback: &Callback,
    ) {
        let scope = context.scope;
        let state = context.state;
        if forms.creation.is_none() {
            label(&self.creation.content, "Create named yard · choose a reported preset. Review and execute its init plan explicitly.");
            let entry = entry(
                &self.creation.content,
                "Yard name",
                state.value(context.key, "create:name").unwrap_or(""),
                "create:name",
                callback,
            );
            let options = Rc::new(RefCell::new(Vec::<String>::new()));
            let preset = gtk::DropDown::from_strings(&[]);
            preset.update_property(&[gtk::accessible::Property::Label("Reported yard preset")]);
            self.creation.content.append(&preset);
            let create = gtk::Button::with_mnemonic("Review _create yard");
            self.creation.content.append(&create);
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
        creation.entry.set_sensitive(changes.mutable);
        creation.admitted.set(changes.gate.open);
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
            changes.gate.open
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
        changes: &Changes<'_>,
        callback: &Callback,
    ) {
        let scope = context.scope;
        let state = context.state;
        if forms.synchronization.is_none() {
            let fact = label(&self.sync.content, "");
            let git = label(&self.sync.content, "");
            let repository = entry(
                &self.sync.content,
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
            self.sync.content.append(&connect);
            let pull = button(
                &self.sync.content,
                "Review _Pull",
                callback,
                plan(scope, "config", &["sync", "pull"]),
            );
            let push = button(
                &self.sync.content,
                "Review P_ush",
                callback,
                plan(scope, "config", &["sync", "push"]),
            );
            self.sync
                .content
                .append(&gtk::Separator::new(Orientation::Horizontal));
            let credentials = label(&self.sync.content, "");
            let keys = button(
                &self.sync.content,
                "Review _Sync now",
                callback,
                plan(scope, "keys", &["sync", "--all", "--now"]),
            );
            forms.synchronization = Some(Synchronization {
                fact,
                git,
                credentials,
                repository,
                git_actions: [connect, pull, push],
                keys,
            });
        }
        let form = forms.synchronization.as_ref().unwrap();
        let notes = sync_notes(sync, changes.subyard);
        form.repository
            .set_sensitive(changes.mutable && notes.git.is_none());
        for button in &form.git_actions {
            allow(button, &changes.gate, notes.git.is_none());
        }
        allow(&form.keys, &changes.gate, notes.credentials.is_none());
        form.fact.set_text(&format!("Configuration Git\nRegistration: {}\nAutomation: {} · Offline: {}\nHost ID: {}\nPending ID: {} · Recovery required: {}\nGeneration: {}\nApplied commit: {}", sync.registration(), sync.automation(), sync.offline(), sync.host_id(), sync.host_id_pending(), sync.recovery_required(), sync.generation(), sync.applied_commit()));
        if let Some(note) = notes.git {
            form.fact.set_text(&format!("{}\n{note}", form.fact.text()));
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
        if let Some(note) = notes.credentials {
            text.push_str(&format!("\n\n{note}"));
        }
        form.credentials.set_text(&text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use veranda_lib::vocabulary::CONTRACT_REVISION;

    #[test]
    #[ignore = "requires isolated GTK display; run exact owning test single-threaded"]
    fn an_unknown_synchronization_state_disables_what_depends_on_it_and_explains_why() {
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
        let update = "Update Veranda to change this.";
        let known = fixture["result"].clone();
        for (place, git, credentials) in [
            ("", None, None),
            ("/automation", Some("policy"), Some("policy")),
            ("/registration", Some("registration"), None),
            ("/credentials/state", None, Some("credential state")),
        ] {
            for revision in [CONTRACT_REVISION, CONTRACT_REVISION + 1] {
                fixture["result"] = known.clone();
                if !place.is_empty() {
                    *fixture["result"].pointer_mut(place).unwrap() = json!("future");
                }
                let subyard = Subyard::new("test", revision, vec![]);
                let changes = Changes {
                    gate: Gate {
                        open: true,
                        reason: None,
                    },
                    mutable: true,
                    subyard: &subyard,
                };
                let sync: HostSyncStatus =
                    serde_json::from_value(fixture["result"].clone()).unwrap();
                pages.synchronize(&mut forms, &context, &sync, &changes, &callback);
                let form = forms.synchronization.as_ref().unwrap();
                assert_eq!(form.repository.is_sensitive(), git.is_none(), "{place}");
                for action in &form.git_actions {
                    assert_eq!(action.is_sensitive(), git.is_none(), "{place}");
                }
                assert_eq!(form.keys.is_sensitive(), credentials.is_none(), "{place}");
                for (label, reason) in [(&form.fact, git), (&form.credentials, credentials)] {
                    let text = label.text();
                    let newer = subyard.newer();
                    assert_eq!(text.contains(update), newer && reason.is_some(), "{text}");
                    let own = text.contains("because the owner reports an unknown");
                    assert_eq!(own, !newer && reason.is_some(), "{text}");
                    if let Some(reason) = reason.filter(|_| !newer) {
                        assert!(text.contains(reason), "{text}");
                    }
                }
            }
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
    fn future_setting_types_are_visible_as_unknown() {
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
    }
}
