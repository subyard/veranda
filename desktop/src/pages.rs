//! GTK keeps draft widgets alive while authoritative facts and action gates change.
use crate::placeholder::Block;
use crate::window::action::{Action, Callback, Sender};
use crate::window::rows::allow;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::repository::{sync_notes, FormLifetime};
use subyard_veranda::sections::{Gate, Section};
use subyard_veranda::state::{repository_url, AppState, Scope, StateKey};
use subyard_veranda::worker::Details;
use veranda_lib::client::{HostSyncStatus, Profile};
use veranda_lib::functions::{Function, Subyard};

#[derive(Clone, Copy)]
pub struct PageContext<'a> {
    pub generation: u64,
    pub scope: &'a Scope,
    /// Where this scope's drafts are saved.
    pub key: &'a StateKey,
    pub state: &'a AppState,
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
/// Reviewed changes of a rendered page.
struct Changes<'a> {
    gate: &'a Gate,
    /// Drafts can be saved.
    mutable: bool,
    subyard: &'a Subyard,
}
#[derive(Default)]
struct Forms {
    lifetime: FormLifetime,
    creation: Option<Creation>,
    synchronization: Option<Synchronization>,
}
/// Facts and actions end with a failed read; editors keep their drafts.
impl Forms {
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
    pub creation: Block,
    sync: Block,
    forms: RefCell<Forms>,
    updating: Rc<Cell<bool>>,
    sender: Sender,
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
impl Pages {
    /// Adds the sections after the Overview.
    pub fn new(stack: &adw::ViewStack) -> Self {
        let sync = Block::new();
        let scroll = crate::window::clamped(&sync.root);
        let section = Section::Repository;
        let title = section.title();
        stack.add_titled_with_icon(&scroll, Some(title), title, section.icon(true));
        Self {
            creation: Block::new(),
            sync,
            forms: RefCell::new(Forms::default()),
            updating: Rc::new(Cell::new(false)),
            sender: Sender::default(),
        }
    }
    fn context(&self, generation: u64, scope: &Scope) {
        let mut forms = self.forms.borrow_mut();
        if forms.lifetime.change(generation, scope) {
            // Deliberate navigation alone replaces form widgets. Same-scope
            // refresh never detaches an editor or writes its text buffer.
            clear(&self.sync.content);
            clear(&self.creation.content);
            let lifetime = std::mem::take(&mut forms.lifetime);
            *forms = Forms {
                lifetime,
                ..Forms::default()
            };
        }
    }
    /// No details are known. `subyard` is what the host reported, if it was read before.
    pub fn unavailable(
        &self,
        generation: u64,
        scope: &Scope,
        mutable: bool,
        subyard: Option<&Subyard>,
    ) {
        self.context(generation, scope);
        let forms = self.forms.borrow();
        forms.creation_unavailable(mutable);
        forms.synchronization_unavailable(mutable);
        for (section, function) in [
            (&self.sync, Function::Synchronization),
            (&self.creation, Function::YardCreation),
        ] {
            match subyard.map(|subyard| subyard.offers(function)) {
                Some(Err(answer)) => section.unavailable(&answer.text),
                _ => section.available(),
            }
        }
    }
    pub fn render(
        &self,
        context: PageContext<'_>,
        details: &Details,
        gate: &Gate,
        mutable: bool,
        callback: Callback,
    ) {
        let PageContext {
            generation, scope, ..
        } = context;
        self.context(generation, scope);
        // The controls are made once and send what the last answers allow.
        self.sender.set(callback);
        let sender = self.sender.clone();
        let callback: Callback = Rc::new(move |action| sender.send(action));
        let subyard = details.subyard();
        let changes = Changes {
            gate,
            mutable,
            subyard,
        };
        self.updating.set(true);
        let mut forms = self.forms.borrow_mut();
        match details {
            Details::Yard(_) => {}
            Details::Host(details) => {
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
            allow(button, changes.gate, notes.git.is_none());
        }
        allow(&form.keys, changes.gate, notes.credentials.is_none());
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
        let pages = Pages::new(&adw::ViewStack::new());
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
                    gate: &Gate {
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
}
