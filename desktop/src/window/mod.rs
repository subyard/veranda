//! The window: its frame, what it shows and how it follows the worker.
pub mod action;
mod add_project;
mod app_rows;
mod apps;
mod bottom;
mod connect;
mod create;
mod environments;
mod failure_page;
mod fleet_page;
mod keys;
mod menu;
mod navigator;
mod network;
mod note;
mod operation_bar;
mod operations;
mod overview;
pub mod password;
mod popup;
mod repository;
pub mod rows;
mod search;
mod secret;
mod settings;
mod shared_page;
mod sharing;
mod update;
use action::{Action, Callback};
use add_project::AddProjectDialog;
use adw::prelude::*;
use adw::{Application, ApplicationWindow};
use connect::ConnectPage;
use create::CreateDialog;
use environments::EnvironmentsPage;
use failure_page::FailurePage;
use fleet_page::FleetPage;
use gtk::Orientation;
use gtk::{gio, glib};
use keys::KeysPage;
use navigator::{Navigator, Target};
use network::NetworkPage;
use operation_bar::{DetailsDialog, OperationBar, OutcomeRow, PlanDialog};
pub use overview::clamped;
use overview::Overview;
use password::PasswordDialog;
use popup::Popup;
use repository::{Look, RepositoryPage};
use rows::{find, icon_button, reveal, set_name, set_row, set_text, set_tooltip};
use search::SearchDialog;
use secret::{AddSecretDialog, ConnectDialog};
use settings::{Object, SettingsPage};
use shared_page::SharedPage;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;
use subyard_veranda::checks::Known;
use subyard_veranda::connection::{forms, missing, shown, Connection};
use subyard_veranda::failure as failures;
use subyard_veranda::fleet;
use subyard_veranda::follow_ups::Marks;
use subyard_veranda::model::{Basis, Model, ReadAction, Standing};
use subyard_veranda::navigator::{self as navigation, Folded, NavKey};
use subyard_veranda::operation::{Button, Operation, Phase as OperationPhase, BUSY_EXECUTE};
use subyard_veranda::password::Queue;
use subyard_veranda::probe::Probe;
use subyard_veranda::profiles::ProfileForm;
use subyard_veranda::remote::{Flow, Phase};
use subyard_veranda::repository::{shared, Shared, ADDRESS};
use subyard_veranda::search::{self as places, Hit, Place as Found};
use subyard_veranda::secret::GITHUB;
use subyard_veranda::sections::{Gates, Moment, Section};
use subyard_veranda::shared::{offered, page::View as SharedView, End, SharedHosts};
use subyard_veranda::state::{
    AppState, Appearance, OperationNote, Scope, StateKey, CREATE_NAME, CREATE_PRESET,
};
use subyard_veranda::status::{failure, yard_state, YardState};
use subyard_veranda::task::{Place, Task};
use subyard_veranda::wording::{self, names};
use subyard_veranda::worker::{Details, OwnerCommand, Planning, Remainder, Update, Worker};
use veranda_lib::actions::{Action as Planned, Extent};
use veranda_lib::client::{product_version, Part, Profiles, Setting, SlowParts};
use veranda_lib::functions::{Function, Subyard};
use veranda_lib::history::History;
use veranda_lib::local_fleet::{LocalProject, LocalYard, NativeError, YardKey};
use veranda_lib::profile_setup::{Form, Progress};
use veranda_lib::protocol::ReadinessFreshness;
use veranda_lib::shared::state::HostKey;
use veranda_lib::words::visible;

/// What is on the screen: the selected object, or a page about all hosts in front of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Front {
    Object,
    Everything,
    Shared,
}

/// The steps of each environment that needs a connection.
type Steps = Vec<(String, Progress)>;

struct Window {
    updates: update::Updates,
    probe: Probe,
    settings: Rc<SettingsPage>,
    environments: EnvironmentsPage,
    apps: Rc<apps::Apps>,
    repository: RepositoryPage,
    keys: KeysPage,
    network: NetworkPage,
    weak: RefCell<Weak<Window>>,
    /// The last answers for a page, with what they stand on. Only `known` reads them.
    details: RefCell<Option<Answer<Details>>>,
    state: RefCell<AppState>,
    state_writable: Cell<bool>,
    state_revision: Cell<u64>,
    /// The slow parts of a page, which arrive after its details.
    slow: RefCell<Option<(Basis, SlowParts)>>,
    /// The last look at the Git server, and the one that is on its way.
    looked: RefCell<Option<(Basis, Part<History>)>>,
    asking: RefCell<Option<(Basis, ())>>,
    operation: RefCell<Option<Operation>>,
    /// Ends the planning of the operation, and the stream that it runs on.
    planning: RefCell<Option<Arc<Planning>>>,
    /// Who waits for the administrator password, and the dialog for the first of them.
    questions: RefCell<Queue>,
    password: PasswordDialog,
    /// How often the checks of a yard are still asked for after a change, until they are about it.
    recheck: Cell<u8>,
    bar: OperationBar,
    plan: PlanDialog,
    about_operation: DetailsDialog,
    /// The details show an operation that runs.
    watching: Cell<bool>,
    /// Says that nothing can be saved.
    storage: adw::Banner,
    next_request: Cell<u64>,
    window: ApplicationWindow,
    toasts: adw::ToastOverlay,
    /// The message on the screen; another one replaces it.
    toast: RefCell<Option<adw::Toast>>,
    split: adw::NavigationSplitView,
    navigator: Navigator,
    folded: RefCell<Folded>,
    content: adw::NavigationPage,
    title: adw::WindowTitle,
    refresh: gtk::Button,
    more: gtk::MenuButton,
    /// What the menu of the selection was made for.
    menu: RefCell<Option<Menu>>,
    actions: gio::SimpleActionGroup,
    add_remote: gtk::Button,
    /// The switchers of the sections. A breakpoint shows one of them.
    tabs: [gtk::Widget; 2],
    /// The same for "Shared settings".
    shared_tabs: [gtk::Widget; 2],
    banner: adw::Banner,
    /// Why the host or the details of the selection could not be read.
    cause: gtk::Label,
    /// In place of every section of a host that cannot be used and of a yard that is gone.
    failure: FailurePage,
    /// "Hosts and yards", and "Shared settings" with the hosts as it knows them.
    fleet: FleetPage,
    shared_page: SharedPage,
    shared: RefCell<SharedHosts>,
    shared_drawing: Cell<sharing::Drawing>,
    front: Cell<Front>,
    /// A setting that is shown as soon as its host is read, and the selection it was asked for in.
    wanted_setting: RefCell<Option<(u64, String)>>,
    /// Another dialog than the review was opened since the last "Review again".
    interrupted: Cell<bool>,
    finder: Rc<SearchDialog>,
    search: gtk::Button,
    /// The choice of colours in the main menu.
    appearance: RefCell<Option<gio::SimpleAction>>,
    details_shown: RefCell<Option<gio::SimpleAction>>,
    stack: adw::ViewStack,
    overview: Overview,
    creation: Rc<CreateDialog>,
    adding: Rc<AddProjectDialog>,
    secrets: Rc<AddSecretDialog>,
    connecting: Rc<ConnectDialog>,
    /// What the steps of the connections of a yard were read for, and the answer.
    connections_asked: RefCell<Option<Basis>>,
    connections: RefCell<Option<(Basis, Steps)>>,
    connect: ConnectPage,
    workspace_content: gtk::Box,
    flow: RefCell<Option<Flow>>,
    next_flow: Cell<u64>,
    /// The controls that last had the focus in the navigator and in the content.
    used: [glib::WeakRef<gtk::Widget>; 2],
    /// The control that lost focus because a refresh disabled it.
    /// What opened the page for a server, and whether the list was before it in a narrow window.
    connect_from: (glib::WeakRef<gtk::Widget>, Cell<bool>),
    lost_focus: glib::WeakRef<gtk::Widget>,
    /// What had focus when the user requested a plan.
    plan_focus: glib::WeakRef<gtk::Widget>,
    /// The dialog that the plan was requested from. It closes for the plan.
    plan_from: glib::WeakRef<gtk::Widget>,
    close_question: RefCell<Option<Popup<adw::AlertDialog>>>,
    /// A connection removal is being reviewed or carried out.
    removing: Cell<bool>,
    model: RefCell<Model>,
    worker: RefCell<Worker>,
    rendering: Cell<bool>,
    closing: Cell<bool>,
    closed: Cell<bool>,
}

/// What a question about the open object brought, or why it failed. Both stand on the same.
type Answer<T> = (Basis, Result<T, NativeError>);

/// What decides the menu of the selection.
#[derive(PartialEq)]
struct Menu {
    yard: bool,
    remote: bool,
    /// The side to update, where the host does not offer what the entries need.
    changes: Option<String>,
    sessions: Option<String>,
    details: bool,
    /// The entries for a yard that is there, and for one with something to clean up.
    exists: bool,
    clean: bool,
    /// Why a host that takes other changes cannot be updated or cannot finish an update.
    update: Option<String>,
    finish: Option<String>,
}
impl Menu {
    fn model(&self) -> gio::Menu {
        let section = |entries: &[(&str, &str)]| {
            let section = gio::Menu::new();
            for (title, action) in entries {
                section.append(Some(title), Some(&format!("object.{action}")));
            }
            section
        };
        let menu = gio::Menu::new();
        let advanced = gio::Menu::new();
        let sessions = if self.yard {
            menu.append_section(
                self.changes.as_deref(),
                &section(&[("_Apply settings…", "apply")]),
            );
            if self.clean {
                menu.append_section(None, &section(&[("_Clean up…", "clean")]));
            }
            if self.exists {
                menu.append_section(None, &section(&[("_Remove yard…", "remove-yard")]));
            }
            section(&[("Open a _terminal…", "terminal")])
        } else {
            for (reason, title, action) in [
                (&self.update, "_Update Subyard…", "update"),
                (&self.finish, "_Finish update…", "finish"),
            ] {
                menu.append_section(reason.as_deref(), &section(&[(title, action)]));
            }
            if self.remote {
                menu.append_section(
                    None,
                    &section(&[
                        ("Review server _key…", "review-key"),
                        ("_Remove server…", "remove"),
                    ]),
                );
            }
            section(&[
                ("Open a _terminal on this host", "terminal"),
                ("Open the system _monitor", "monitor"),
            ])
        };
        if self.details {
            sessions.append(Some("_Copy shell command"), Some("object.copy"));
        }
        advanced.append_section(self.sessions.as_deref(), &sessions);
        let more = gio::Menu::new();
        more.append_submenu(Some("A_dvanced"), &advanced);
        menu.append_section(None, &more);
        menu
    }
}

/// A host can tell of a change before the checks of a yard are repeated there.
const RECHECKS: u8 = 3;
const RECHECK_AFTER: Duration = Duration::from_secs(10);

/// What a stored answer says about the open object, and whether it is about now.
fn known<'a, T>(model: &Model, stored: &'a Option<(Basis, T)>) -> Option<(bool, &'a T)> {
    let (basis, answer) = stored.as_ref()?;
    match model.standing(basis) {
        Standing::Current => Some((true, answer)),
        Standing::Earlier => Some((false, answer)),
        Standing::Other => None,
    }
}

impl Window {
    fn scope(&self) -> Scope {
        self.model.borrow().scope()
    }

    /// What the user can do on the open host now.
    fn gates(&self, model: &Model) -> Gates {
        let snapshot = model.host().snapshot.as_ref();
        let now = Moment {
            fresh: model.basis().is_some(),
            taken: self.flow.borrow().is_some() || self.closing.get() || self.updates.waiting.get(),
            writable: self.state_writable.get(),
        };
        Gates::new(snapshot.map(|read| &read.subyard), now)
    }

    /// The one question before anything is sent. A press can arrive after its button was disabled,
    /// so the look of a control never answers it. `made_from` is what the control showed.
    fn refusal(&self, made_from: Option<&Basis>, function: Function) -> Option<String> {
        let model = self.model.borrow();
        let gates = self.gates(&model);
        let gate = match function {
            Function::Sessions => gates.sessions,
            Function::SettingsHistory => gates.history,
            Function::ReceiveAndSave => gates.sharing,
            Function::TakeShared => gates.taking,
            _ => gates.changes,
        };
        let current = made_from.is_some_and(|basis| model.standing(basis) == Standing::Current);
        if gate.open && current {
            return None;
        }
        Some(gate.reason.unwrap_or_else(|| {
            if self.flow.borrow().is_some() {
                operations::CONNECTING
            } else if model.basis().is_none() && failure(model.host()).is_some() {
                operations::SILENT
            } else if model.basis().is_some() && !self.state_writable.get() {
                operations::NOT_SAVED
            } else {
                operations::READING
            }
            .into()
        }))
    }

    /// Does what an entry of the menu says, which stands for the open object as it is now.
    fn act(&self, action: Action) {
        let now = self.model.borrow().basis();
        self.action(now.as_ref(), action);
    }

    fn current(&self, generation: u64, scope: &Scope) -> bool {
        !self.closing.get()
            && self.model.borrow().generation == generation
            && self.scope() == *scope
    }

    /// The dialogs that belong to the open object.
    fn dialogs(&self) -> [&Popup; 7] {
        [
            &self.shared_page.removal.dialog,
            &self.adding.dialog,
            &self.secrets.dialog,
            &self.connecting.dialog,
            &self.creation.dialog,
            &self.settings.dialog.dialog,
            &self.repository.dialog.dialog,
        ]
    }
    fn leave_dialogs(&self) {
        for dialog in self.dialogs() {
            dialog.close();
        }
    }

    fn request_details(&self) {
        // Behind "Hosts and yards" nobody sees them; they are read when the object is opened again.
        let basis = self.model.borrow().basis();
        if let Some(basis) = basis.filter(|_| self.front.get() == Front::Object) {
            self.worker.borrow().details(basis);
        }
    }

    /// Asks for the checks of a yard again after an operation, a few times, while the host says
    /// itself that its answer is older than the change.
    fn recheck_later(&self, basis: &Basis, current: bool) {
        let left = if current { 0 } else { self.recheck.get() };
        self.recheck.set(left.saturating_sub(1));
        if left == 0 {
            return;
        }
        let (weak, basis) = (self.weak.borrow().clone(), basis.clone());
        glib::timeout_add_local_once(RECHECK_AFTER, move || {
            if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                if view.model.borrow().standing(&basis) == Standing::Current {
                    view.worker.borrow().slow_parts(basis);
                }
            }
        });
    }

    fn save_state(&self) {
        if !self.state_writable.get() {
            return;
        }
        let revision = self
            .state_revision
            .get()
            .checked_add(1)
            .expect("state revision exhausted");
        self.state_revision.set(revision);
        self.worker
            .borrow()
            .save_state(revision, self.state.borrow().clone());
    }

    /// Brings the drafts in line with fresh details, so that settled ones end. Returns what to
    /// tell the user about it.
    fn settle_drafts(&self, details: &Details) -> Option<&'static str> {
        let (Some(key), true) = (self.model.borrow().state_key(), self.state_writable.get()) else {
            return None;
        };
        let mut settled = details.settings().value().is_ok_and(|settings| {
            let mut state = self.state.borrow_mut();
            subyard_veranda::settings::settle(settings, &self.scope(), &mut state, &key)
        });
        if let Details::Host(details) = details {
            let model = self.model.borrow();
            let read = model.host().snapshot.as_ref();
            let yards = read.map_or(&[][..], |read| &read.owner.yards);
            let mut state = self.state.borrow_mut();
            // The yard is there, or the repository is connected.
            let there = |name: &str| yards.iter().any(|yard| yard.name == name.trim());
            // The field of an open dialog is not emptied under the hands of the user.
            let free = !self.creation.dialog.is_mapped();
            if free && state.value(&key, CREATE_NAME).is_some_and(there) {
                settled |= state.forget(&key, &[CREATE_NAME.into(), CREATE_PRESET.into()]);
            }
            let connected = |sync| {
                !matches!(
                    shared(sync, None),
                    Shared::NotSetUp | Shared::Broken | Shared::Unknown
                )
            };
            if details.sync().value().is_ok_and(connected) {
                settled |= state.forget(&key, &[ADDRESS.into()]);
            }
        }
        if settled {
            self.save_state();
        }
        let Details::Yard(details) = details else {
            return None;
        };
        let list = details.profiles().value().ok()?;
        let mut state = self.state.borrow_mut();
        let form = ProfileForm::new(
            &list.profiles,
            &list.selection,
            details.settings().value().map(Vec::as_slice),
            details.subyard().newer(),
            &state,
            &key,
        );
        let converted = form.convert(&list.selection, &mut state, &key);
        let settled = form.settle(&mut state, &key);
        drop(state);
        if converted.is_some() || settled {
            self.save_state();
        }
        (converted == Some(false)).then_some("There are too many changes that you did not apply to keep the earlier choice of environments. Choose them again.")
    }

    /// What the controls of a page call. `made_from` is what the page shows; None while nothing
    /// can be sent from it.
    fn callback(&self, made_from: Option<Basis>) -> Callback {
        let weak = self.weak.borrow().clone();
        let scope = self.scope();
        let generation = self.model.borrow().generation;
        Rc::new(move |action| {
            // A late press for an object that is not open any more needs no words: the user left it.
            if let Some(view) = weak
                .upgrade()
                .filter(|view| view.current(generation, &scope))
            {
                view.action(made_from.as_ref(), action);
            }
        })
    }

    fn render_details(&self) {
        let focus = self.focus();
        self.render_pages();
        self.render_overview();
        self.render_cause();
        self.keep_focus(focus);
    }

    fn focus(&self) -> Option<gtk::Widget> {
        RootExt::focus(&self.window)
    }

    /// Returns focus to a control that a refresh disabled, once it is enabled again
    /// and unless the user moved focus in the meantime.
    fn keep_focus(&self, before: Option<gtk::Widget>) {
        if self.focus().is_some() {
            self.lost_focus.set(None);
            return;
        }
        if let Some(before) = before {
            if self.plan.open() {
                self.plan.keep_focus();
                return;
            }
            self.lost_focus.set(Some(&before));
        }
        if let Some(widget) = self.lost_focus.upgrade() {
            if !widget.is_mapped() {
                self.lost_focus.set(None);
                self.focus_page(&widget);
            } else if widget.is_sensitive() && widget.grab_focus() {
                self.lost_focus.set(None);
            }
        }
    }

    fn render_pages(&self) {
        let model = self.model.borrow();
        let scope = model.scope();
        let key = model.state_key();
        let state = self.state.borrow();
        let gates = self.gates(&model);
        let details = self.details.borrow();
        let basis = details.as_ref().map(|(basis, _)| basis.clone());
        let (current, answer) = known(&model, &details).unzip();
        let current = current.unwrap_or(false);
        let asked = failure(model.host()).is_none() && !(current && matches!(answer, Some(Err(_))));
        let answer = answer.and_then(|answer| answer.as_ref().ok());
        let callback = self.callback(basis);
        let everywhere = |setting: &Setting| self.for_all(&scope, setting);
        let object = Object {
            generation: model.generation,
            scope: &scope,
            host: &model.host().label,
            key: key.as_ref(),
            state: &state,
            writable: self.state_writable.get(),
            changes: &gates.changes,
            // The details follow the host.
            reading: match model.host().phase {
                subyard_veranda::model::Phase::Idle => asked && model.basis().is_some(),
                _ => true,
            },
            subyard: answer.map(Details::subyard),
            everywhere: offered(&model).then_some(&everywhere),
        };
        let settings = Known {
            part: answer.map(Details::settings),
            current,
            asked,
        };
        self.settings.render(&object, settings, callback.clone());
        self.render_apps(&model, settings.part);
        if scope.yard.is_some() {
            let profiles = Known {
                part: match answer {
                    Some(Details::Yard(details)) => Some(details.profiles()),
                    _ => None,
                },
                current,
                asked,
            };
            let answer = self.apps.answer.borrow();
            let resources = known(&model, &answer)
                .and_then(|(_, reply)| reply.as_ref().ok())
                .filter(|apps| {
                    model.state_key().is_some_and(|key| {
                        apps.host == key.host
                            && apps.connection == key.connection
                            && apps.yard == key.yard
                    })
                })
                .map(|apps| &apps.resources);
            let connections = self.connections(&model, profiles, object.subyard);
            self.environments.render(
                &object,
                profiles,
                (settings.part, &connections),
                resources,
                callback.clone(),
            );
            let github = connections
                .iter()
                .any(|one| one.profile == GITHUB && one.form.is_some() && one.missing);
            self.connecting
                .render(&object, connections, current, callback.clone());
            // It needs the list of projects and not the details.
            let from_list = self.callback(model.basis());
            self.adding
                .render(&object, &gates.adding, model.yard(), github, from_list);
        }
        if scope.yard.is_none() {
            self.render_host_pages(&model, &object, &gates, answer, (current, asked), callback);
        }
    }

    /// The environments of the open yard that need a connection, with what is done of it. That is
    /// read while the page or the dialog that shows it is open: the host has to make a plan for the
    /// answer.
    fn connections(
        &self,
        model: &Model,
        profiles: Known<'_, Profiles>,
        subyard: Option<&Subyard>,
    ) -> Vec<Connection> {
        let list = profiles.part.and_then(|part| part.value().ok());
        let Some((list, subyard)) = list.zip(subyard) else {
            return vec![];
        };
        let forms = forms(subyard, &list.profiles);
        let open = self.front.get() == Front::Object
            && (self.stack.visible_child_name().as_deref() == Some("Environments")
                || self.adding.dialog.parent().is_some());
        let asks: Vec<_> = forms.iter().filter(|(_, form)| form.is_ok()).collect();
        if let Some(basis) = model.basis().filter(|_| open && !asks.is_empty()) {
            if self.connections_asked.borrow().as_ref() != Some(&basis) {
                let profiles = asks.iter().map(|(name, _)| name.clone()).collect();
                *self.connections_asked.borrow_mut() = Some(basis.clone());
                self.worker.borrow().connections(basis, profiles);
            }
        }
        let answers = self.connections.borrow();
        let (current, answers) = known(model, &answers).unzip();
        let connection = |(profile, form): (String, Result<Form, String>)| {
            let found = answers.and_then(|all| all.iter().find(|(name, _)| *name == profile));
            let progress = found.map(|(_, progress)| progress);
            Connection {
                missing: missing(progress, current.unwrap_or(false)),
                shown: shown(&profile, &form, progress),
                current: current.unwrap_or(false),
                profile,
                form: form.ok(),
            }
        };
        forms.into_iter().map(connection).collect()
    }

    /// The pages that only a host has.
    fn render_host_pages(
        &self,
        model: &Model,
        object: &Object<'_>,
        gates: &Gates,
        answer: Option<&Details>,
        (current, asked): (bool, bool),
        callback: Callback,
    ) {
        let answer = match answer {
            Some(Details::Host(details)) => Some(details),
            _ => None,
        };
        let sync = Known {
            part: answer.map(|details| details.sync()),
            current,
            asked,
        };
        let slow = self.slow.borrow();
        let (slow_current, slow) = known(model, &slow).unzip();
        let slow_current = slow_current.unwrap_or(false);
        fn part<T>(part: Option<&Part<T>>, current: bool, asked: bool) -> Known<'_, T> {
            Known {
                part,
                current,
                asked,
            }
        }
        let looked = self.looked.borrow();
        let asking = self.asking.borrow();
        let look = Look {
            answer: known(model, &looked).and_then(|(current, part)| current.then_some(part)),
            asking: known(model, &asking).is_some_and(|(current, _)| current),
            gate: &gates.history,
        };
        let history = slow.and_then(|parts| parts.history.as_ref());
        self.repository.render(
            object,
            sync,
            part(history, slow_current, asked),
            look,
            &gates.taking,
            callback.clone(),
        );
        let host = model.host();
        let destination = host.connection.is_some().then_some(&*host.label);
        let servers = slow.and_then(|parts| parts.known_hosts.as_ref());
        let servers = part(servers, slow_current, asked);
        let ledger = slow.and_then(|parts| parts.credentials.as_ref());
        let ledger = part(ledger, slow_current, asked);
        self.keys.render(
            object,
            destination,
            sync,
            (servers, ledger),
            callback.clone(),
        );
        let adding = self.keys.adding();
        self.secrets.render(object, &adding, callback.clone());
        let network = part(slow.map(|parts| &parts.network), slow_current, asked);
        self.network.render(object, network);
        let presets = part(answer.map(|details| details.profiles()), current, asked);
        let snapshot = host.snapshot.as_ref();
        let yards = snapshot.map_or(&[][..], |read| &read.owner.yards);
        let yards = yards.iter().map(|yard| yard.name.clone()).collect();
        self.creation
            .render(object, &gates.creation, presets, yards, callback);
    }

    /// Whether the open host has something to say about its network.
    fn networked(&self, model: &Model) -> bool {
        let slow = self.slow.borrow();
        let network = known(model, &slow).and_then(|(_, parts)| parts.network.value().ok());
        let snapshot = model.host().snapshot.as_ref();
        let yards = snapshot.map_or(0, |read| read.owner.yards.len());
        subyard_veranda::network::shown(yards, network)
    }

    fn render(&self) {
        self.rendering.set(true);
        let focus = self.focus();
        self.follow_shared();
        self.render_shared();
        let model = self.model.borrow();
        let selection = (
            model.selection.connection_id.clone(),
            model.yard().map(LocalYard::key),
        );
        // The connect page takes the place of the selection.
        if self.flow.borrow().is_none() && self.front.get() == Front::Object {
            self.probe.view_shown(model.generation, &selection);
        }
        self.apps.settle_choices(&model);
        self.render_navigation(&model, &selection);
        self.render_remote_actions(&model);
        self.render_frame(&model);
        self.render_connect(&model);
        drop(model);
        self.render_details();
        self.render_operation();
        self.finder.follow(|query| self.find(query));
        self.keep_focus(focus);
        self.rendering.set(false);
        self.arrive();
    }

    fn render_navigation(&self, model: &Model, selection: &NavKey) {
        let many = navigation::yards(model) > navigation::FILTER_ABOVE;
        self.navigator.filter.set_visible(many);
        let filter = self.navigator.filter.text();
        let rows = navigation::rows(
            model,
            &self.folded.borrow(),
            if many { &filter } else { "" },
            &|key| self.working(key),
            &rows::seen_at,
        );
        let weak = self.weak.borrow().clone();
        let fold: Rc<dyn Fn(Option<String>)> = Rc::new(move |connection| {
            if let Some(view) = weak.upgrade() {
                view.fold(connection, None);
            }
        });
        let target = match self.front.get() {
            Front::Everything => Target::All,
            Front::Shared => Target::Shared,
            Front::Object => Target::Object(selection.clone()),
        };
        // An open page stays when the other hosts are gone.
        let shared = offered(model) || target == Target::Shared;
        let shared = shared.then(|| self.shared_page.attention());
        self.navigator.show(&rows, shared, &target, &fold);
    }

    /// Shows or hides the yards of a host; without a direction, the other of the two.
    fn fold(&self, connection: Option<String>, open: Option<bool>) {
        let Some(now) = self.navigator.foldable(&(connection.clone(), None)) else {
            return;
        };
        if open == Some(now) {
            return;
        }
        if now {
            self.folded.borrow_mut().insert(connection);
        } else {
            self.folded.borrow_mut().remove(&connection);
        }
        self.render();
    }

    /// Titles, sections and what stands above them.
    fn render_frame(&self, model: &Model) {
        let host = model.host();
        let yard = model.yard();
        let failed = failure(host);
        let everything = self.front.get() != Front::Object;
        let (title, subtitle) = match yard {
            _ if self.front.get() == Front::Shared => (names::SHARED, ""),
            _ if everything => (names::ALL, ""),
            Some(yard) => (&*yard.name, &*host.label),
            None => (&*host.label, ""),
        };
        if self.flow.borrow().is_none() {
            self.set_title(title, subtitle);
        }
        let read = host.snapshot.as_ref().filter(|_| !everything);
        let time = read.map(|read| &read.observed_at);
        let read = time.map(|time| {
            format!(
                "{} (F5) · read {}",
                names::REFRESH,
                rows::exact_moment(time)
            )
        });
        let read = read.unwrap_or_else(|| format!("{} (F5)", names::REFRESH));
        set_tooltip(&self.refresh, Some(&read));
        let page = match &model.gone {
            _ if everything => None,
            Some(name) if failed.is_none() => {
                let snapshot = host.snapshot.as_ref();
                let again = snapshot.is_some_and(|read| read.owner.yard(name).is_some());
                Some(failures::gone(&host.label, name, again))
            }
            _ => failures::page(host, yard.is_some()),
        };
        if let Some(page) = &page {
            let seen = host.snapshot.as_ref();
            let seen = seen.map(|read| rows::moment(&read.observed_at));
            let can = (model.basis().is_some(), self.trusts(model));
            self.failure.render(
                page,
                host,
                &failures::support(host, seen, self.advanced()),
                can,
            );
        }
        self.failure.root.set_visible(page.is_some());
        if page.is_some() {
            // What was asked for never comes to the screen.
            self.probe.view_hidden();
        }
        let fleet = self.front.get() == Front::Everything;
        if fleet {
            let filter = self.fleet.filter();
            let page = fleet::page(model, filter, &|key| self.working(key), &rows::seen_at);
            self.fleet.render(&page, self.trusts(model));
        }
        self.fleet.root.set_visible(fleet);
        let sections = page.is_none() && !everything;
        self.stack.set_visible(sections);
        for tabs in &self.tabs {
            tabs.set_visible(sections && self.flow.borrow().is_none());
        }
        // One setting has a way back instead.
        let shared = self.front.get() == Front::Shared
            && !matches!(self.shared_page.view(), SharedView::One(_));
        for tabs in &self.shared_tabs {
            tabs.set_visible(shared && self.flow.borrow().is_none());
        }
        self.more
            .set_visible(!everything && self.flow.borrow().is_none());
        self.search.set_sensitive(self.can_search(model));
        let waiting = yard.is_some_and(|yard| {
            subyard_veranda::status::yard_state(yard, None)
                == subyard_veranda::status::YardState::Waiting
        });
        let banner = match (&page, failed) {
            _ if everything => None,
            (Some(_), _) => None,
            (None, Some(_)) => failures::banner(host),
            (None, None) => waiting.then(|| wording::WAITING.into()),
        };
        if let Some(text) = &banner {
            rows::set_banner(&self.banner, text);
        }
        let again = failed.is_some() && host.phase == subyard_veranda::model::Phase::Idle;
        self.banner.set_button_label(again.then_some("Try again"));
        reveal(&self.banner, banner.is_some());

        let sections = Section::of(yard.is_some(), self.networked(model));
        let chosen = Section::named(&model.selection.tab, sections);
        // The page that is shown stays there until the next one is.
        for section in sections {
            self.section(*section).set_visible(true);
        }
        let overview = Section::Overview.icon(yard.is_some());
        self.section(Section::Overview)
            .set_icon_name(Some(overview));
        self.stack.set_visible_child_name(chosen.title());
        for section in Section::ALL {
            self.section(section)
                .set_visible(sections.contains(&section));
        }
        self.render_menu(model);
    }

    fn set_title(&self, title: &str, subtitle: &str) {
        let (title, subtitle) = (visible(title), visible(subtitle));
        if self.title.title() != *title {
            self.title.set_title(&title);
            self.content.set_title(&title);
        }
        if self.title.subtitle() != *subtitle {
            self.title.set_subtitle(&subtitle);
        }
    }

    fn section(&self, section: Section) -> adw::ViewStackPage {
        let page = self.stack.child_by_name(section.title());
        self.stack.page(&page.expect("every section has a page"))
    }

    /// The dot at a section, and in the tooltip and the accessible description what it stands for.
    /// The name stays the one of the section.
    fn mark(&self, section: Section, needs: &[&str]) {
        self.section(section).set_needs_attention(!needs.is_empty());
        let text = (!needs.is_empty()).then(|| format!("Needs attention\n{}", needs.join("\n")));
        // The switchers have one button for each page of the stack, in its order.
        let place = Section::ALL.iter().position(|other| *other == section);
        for tabs in &self.tabs {
            let switcher = find(tabs, &|part| part.is::<adw::ViewSwitcher>());
            let mut button = switcher.and_then(|switcher| switcher.first_child());
            for _ in 0..place.unwrap_or_default() {
                button = button.and_then(|button| button.next_sibling());
            }
            if let Some(button) = button {
                if set_tooltip(&button, text.as_deref()) {
                    rows::describe(&button, text.as_deref().unwrap_or_default());
                }
            }
        }
    }

    fn render_menu(&self, model: &Model) {
        let host = model.host();
        let reason = |function| {
            let snapshot = host.snapshot.as_ref()?;
            snapshot
                .subyard
                .offers(function)
                .err()
                .map(|answer| answer.text)
        };
        let gates = self.gates(model);
        let missing = |action: Planned| {
            let read = host.snapshot.as_ref()?;
            action
                .offered(&read.subyard)
                .err()
                .map(|answer| answer.text)
        };
        let exists = model
            .yard()
            .is_some_and(|yard| yard_state(yard, None) != YardState::NotCreated);
        let menu = Menu {
            exists,
            clean: exists && self.cleanable(model),
            update: missing(Planned::UPDATE_SUBYARD),
            finish: missing(Planned::FINISH_MIGRATION),
            yard: model.yard().is_some(),
            remote: host.connection.is_some(),
            changes: reason(Function::Changes),
            sessions: reason(Function::Sessions),
            details: self.advanced(),
        };
        let (sessions, changes) = (gates.sessions.open, gates.changes.open);
        self.enable("apply", changes && menu.yard);
        self.enable("clean", changes && menu.clean);
        self.enable("remove-yard", changes && menu.exists);
        self.enable("update", changes && !menu.yard && menu.update.is_none());
        self.enable("finish", changes && !menu.yard && menu.finish.is_none());
        self.enable("terminal", sessions);
        self.enable("copy", sessions);
        self.enable("monitor", sessions && !menu.yard);
        // A host that is refused offers only what belongs to its connection.
        self.more
            .set_sensitive(model.initialized && (menu.remote || host.refused().is_none()));
        if self.menu.borrow().as_ref() != Some(&menu) {
            self.more.set_menu_model(Some(&menu.model()));
            *self.menu.borrow_mut() = Some(menu);
        }
    }

    /// Whether an environment of the open yard can name something to clean up. Subyard says only in
    /// the plan whether it does.
    fn cleanable(&self, model: &Model) -> bool {
        let details = self.details.borrow();
        let known = known(model, &details).and_then(|(_, details)| details.as_ref().ok());
        let Some(Details::Yard(details)) = known else {
            return false;
        };
        details.profiles().value().is_ok_and(|profiles| {
            let mut profiles = profiles.profiles.iter();
            profiles.any(|profile| profile.effective() && profile.provisionable())
        })
    }

    /// Asks for the plan of an entry of the menu.
    fn ask(&self, action: &Planned) {
        let scope = self.scope();
        self.act(Action::of(scope.connection, action, scope.yard));
    }

    fn enable(&self, action: &str, enabled: bool) {
        let action = self.actions.lookup_action(action);
        let action = action.and_downcast::<gio::SimpleAction>();
        action.expect("a known action").set_enabled(enabled);
    }

    fn press_failure(&self, press: failures::Press) {
        use failures::Press::*;
        let host = self.scope().connection;
        match press {
            Again => self.read(true),
            ReviewKey => self.open_remote(true),
            Remove => self.assess_removal(),
            Connect => self.open_remote(false),
            ShowYards => self.choose(host, None),
            Create => {
                self.choose(host, None);
                self.act(Action::Create);
            }
        }
    }

    /// Why the details of the open object could not be read. A failed host says it by itself.
    fn render_cause(&self) {
        let model = self.model.borrow();
        let host = model.host();
        let details = self.details.borrow();
        let cause = match (host.error(), known(&model, &details)) {
            _ if self.front.get() != Front::Object => None,
            (None, Some((true, Err(error)))) => Some(wording::trouble(error, self.advanced())),
            _ => None,
        };
        set_text(&self.cause, cause.as_deref().unwrap_or_default());
        self.cause.set_visible(cause.is_some());
    }

    /// A short message. What the user has to know for longer stands in the page.
    fn notice(&self, text: &str) {
        self.show_toast(text, 5);
    }

    fn advanced(&self) -> bool {
        self.state.borrow().advanced
    }

    fn report(&self, error: &NativeError) {
        self.trouble(&wording::trouble(error, self.advanced()));
    }

    /// A failure stays until the user closes it or something else is said.
    fn trouble(&self, text: &str) {
        self.show_toast(text, 0);
    }

    fn show_toast(&self, text: &str, seconds: u32) {
        let toast = rows::toast(text);
        toast.set_timeout(seconds);
        if let Some(old) = self.toast.replace(Some(toast.clone())) {
            old.dismiss();
        }
        self.toasts.add_toast(toast);
    }

    /// Opens an object that the user chose in the navigator or on a page.
    fn choose(&self, connection: Option<String>, yard: Option<YardKey>) {
        self.apps.reset();
        let finished = |flow: &Flow| flow.phase == Phase::Done;
        if self.flow.borrow().as_ref().is_some_and(finished) {
            self.finish_remote();
        }
        // The row stands for a yard, not for whichever yard has its name now.
        let yard = match yard {
            None => None,
            Some(key) => match self.model.borrow().yard_name(&connection, &key) {
                Some(name) => Some(name),
                None => {
                    self.notice(operations::GONE);
                    return;
                }
            },
        };
        self.front.set(Front::Object);
        self.shared.borrow_mut().leave();
        self.wanted_setting.take();
        if self.shared.borrow().returns() {
            self.end_again();
        }
        let scope = Scope {
            connection: connection.clone(),
            yard: yard.clone(),
        };
        self.probe.selection_started(&scope);
        let needs_read = self.model.borrow_mut().select(connection, yard);
        self.worker
            .borrow()
            .save(self.model.borrow().selection.clone());
        self.leave_dialogs();
        self.recheck.set(0);
        if let Some(old) = self.toast.take() {
            old.dismiss();
        }
        self.render();
        self.overview.root.vadjustment().set_value(0.0);
        let shown = self.scope() == scope
            && self.model.borrow().host().snapshot.is_some()
            && !self.failure.root.is_visible();
        self.probe.selection_finished(&scope, shown);
        if needs_read {
            self.read(true);
        } else {
            self.request_details();
        }
    }

    /// Opens "Hosts and yards". The last object stays selected behind it.
    fn show_everything(&self) {
        if self.front.get() == Front::Everything && self.flow.borrow().is_none() {
            return;
        }
        self.leave_object(Front::Everything);
        self.render();
        self.fleet.root.vadjustment().set_value(0.0);
    }
    /// Puts a page about all hosts before the selected object. The caller renders it.
    fn leave_object(&self, front: Front) {
        self.apps.reset();
        let finished = |flow: &Flow| flow.phase == Phase::Done;
        if self.flow.borrow().as_ref().is_some_and(finished) {
            self.finish_remote();
        }
        if self.front.replace(front) == front {
            return;
        }
        if front != Front::Shared {
            self.shared.borrow_mut().leave();
        }
        self.model.borrow_mut().leave();
        self.probe.view_hidden();
        self.leave_dialogs();
        self.recheck.set(0);
        if let Some(old) = self.toast.take() {
            old.dismiss();
        }
    }

    /// Reads what is on the screen: the open host, or every host.
    fn refresh_shown(&self) {
        self.read(true);
        if self.front.get() != Front::Object {
            if self.front.get() == Front::Shared {
                self.shared.borrow_mut().open();
            }
            let others = self.model.borrow_mut().load_others(|_| true);
            self.worker.borrow().load(others);
            self.render();
        }
    }

    fn can_search(&self, model: &Model) -> bool {
        let flow = self.flow.borrow();
        let busy = flow.as_ref().is_some_and(|flow| flow.phase != Phase::Done);
        model.initialized && !busy && !self.closing.get()
    }

    fn open_search(&self) {
        // Another dialog has a question of its own, and a server that is being connected as well.
        let other = self.window.visible_dialog();
        let other = other.filter(|dialog| !self.finder.is(dialog));
        if self.updates.locked.get() || !self.can_search(&self.model.borrow()) || other.is_some() {
            return;
        }
        self.finder.present(&self.window, self.find(""));
    }

    fn find(&self, query: &str) -> Vec<Hit> {
        let model = self.model.borrow();
        let details = self.details.borrow();
        let known = known(&model, &details).and_then(|(_, details)| details.as_ref().ok());
        let settings = known.and_then(|details| details.settings().value().ok());
        let settings = settings.filter(|_| self.front.get() == Front::Object);
        let sections = Section::of(model.yard().is_some(), self.networked(&model));
        let settings = settings.map(|settings| &settings[..]);
        places::results(
            &model,
            sections,
            settings.unwrap_or_default(),
            query,
            &rows::seen_at,
            self.advanced(),
        )
    }

    fn go(&self, place: Found) {
        match place {
            Found::Object((connection, yard)) => self.choose(connection, yard),
            Found::Section((connection, yard), section) => {
                self.choose(connection, yard);
                self.stack.set_visible_child_name(section.title());
            }
            Found::Setting(name) => {
                let settings = Section::Settings.title();
                self.stack.set_visible_child_name(settings);
                self.act(Action::Setting(name));
                return;
            }
            Found::Connect => return self.open_remote(false),
            Found::All => self.show_everything(),
            Found::Shared => self.show_shared(SharedView::Settings),
        }
        self.split.set_show_content(true);
        self.navigator.focus_selected();
    }

    /// Opens a section of the open object by its place.
    fn section_at(&self, place: usize) {
        if self.front.get() == Front::Shared {
            let view = [SharedView::Settings, SharedView::Hosts]
                .into_iter()
                .nth(place);
            let shown = self.shared_page.root.is_mapped() && self.window.visible_dialog().is_none();
            if let Some(view) = view.filter(|_| shown) {
                self.show_shared(view);
            }
            return;
        }
        let sections = {
            let model = self.model.borrow();
            Section::of(model.yard().is_some(), self.networked(&model))
        };
        let shown = self.stack.is_mapped() && self.window.visible_dialog().is_none();
        if let Some(section) = sections.get(place).filter(|_| shown) {
            self.stack.set_visible_child_name(section.title());
        }
    }

    /// Moves the focus between the navigator and the content, to what was used there last.
    fn switch_pane(&self) {
        let focus = self.focus();
        let in_navigator = focus.is_some_and(|focus| focus.is_ancestor(&self.navigator.root));
        if self.split.is_collapsed() {
            self.split.set_show_content(in_navigator);
        }
        let used = self.used[usize::from(in_navigator)].upgrade();
        let used = used.filter(|widget| widget.is_mapped() && widget.is_sensitive());
        if used.is_some_and(|widget| widget.grab_focus()) {
            return;
        }
        if in_navigator {
            self.focus_content();
        } else {
            self.navigator.focus_selected();
        }
    }

    /// The first control of what is shown: the sections, a failure page or the connect page.
    fn focus_content(&self) {
        let forward = gtk::DirectionType::TabForward;
        if self.connect.root.is_visible() {
            self.connect.root.child_focus(forward);
        } else {
            self.workspace_content.child_focus(forward);
        }
    }

    /// The nearest place to a control that is gone, so that the keyboard stays on the page.
    fn focus_page(&self, gone: &gtk::Widget) {
        let mut near = gone.parent();
        while let Some(widget) = near {
            if widget.is_mapped()
                && widget.is_ancestor(&self.workspace_content)
                && widget.grab_focus()
            {
                return;
            }
            near = widget.parent();
        }
        self.focus_content();
    }

    /// Closing would end a running operation, so the user decides first.
    fn ask_to_close(&self) {
        if self.close_question.borrow().is_some() {
            return;
        }
        let question = adw::AlertDialog::new(
            Some("An operation is still running"),
            Some("Keep the window open to let it finish. Or cancel it: the window closes when the host reports the outcome, which can take a few minutes."),
        );
        question.add_responses(&[
            ("keep", "Keep window open"),
            ("cancel", "Cancel operation and close"),
        ]);
        question.set_response_appearance("cancel", adw::ResponseAppearance::Destructive);
        question.set_close_response("keep");
        let question = Popup::question(question);
        *self.close_question.borrow_mut() = Some(question.clone());
        let weak = self.weak.borrow().clone();
        question.connect_response(None, move |_, answer| {
            let Some(view) = weak.upgrade() else {
                return;
            };
            let asked = view.close_question.take().is_some();
            if asked && answer == "cancel" {
                view.close();
            }
        });
        question.present(&self.window);
    }

    /// The window stays open to show an outcome that arrived during the question.
    fn withdraw_close_question(&self) {
        if self.close_question.borrow().is_none() || self.executing() {
            return;
        }
        let question = self.close_question.take();
        if let Some(question) = question {
            question.close();
        }
    }

    fn close(&self) {
        self.updates.cancel_transfer();
        if self.closing.replace(true) {
            return;
        }
        self.navigator.stop();
        self.leave_dialogs();
        self.leave_password();
        if let Some(planning) = &*self.planning.borrow() {
            planning.cancel();
        }
        self.refresh.set_sensitive(false);
        self.add_remote.set_sensitive(false);
        self.actions
            .list_actions()
            .iter()
            .for_each(|action| self.enable(action, false));
        self.connect.root.set_sensitive(false);
        self.bar.root.set_sensitive(false);
        self.plan.dialog.close();
        self.about_operation.dialog.close();
        self.finder.close();
        self.search.set_sensitive(false);
        if self.flow.borrow().is_some() {
            self.cancel_remote();
        }
        self.trouble(if self.executing() {
            "Cancelling the operation. The window closes when the host reports the outcome…"
        } else {
            "Closing connections…"
        });
        self.worker.borrow_mut().close();
    }

    fn read(&self, explicit: bool) {
        let model = self.model.borrow();
        let admitted = self.worker.borrow().read(
            model.epoch,
            model.selection.connection_id.clone(),
            model.selection.yard_name.clone(),
            explicit,
        );
        if admitted {
            // The details are requested once this read is applied.
            drop(model);
            self.model.borrow_mut().reading();
            self.render();
        }
    }

    /// Everything that an operation left to do goes through here, whoever carried it out.
    fn keep_follow_ups(&self, left: &[Remainder]) {
        for left in left {
            self.state.borrow_mut().keep(left, &Marks::read());
        }
        if !left.is_empty() {
            self.save_state();
            self.render();
        }
    }

    /// A host answered: what only needed a new connection there is done.
    fn answered(&self) {
        let model = self.model.borrow();
        let mut state = self.state.borrow_mut();
        let settled = model.hosts.iter().filter(|host| {
            let began = host.snapshot.as_ref().and_then(|read| read.session_began);
            let key = model.state_key_for(&host.connection, None);
            began
                .zip(key)
                .is_some_and(|(began, key)| state.answered(&key, began))
        });
        let settled = settled.count();
        drop((model, state));
        if settled > 0 {
            self.save_state();
        }
    }

    /// What the window knows after its operation succeeded, before anything is read again.
    fn completed(&self) {
        let (key, name, action) = {
            let operation = self.operation.borrow();
            let Some(operation) = operation.as_ref() else {
                return;
            };
            let action = Planned::of_request(&operation.command, &operation.arguments);
            (operation.key.clone(), operation.scope.yard.clone(), action)
        };
        let Some(action) = action else {
            return;
        };
        if action.adds_project() {
            self.adding.clear();
        }
        if !action.removes_yard() {
            return;
        }
        // The yard is gone because the user wanted that, so its page gives way to the host.
        let open = {
            let model = self.model.borrow();
            let here = model.selection.connection_id == key.connection;
            let shown =
                model.selection.yard_name.is_some() && model.selection.yard_key() == key.yard;
            here && (shown || (name.is_some() && model.gone == name))
        };
        if !open {
            return;
        }
        if self.front.get() != Front::Object || self.flow.borrow().is_some() {
            self.model.borrow_mut().select(key.connection, None);
            let selection = self.model.borrow().selection.clone();
            self.worker.borrow().save(selection);
        } else {
            self.choose(key.connection, None);
        }
    }

    fn events(&self) {
        if !self.model.borrow().initialized {
            return;
        }
        let worker = self.worker.borrow();
        let ended = worker.take_operations(|left| self.keep_follow_ups(&left));
        drop(worker);
        for heard in ended {
            let event = heard.event;
            if let Some(id) = &event.operation_id {
                let changed = self
                    .operation
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(|operation| {
                        operation.terminal(id, &event.state, event.error.as_ref())
                    });
                if changed {
                    let obstacle = self.worker.borrow().password_obstacle();
                    let mut ran = true;
                    if let Some(operation) = self.operation.borrow_mut().as_mut() {
                        if heard.unchanged {
                            operation.nothing_started();
                        }
                        operation.explain(event.error.as_ref(), obstacle);
                        ran = operation.ran();
                        self.apps
                            .ended
                            .replace(Some((operation.key.clone(), std::time::Instant::now())));
                        if ran {
                            operation.follow_ups.clone_from(&event.follow_ups);
                        }
                    }
                    if event.state == "completed" {
                        self.completed();
                    }
                    // Only what was done is looked up, or a value that may have been stored.
                    self.verify();
                    self.state.borrow_mut().outcome(id, &event.state);
                    self.shared_ended(match event.state == "completed" {
                        true => End::Done,
                        false if ran => End::NotDone,
                        false => End::NotStarted,
                    });
                    self.recheck.set(RECHECKS);
                    self.save_state();
                    self.render();
                }
            }
        }
        self.withdraw_close_question();
        if self.settle_operation() {
            self.render_operation();
        }
        let mut changed = false;
        let mut read = false;
        let mut loads = vec![];
        for (connection, available) in self.worker.borrow().take_events() {
            changed = true;
            read |= self.model.borrow_mut().invalidate(&connection, available);
            if self.front.get() == Front::Shared {
                self.shared
                    .borrow_mut()
                    .stirred(&HostKey(connection.clone()));
            }
            let other = self.model.borrow().load_changed(&connection);
            if let Some(load) = other {
                self.probe.event_discarded(&connection);
                loads.push(load);
            }
        }
        if !loads.is_empty() {
            self.worker.borrow().load(loads);
        }
        for (connection, link) in self.worker.borrow().take_links() {
            changed = true;
            self.model.borrow_mut().link(&connection, link);
        }
        if changed {
            self.render();
        }
        if read {
            self.read(false);
        }
    }

    /// Applies one answer of the worker to the model and shows it.
    fn apply(&self, update: Update) {
        match update {
            Update::Initialized {
                connections,
                selection,
                local,
                remote,
                preference_error,
                state,
            } => {
                if self.model.borrow().initialized {
                    return;
                }
                match state {
                    Ok(mut state) => {
                        self.wear(state.appearance);
                        self.detail(state.advanced);
                        let settled = state.settle_follow_ups(&Marks::read());
                        *self.state.borrow_mut() = state;
                        self.state_writable.set(true);
                        if settled {
                            self.save_state();
                        }
                    }
                    Err(error) => {
                        self.report(&error);
                    }
                }
                let mut model = Model::new(connections);
                model.update(&None, *local);
                if let Some((connection, result)) = remote.map(|remote| *remote) {
                    model.update(&connection, result);
                }
                model.initialize(selection.map(|selection| *selection));
                *self.model.borrow_mut() = model;
                self.start_updates();
                self.answered();
                self.events();
                let missing = self.model.borrow_mut().load_missing();
                self.worker.borrow().load(missing);
                self.navigator.list.set_sensitive(true);
                self.stack.set_sensitive(true);
                self.refresh.set_sensitive(true);
                self.render();
                self.request_details();
                if let Some(error) = preference_error {
                    self.report(&error);
                }
            }
            Update::Fleet {
                generation,
                connection,
                request,
                invalidation,
                result,
            } => {
                let success = result.is_ok();
                let current = self
                    .worker
                    .borrow()
                    .read_is_current(&connection, invalidation);
                let action =
                    self.model
                        .borrow_mut()
                        .read_complete(generation, &connection, current, result);
                match action {
                    ReadAction::Applied => {
                        self.answered();
                        self.render();
                        self.probe.read_finished(&connection, request, || {
                            success
                                && self.flow.borrow().is_none()
                                && self
                                    .worker
                                    .borrow()
                                    .read_is_current(&connection, invalidation)
                        });
                        self.request_details();
                    }
                    ReadAction::Retry => self.read(false),
                    ReadAction::Ignored => {}
                }
            }
            Update::Loaded {
                load,
                session,
                current,
                result,
            } => {
                if self
                    .model
                    .borrow_mut()
                    .loaded(&load, (session, current), result)
                {
                    self.answered();
                    self.render();
                }
            }
            Update::Saved { selection, result } => {
                if selection == self.model.borrow().selection {
                    if let Err(error) = result {
                        self.report(&error);
                    }
                }
            }
            Update::Details { basis, result } => {
                if self.model.borrow().standing(&basis) != Standing::Current {
                    return;
                }
                // Not for a page that was left: it would take the place of what is wanted now.
                if result.is_ok() {
                    self.worker.borrow().slow_parts(basis.clone());
                }
                let details = result.as_ref().ok();
                let notice = details.and_then(|details| self.settle_drafts(details));
                *self.details.borrow_mut() = Some((basis, result));
                self.render();
                self.open_wanted_setting();
                if let Some(notice) = notice {
                    self.trouble(notice);
                }
            }
            Update::AppResult(request, answer) => self.app_result(request, *answer),
            Update::Installed(found) => {
                self.apps.detecting.set(false);
                self.apps.installed.set(Some(found));
                self.creation.found(found);
                self.render_pages();
            }
            Update::Apps(basis, serial, answer) => {
                self.apps_answer(basis, serial, *answer);
            }
            Update::Slow { basis, parts } => {
                if self.model.borrow().standing(&basis) != Standing::Current {
                    return;
                }
                let scope = basis.scope();
                if let (Some(yard), Some(part)) = (&scope.yard, &parts.readiness) {
                    if let Ok(answer) = part.value() {
                        let mut model = self.model.borrow_mut();
                        model.readiness(&scope.connection, yard, answer);
                        drop(model);
                        if !self.apps_open() {
                            self.recheck_later(
                                &basis,
                                answer.freshness == ReadinessFreshness::Current,
                            );
                        }
                    }
                }
                *self.slow.borrow_mut() = Some((basis, *parts));
                self.render();
            }
            Update::Looked { basis, history } => {
                // The answer belongs to the host as it was asked for. After a change nobody waits.
                if self.model.borrow().standing(&basis) == Standing::Current {
                    self.asking.take();
                    *self.looked.borrow_mut() = Some((basis, history));
                    self.render();
                }
            }
            Update::StateSaved { revision, result } => {
                self.update_saved(revision, result.is_ok());
                if let Err(error) = result {
                    if !veranda_lib::client::retryable_not_submitted(&error) {
                        self.state_writable.set(false);
                    }
                    self.report(&error);
                    self.render();
                }
            }
            Update::Shared {
                host,
                number,
                result,
            } => self.shared_answered(host, number, result),
            Update::Events => {}
            Update::Closed => unreachable!(),
            Update::Password(event) => self.password_event(event),
            Update::StreamLost(id) => self.stream_lost(&id),
            Update::Connections { basis, answers } => {
                if self.model.borrow().standing(&basis) != Standing::Other {
                    *self.connections.borrow_mut() = Some((basis, answers));
                    self.render();
                }
            }
            Update::Planned { .. }
            | Update::ValueLooked { .. }
            | Update::Verified { .. }
            | Update::Executed { .. }
            | Update::Discarded { .. }
            | Update::OperationCancelled { .. }
            | Update::Launched { .. } => self.operation_update(update),
            Update::Reviewed { .. }
            | Update::Connected { .. }
            | Update::Cancelled { .. }
            | Update::RemovalAssessed { .. }
            | Update::RemovalDeclined
            | Update::Removed { .. } => self.connection_update(update),
        }
    }
}

/// A bar with the sections, shown by a breakpoint where there is room for it.
fn wide_tabs(stack: &adw::ViewStack) -> (gtk::Box, gtk::Box) {
    let switcher = adw::ViewSwitcher::builder()
        .stack(stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .halign(gtk::Align::Center)
        .build();
    let inner = gtk::Box::new(Orientation::Horizontal, 0);
    inner.add_css_class("tabs");
    inner.set_halign(gtk::Align::Center);
    inner.append(&switcher);
    let outer = gtk::Box::new(Orientation::Vertical, 0);
    outer.append(&inner);
    (outer, inner)
}

/// The same at the bottom of a narrow window. libadwaita leaves 10 px at each side, which five names
/// need at 360 px; `style.css` takes the space of the empty ends.
fn narrow_tabs(stack: &adw::ViewStack) -> adw::ViewSwitcherBar {
    let bar = adw::ViewSwitcherBar::builder().stack(stack).build();
    if let Some(switcher) = find(bar.upcast_ref(), &|part| part.is::<adw::ViewSwitcher>()) {
        switcher.set_margin_start(3);
        switcher.set_margin_end(3);
    }
    bar
}

/// Lets a name of several words take two lines where it would be cut. With large text it is cut like
/// the other names, so that none of them is pushed out of the window.
fn wrap_labels(widget: &gtk::Widget) {
    let label = widget.downcast_ref::<gtk::Label>();
    if let Some(label) = label.filter(|label| label.text().contains(' ')) {
        label.set_wrap(true);
        label.set_lines(2);
        label.set_justify(gtk::Justification::Center);
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        wrap_labels(&widget);
        child = widget.next_sibling();
    }
}

pub fn build_ui(app: &Application, root: PathBuf, probe: Probe) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }
    let (worker, replies) = Worker::start(root.clone(), probe.clone());
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Subyard Veranda")
        .default_width(1100)
        .default_height(680)
        .width_request(360)
        .height_request(320)
        .build();
    probe.attach(window.upcast_ref());

    // Navigator.
    let navigator = Navigator::new();
    navigator.list.set_sensitive(false);
    let menu = gtk::MenuButton::builder()
        .icon_name("veranda-menu-symbolic")
        .menu_model(&menu::main_menu(0))
        .primary(true)
        .tooltip_text(names::MENU)
        .build();
    set_name(&menu, names::MENU);
    let search = icon_button("veranda-search-symbolic", names::SEARCH);
    search.set_tooltip_text(Some("Search (Ctrl+K)"));
    search.set_sensitive(false);
    let side_bar = adw::HeaderBar::new();
    side_bar.pack_start(&search);
    side_bar.pack_end(&menu);
    let add_remote = gtk::Button::builder()
        .child(
            &adw::ButtonContent::builder()
                .icon_name("veranda-add-symbolic")
                .label(names::CONNECT)
                .halign(gtk::Align::Start)
                .build(),
        )
        .css_classes(["flat"])
        .margin_start(6)
        .margin_end(6)
        .margin_top(6)
        .margin_bottom(6)
        .sensitive(false)
        .build();
    set_name(&add_remote, names::CONNECT);
    let side = adw::ToolbarView::new();
    side.add_top_bar(&side_bar);
    side.set_content(Some(&navigator.root));
    side.add_bottom_bar(&add_remote);
    side.set_bottom_bar_style(adw::ToolbarStyle::Flat);

    // Content.
    let stack = adw::ViewStack::new();
    // A page that is not open does not widen the one that is, as with large text.
    stack.set_hhomogeneous(false);
    stack.set_sensitive(false);
    stack.set_vexpand(true);
    let overview = Overview::new();
    let first = Section::Overview;
    stack.add_titled_with_icon(
        &overview.root,
        Some(first.title()),
        first.title(),
        first.icon(true),
    );
    let settings = SettingsPage::new();
    let environments = EnvironmentsPage::new();
    let apps = Rc::new(apps::Apps::new());
    let (repository, keys, network) = (RepositoryPage::new(), KeysPage::new(), NetworkPage::new());
    let pages_of: [(_, &gtk::Widget); 6] = [
        (Section::Apps, apps.root.upcast_ref()),
        (Section::Settings, settings.root.upcast_ref()),
        (Section::Environments, environments.root.upcast_ref()),
        (Section::Repository, repository.root.upcast_ref()),
        (Section::Keys, keys.root.upcast_ref()),
        (Section::Network, network.root.upcast_ref()),
    ];
    for (section, page) in pages_of {
        let title = section.title();
        stack.add_titled_with_icon(page, Some(title), title, section.icon(true));
    }
    let title = adw::WindowTitle::new("Veranda", "");
    let refresh = icon_button("veranda-refresh-symbolic", names::REFRESH);
    refresh.set_sensitive(false);
    let more = gtk::MenuButton::builder()
        .icon_name("veranda-more-symbolic")
        .tooltip_text(names::MORE)
        .sensitive(false)
        .build();
    set_name(&more, names::MORE);
    let bar = adw::HeaderBar::builder().title_widget(&title).build();
    bar.pack_end(&more);
    bar.pack_end(&refresh);
    let (tabs, wide) = wide_tabs(&stack);
    let narrow = narrow_tabs(&stack);
    wrap_labels(narrow.upcast_ref());
    let banner = rows::banner();
    let cause = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .margin_start(18)
        .margin_end(18)
        .margin_top(12)
        .visible(false)
        .build();
    let failure = FailurePage::new();
    let fleet = FleetPage::new();
    let shared_page = SharedPage::new();
    let (shared_tabs, shared_wide) = wide_tabs(&shared_page.stack);
    let shared_narrow = narrow_tabs(&shared_page.stack);
    shared_tabs.set_visible(false);
    shared_narrow.set_visible(false);
    let workspace_content = gtk::Box::new(Orientation::Vertical, 0);
    let updates = update::Updates::new(menu, root);
    let storage = rows::banner();
    storage.set_title(operations::NOT_SAVED);
    workspace_content.append(&storage);
    workspace_content.append(&banner);
    workspace_content.append(&cause);
    workspace_content.append(&failure.root);
    workspace_content.append(&fleet.root);
    workspace_content.append(&shared_page.root);
    workspace_content.append(&stack);
    let connect = ConnectPage::new();
    let body = gtk::Box::new(Orientation::Vertical, 0);
    body.append(&workspace_content);
    body.append(&connect.root);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&body));
    let shared = Rc::new(RefCell::new(Weak::<Window>::new()));
    let page = adw::ToolbarView::new();
    // One bar for both: libadwaita makes the header lower beside a second bar, and it would stay
    // so after the tabs are hidden.
    let top = gtk::Box::new(Orientation::Vertical, 0);
    top.append(&bar);
    top.append(&tabs);
    top.append(&shared_tabs);
    page.add_top_bar(&top);
    page.set_content(Some(&toasts));
    let press = |act: fn(&Window, Button)| {
        let view = shared.clone();
        move |button| {
            let view: Option<Rc<Window>> = view.borrow().upgrade();
            if let Some(view) = view {
                act(&view, button);
            }
        }
    };
    let operations = OperationBar::new(
        press(|view, button| match button {
            Button::Details => view.show_unknown(),
            Button::Refresh => view.refresh_unknown(),
            _ => view.press(button),
        }),
        press(Window::press),
    );
    page.add_bottom_bar(&bottom::scrolling(&operations.root));
    page.add_bottom_bar(&bottom::bottom(&narrow));
    page.add_bottom_bar(&bottom::bottom(&shared_narrow));

    let content = adw::NavigationPage::new(&page, "Veranda");
    let split = adw::NavigationSplitView::builder()
        .sidebar(&adw::NavigationPage::new(&side, "Veranda"))
        .content(&content)
        .min_sidebar_width(264.0)
        .max_sidebar_width(264.0)
        .build();
    let frame = gtk::Box::new(Orientation::Vertical, 0);
    let notice = gtk::Box::new(Orientation::Horizontal, 0);
    updates.banner.set_hexpand(true);
    notice.append(&updates.banner);
    notice.add_css_class("update-notice");
    notice.append(&updates.details);
    notice.append(&updates.dismiss);
    frame.append(&notice);
    split.set_vexpand(true);
    frame.append(&split);
    window.set_content(Some(&frame));
    // Two sides beside each other leave no room for three buttons beside the text of the bar.
    for (width, folds) in [(900, false), (720, false), (640, true)] {
        let condition = adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            f64::from(width),
            // Pixels at the usual size of the text; large text folds a wider window.
            adw::LengthUnit::Sp,
        );
        let point = adw::Breakpoint::new(condition);
        for (wide, narrow) in [(&wide, &narrow), (&shared_wide, &shared_narrow)] {
            point.add_setter(wide, "visible", Some(&false.to_value()));
            point.add_setter(narrow, "reveal", Some(&true.to_value()));
        }
        failure.fold(&point);
        fleet.fold_filters(&point);
        environments.fold(&point);
        shared_page.fold(&point);
        if width <= 720 {
            operations.fold(&point);
        }
        if folds {
            point.add_setter(&split, "collapsed", Some(&true.to_value()));
            apps.fold(&point);
            overview.fold(&point);
            repository.fold(&point);
            settings.fold(&point);
            fleet.fold(&point);
        }
        window.add_breakpoint(point);
    }

    let actions = gio::SimpleActionGroup::new();
    window.insert_action_group("object", Some(&actions));
    let view = Rc::new(Window {
        updates,
        probe,
        settings,
        environments,
        apps,
        repository,
        keys,
        network,
        weak: RefCell::new(Weak::new()),
        details: RefCell::new(None),
        state: RefCell::new(AppState::default()),
        state_writable: Cell::new(false),
        state_revision: Cell::new(0),
        slow: RefCell::new(None),
        looked: RefCell::new(None),
        asking: RefCell::new(None),
        operation: RefCell::new(None),
        planning: RefCell::new(None),
        questions: RefCell::default(),
        password: PasswordDialog::new(),
        recheck: Cell::new(0),
        bar: operations,
        plan: PlanDialog::new(),
        about_operation: DetailsDialog::new(),
        watching: Cell::new(false),
        storage,
        next_request: Cell::new(0),
        window: window.clone(),
        toasts,
        toast: RefCell::new(None),
        split,
        navigator,
        folded: RefCell::default(),
        content,
        title,
        refresh,
        more,
        menu: RefCell::new(None),
        actions,
        add_remote,
        tabs: [tabs.upcast(), narrow.upcast()],
        shared_tabs: [shared_tabs.upcast(), shared_narrow.upcast()],
        banner,
        cause,
        failure,
        fleet,
        shared_page,
        shared: RefCell::default(),
        shared_drawing: Cell::default(),
        front: Cell::new(Front::Object),
        wanted_setting: RefCell::new(None),
        interrupted: Cell::default(),
        finder: SearchDialog::new(),
        search,
        appearance: RefCell::new(None),
        details_shown: RefCell::new(None),
        stack,
        overview,
        creation: CreateDialog::new(),
        adding: AddProjectDialog::new(),
        secrets: AddSecretDialog::new(),
        connecting: ConnectDialog::new(),
        connections_asked: RefCell::default(),
        connections: RefCell::default(),
        connect,
        workspace_content,
        flow: RefCell::new(None),
        next_flow: Cell::new(0),
        used: Default::default(),
        connect_from: Default::default(),
        lost_focus: glib::WeakRef::new(),
        plan_focus: glib::WeakRef::new(),
        plan_from: glib::WeakRef::new(),
        close_question: RefCell::new(None),
        removing: Cell::new(false),
        model: RefCell::new(Model::new(vec![])),
        worker: RefCell::new(worker),
        rendering: Cell::new(false),
        closing: Cell::new(false),
        closed: Cell::new(false),
    });
    *view.weak.borrow_mut() = Rc::downgrade(&view);
    *shared.borrow_mut() = Rc::downgrade(&view);
    let weak = Rc::downgrade(&view);
    app.connect_name_lost(move |_| weak.upgrade().is_some_and(|view| view.updates.locked.get()));
    view.connect_signals();
    glib::spawn_future_local(async move {
        let mut started = false;
        while let Ok(update) = replies.recv().await {
            if matches!(update, Update::Closed) {
                if let Some(target) = view.updates.restart.take() {
                    view.restart(target).await;
                    break;
                }
                view.closed.set(true);
                view.window.close();
                break;
            }
            if view.closing.get() {
                continue;
            }
            // A full notification channel can contain command replies. Drain
            // the latest event state on every wake so the final state survives.
            view.events();
            view.apply(update);
            // The arrow keys work at once.
            started = started || view.navigator.focus_selected();
        }
    });
    window.present();
    if crate::asks_for("--gapplication-replace", std::env::args_os().skip(1)) {
        window.add_tick_callback(|_, _| {
            use std::io::Write;
            let _ = writeln!(std::io::stdout(), "started {}", product_version());
            glib::ControlFlow::Break
        });
    }
}

impl Window {
    /// Runs `act` on a click, unless the window closes.
    fn on_click(&self, button: &gtk::Button, act: fn(&Self)) {
        let weak = self.weak.borrow().clone();
        button.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                act(&view);
            }
        });
    }

    fn connect_signals(&self) {
        self.on_click(&self.plan.confirm, Self::execute_operation);
        self.on_click(&self.plan.discard, Self::discard_operation);
        self.on_click(&self.plan.again, Self::replan);
        self.on_click(&self.plan.obstacle.again, Self::read_reviewed);
        let weak = self.weak.borrow().clone();
        self.window.connect_visible_dialog_notify(move |window| {
            if let (Some(view), Some(dialog)) = (weak.upgrade(), window.visible_dialog()) {
                if *view.plan.dialog != dialog {
                    view.interrupted.set(true);
                }
            }
        });
        self.on_click(&self.about_operation.refresh, Self::refresh_unknown);
        let weak = self.weak.borrow().clone();
        self.plan.dialog.connect_closed(move |_| {
            let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) else {
                return;
            };
            view.plan_closed();
            view.asked_from_here();
            let weak = view.weak.borrow().clone();
            glib::idle_add_local_once(move || {
                if let Some(view) = weak.upgrade() {
                    view.arrive();
                }
            });
        });
        let weak = self.weak.borrow().clone();
        let details = [&self.about_operation.dialog];
        for dialog in self.dialogs().into_iter().chain(details) {
            let weak = weak.clone();
            dialog.connect_closed(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.asked_from_here();
                }
            });
        }
        self.on_click(&self.add_remote, |view| view.open_remote(false));
        self.on_click(&self.connect.go_on, Self::assess_remote);
        self.on_click(&self.connect.accept, Self::accept_remote);
        self.on_click(&self.connect.cancel, Self::cancel_remote);
        self.on_click(&self.connect.another, Self::connect_another);
        self.on_click(&self.connect.open, |view| {
            view.finish_remote();
            view.navigator.focus_selected();
        });
        self.on_click(&self.refresh, Self::refresh_shown);
        self.on_click(&self.search, Self::open_search);
        let act = |name: &str, act: fn(&Self)| {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(false);
            let weak = self.weak.borrow().clone();
            action.connect_activate(move |_, _| {
                if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                    act(&view);
                }
            });
            self.actions.add_action(&action);
        };
        act("apply", |view| {
            let scope = view.scope();
            view.act(Action::Plan(scope, "init".into(), vec![]));
        });
        act("clean", |view| view.ask(&Planned::CLEAN_UP));
        act("remove-yard", |view| {
            view.ask(&Planned::remove_yard(Extent::Yard));
        });
        act("update", |view| view.ask(&Planned::UPDATE_SUBYARD));
        act("finish", |view| view.ask(&Planned::FINISH_MIGRATION));
        act("terminal", |view| view.session("shell", false));
        act("copy", |view| view.session("shell", true));
        act("monitor", |view| view.session("resources", false));
        act("review-key", |view| view.open_remote(true));
        act("remove", Self::assess_removal);
        let weak = self.weak.borrow().clone();
        self.banner.connect_button_clicked(move |_| {
            if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                view.read(true);
            }
        });
        let weak = self.weak.borrow().clone();
        let pressed = weak.clone();
        self.failure.connect(
            move |press| {
                if let Some(view) = pressed.upgrade().filter(|view| !view.closing.get()) {
                    view.press_failure(press);
                }
            },
            move |yard| {
                if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                    let connection = view.scope().connection;
                    view.choose(connection, Some(yard));
                }
            },
        );
        let weak = self.weak.borrow().clone();
        self.connect.address.connect_entry_activated(move |_| {
            if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                view.assess_remote();
            }
        });
        self.connect_password();
        self.connect_navigator();
        self.connect_menu();
        let act = |act: fn(&Self)| {
            let weak = self.weak.borrow().clone();
            move || {
                if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                    act(&view);
                }
            }
        };
        let weak = self.weak.borrow().clone();
        self.fleet.connect(
            move |(connection, yard)| {
                if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                    view.choose(connection, yard);
                    view.navigator.focus_selected();
                }
            },
            act(|view| view.open_remote(false)),
            act(|view| {
                if !view.rendering.get() {
                    view.render();
                }
            }),
        );
        let weak = self.weak.borrow().clone();
        self.shared_page.connect(
            move |press| {
                if let Some(view) = weak.upgrade() {
                    view.press_shared(press);
                }
            },
            act(|view| {
                if !view.rendering.get() {
                    view.render();
                }
            }),
        );
        let (finds, goes) = (self.weak.borrow().clone(), self.weak.borrow().clone());
        self.finder.connect(
            move |query| finds.upgrade().map_or(vec![], |view| view.find(query)),
            move |place| {
                if let Some(view) = goes.upgrade().filter(|view| !view.closing.get()) {
                    view.go(place);
                }
            },
        );
        let weak = self.weak.borrow().clone();
        self.stack.connect_visible_child_name_notify(move |stack| {
            let Some(view) = weak.upgrade().filter(|view| {
                !view.rendering.get() && !view.closing.get() && view.model.borrow().initialized
            }) else {
                return;
            };
            if let Some(tab) = stack.visible_child_name() {
                if view.model.borrow_mut().select_tab(tab.to_string()) {
                    view.render_pages();
                    view.worker
                        .borrow()
                        .save(view.model.borrow().selection.clone());
                }
            }
        });
        let weak = self.weak.borrow().clone();
        self.window.connect_focus_widget_notify(move |window| {
            let (Some(view), Some(focus)) = (weak.upgrade(), RootExt::focus(window)) else {
                return;
            };
            if focus.is_ancestor(&view.navigator.root) {
                view.used[0].set(Some(&focus));
            } else if focus.is_ancestor(&view.workspace_content) {
                view.used[1].set(Some(&focus));
            }
        });
        let keys = gtk::ShortcutController::new();
        keys.set_scope(gtk::ShortcutScope::Global);
        for (trigger, act) in [
            ("F5|<Control>r", Self::refresh_by_key as fn(&Self)),
            ("F6", Self::switch_pane),
            ("<Control>k", Self::open_search),
            ("<Alt>1", |view| view.section_at(0)),
            ("<Alt>2", |view| view.section_at(1)),
            ("<Alt>3", |view| view.section_at(2)),
            ("<Alt>4", |view| view.section_at(3)),
            ("<Alt>5", |view| view.section_at(4)),
        ] {
            let weak = self.weak.borrow().clone();
            let action = gtk::CallbackAction::new(move |_, _| {
                if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                    act(&view);
                }
                glib::Propagation::Stop
            });
            keys.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(trigger),
                Some(action),
            ));
        }
        self.window.add_controller(keys);
        let weak = self.weak.borrow().clone();
        self.window.connect_close_request(move |_| {
            let Some(view) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if view.closed.get() {
                return glib::Propagation::Proceed;
            }
            if view.updates.locked.get() {
                return if view.updates.banner.button_label().is_some() {
                    glib::Propagation::Proceed
                } else {
                    glib::Propagation::Stop
                };
            }
            if !view.closing.get() && view.executing() {
                view.ask_to_close();
            } else {
                view.close();
            }
            glib::Propagation::Stop
        });
    }

    /// A terminal, the monitor or the command for them, outside of any project.
    fn session(&self, kind: &str, copy: bool) {
        self.act(Action::Session(None, kind.into(), copy));
    }

    fn refresh_by_key(&self) {
        if self.refresh.is_sensitive() && self.refresh.is_visible() {
            self.refresh_shown();
        }
    }

    fn connect_menu(&self) {
        let global = gio::SimpleActionGroup::new();
        self.connect_updates(&global);
        for (name, open) in [
            ("about", menu::about as fn(&ApplicationWindow)),
            ("shortcuts", menu::shortcuts),
        ] {
            let action = gio::SimpleAction::new(name, None);
            let parent = self.window.downgrade();
            action.connect_activate(move |_, _| {
                if let Some(window) = parent.upgrade() {
                    open(&window);
                }
            });
            global.add_action(&action);
        }
        let system = Appearance::name(None).to_variant();
        let kind = system.type_().to_owned();
        let action = gio::SimpleAction::new_stateful("appearance", Some(&kind), &system);
        let weak = self.weak.borrow().clone();
        action.connect_activate(move |_, choice| {
            let view = weak.upgrade().filter(|view| !view.closing.get());
            let choice = choice.and_then(|choice| choice.str());
            if let (Some(view), Some(choice)) = (view, choice) {
                let choice = Appearance::named(choice);
                view.wear(choice);
                // If nothing can be saved, a banner says so already.
                view.state.borrow_mut().appearance = choice;
                view.save_state();
            }
        });
        global.add_action(&action);
        let details = gio::SimpleAction::new_stateful("advanced", None, &false.to_variant());
        let weak = self.weak.borrow().clone();
        details.connect_activate(move |action, _| {
            if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                let on = action.state().and_then(|state| state.get()) == Some(false);
                view.detail(on);
                // If nothing can be saved, a banner says so already.
                view.state.borrow_mut().advanced = on;
                view.save_state();
                view.render();
            }
        });
        global.add_action(&details);
        *self.details_shown.borrow_mut() = Some(details);
        self.window.insert_action_group("window", Some(&global));
        *self.appearance.borrow_mut() = Some(action);
    }

    fn wear(&self, choice: Option<Appearance>) {
        menu::wear(choice);
        if let Some(action) = &*self.appearance.borrow() {
            action.set_state(&Appearance::name(choice).to_variant());
        }
    }

    /// The mark in the main menu.
    fn detail(&self, on: bool) {
        if let Some(action) = &*self.details_shown.borrow() {
            action.set_state(&on.to_variant());
        }
    }

    /// The object or page of a row is the open one.
    fn opened(&self, target: &Target) -> bool {
        let model = self.model.borrow();
        let selection = &model.selection;
        match target {
            Target::All => self.front.get() == Front::Everything,
            Target::Shared => self.front.get() == Front::Shared,
            Target::Object((connection, yard)) => {
                self.front.get() == Front::Object
                    && selection.connection_id == *connection
                    && selection.yard_key() == *yard
            }
        }
    }

    fn connect_navigator(&self) {
        let list = &self.navigator.list;
        let weak = self.weak.borrow().clone();
        list.connect_row_selected(move |_, row| {
            let Some(view) = weak
                .upgrade()
                .filter(|view| !view.rendering.get() && !view.closing.get())
            else {
                return;
            };
            // The focus that comes back to the list selects its row once more. That opens nothing.
            match row.and_then(|row| view.navigator.target(row)) {
                Some(target) if view.opened(&target) => {}
                Some(Target::Object((connection, yard))) => view.choose(connection, yard),
                Some(Target::All) => view.show_everything(),
                Some(Target::Shared) => view.show_shared(view.shared_page.view()),
                None => {}
            }
        });
        // In a narrow window the selected object is behind the list until it is activated.
        let weak = self.weak.borrow().clone();
        list.connect_row_activated(move |_, row| {
            let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) else {
                return;
            };
            let Some(target) = view.navigator.target(row) else {
                return;
            };
            // A page in place of the object ends with this.
            let covered = view.model.borrow().gone.is_some() || view.flow.borrow().is_some();
            match target {
                // From one setting the row leads back to all of them.
                Target::Shared if view.opened(&target) && !covered => {
                    if let SharedView::One(_) = view.shared_page.view() {
                        view.show_shared(SharedView::Settings);
                    }
                }
                target if view.opened(&target) && !covered => {}
                Target::Object((connection, yard)) => view.choose(connection, yard),
                Target::All => view.show_everything(),
                Target::Shared => view.show_shared(view.shared_page.view()),
            }
            view.split.set_show_content(true);
        });
        let keys = gtk::EventControllerKey::new();
        let weak = self.weak.borrow().clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            let open = match key {
                gtk::gdk::Key::Right | gtk::gdk::Key::KP_Right => true,
                gtk::gdk::Key::Left | gtk::gdk::Key::KP_Left => false,
                _ => return glib::Propagation::Proceed,
            };
            let view = weak.upgrade().filter(|view| !view.closing.get());
            let row = view.as_ref().and_then(|view| {
                let row = view.navigator.list.focus_child();
                view.navigator.target(row?.downcast_ref()?)
            });
            if let (Some(view), Some(Target::Object((connection, None)))) = (view, row) {
                view.fold(connection, Some(open));
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        list.add_controller(keys);
        let weak = self.weak.borrow().clone();
        self.navigator.filter.connect_search_changed(move |_| {
            if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                view.render();
            }
        });
        // Folding shows the object and not the list, and the way back leads to its row.
        self.split.connect_collapsed_notify(|split| {
            if split.is_collapsed() {
                split.set_show_content(true);
            }
        });
        let weak = self.weak.borrow().clone();
        self.split.connect_show_content_notify(move |split| {
            if split.is_collapsed() && !split.shows_content() {
                if let Some(view) = weak.upgrade() {
                    glib::idle_add_local_once(move || {
                        // What led here may have chosen another control of the list side.
                        let side = view.split.sidebar();
                        let there = view.focus().zip(side);
                        if !there.is_some_and(|(focus, side)| focus.is_ancestor(&side)) {
                            view.navigator.focus_selected();
                        }
                    });
                }
            }
        });
    }
}
