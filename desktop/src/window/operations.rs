//! One operation at a time: its plan, its run and its outcome.
use super::*;
use std::time::Instant;
use subyard_veranda::operation::{steps, unknown_bar, Ask, Asked, Button, Closed, Refused, Value};
use subyard_veranda::repository::ADDRESS;
use subyard_veranda::result::Finding;
use subyard_veranda::shared::page::View;
use subyard_veranda::worker::PlanRequest;
use veranda_lib::actions::{Action as Planned, Chosen, InputError};
use veranda_lib::client::{Planned as Made, Verified};
use veranda_lib::repair::Offer;
use veranda_lib::shared::plan::{take_shared, way_out, Request};

/// Shown where nothing can be saved, so that no edit and no operation is possible.
pub(super) const NOT_SAVED: &str =
    "Veranda cannot save on this computer, so nothing can be changed. Close Veranda and open it again.";

pub(super) const GONE: &str =
    "This yard is gone, or another one has its name now. Nothing was asked for it.";
const NO_PROJECT: &str = "This project is not in the yard any more.";
const OTHER_PROJECT: &str =
    "This project is gone, or another one has its name now. Discard this plan.";
const REMOVED: &str = "This server was removed from Veranda.";
const LOST: &str =
    "The server was removed from Veranda, so its state cannot be read from here any more.";
/// Planning takes 4 seconds for a small change and up to 39 for the settings of a yard.
const LONG_PLANNING: Duration = Duration::from_secs(10);
const BUSY: &str = "Veranda is still waiting for another answer. Try again in a moment.";
const OPENED: &str = "Opened. Ask again when it is read.";
pub(super) const READING: &str = "The host is being read. Ask again in a moment.";
pub(super) const CONNECTING: &str = "A server is being connected. Finish or cancel that first.";
pub(super) const SILENT: &str = "The server does not answer now, so nothing was asked.";

/// The yard of a plan as it is known now.
fn yard_of<'a>(model: &'a Model, operation: &Operation) -> Option<&'a LocalYard> {
    let scope = model.find(&operation.key)?;
    model.yard_of(&scope.connection, scope.yard.as_deref()?)
}

/// What a plan is asked for.
pub(super) type Wanted = (String, Vec<String>, Option<LocalProject>);

/// Whether the yard still has exactly this project under its name.
fn still_there(
    model: &Model,
    scope: &Scope,
    project: Option<&LocalProject>,
) -> Result<(), InputError> {
    let Some(project) = project else {
        return Ok(());
    };
    let name = scope.yard.as_deref().unwrap_or_default();
    let yard = model.yard_of(&scope.connection, name);
    let listed = yard.map_or(&[][..], |yard| &yard.projects);
    Planned::remove_project(project, listed).map(|_| ())
}

/// An operation that nobody knows the outcome of.
struct Unresolved {
    id: String,
    title: String,
    key: StateKey,
    /// The server is still one of Veranda's, so its state can be read.
    known: bool,
}

impl Window {
    fn open_project(&self, made_from: Option<&Basis>, id: &str, kind: &str) {
        let project = self
            .model
            .borrow()
            .yard()
            .and_then(|yard| yard.projects.iter().find(|project| project.id == id))
            .map(subyard_veranda::model::session_project);
        if project.is_some() {
            self.action(made_from, Action::Session(project, kind.into(), false));
        } else {
            self.notice(NO_PROJECT);
        }
    }

    /// `made_from` is what the page or the menu showed when it was made.
    pub(super) fn action(&self, made_from: Option<&Basis>, action: Action) {
        // The window says that it closes.
        if self.closing.get() {
            return;
        }
        match action {
            Action::Draft(field, value) => {
                // The banner says that nothing can be saved, and the editors are closed.
                if !self.state_writable.get() {
                    return;
                }
                // Without its key a page was never filled, so that there is nothing to write into.
                let Some(key) = self.model.borrow().state_key() else {
                    return;
                };
                let kept = self.state.borrow_mut().remember(key, field, value);
                if let Err(error) = kept {
                    self.report(&error);
                    return;
                }
                self.save_state();
                self.render_details();
            }
            Action::Forget(fields) => {
                // As for a draft.
                if !self.state_writable.get() {
                    return;
                }
                let key = self.model.borrow().state_key();
                let gone = key.is_some_and(|key| self.state.borrow_mut().forget(&key, &fields));
                if gone {
                    self.save_state();
                    self.render_details();
                }
            }
            Action::Setting(name) => {
                let generation = self.model.borrow().generation;
                let dialog = &self.settings.dialog;
                self.draft_shared(&name);
                dialog.choose(generation, &self.scope(), name);
                // "Review again" led here: the choice of the user stays.
                dialog.choose_place(self.shared.borrow().said().is_some());
                self.render_pages();
                if dialog.ready() {
                    dialog.present(&self.window);
                } else {
                    self.notice(READING);
                }
            }
            Action::Power(yard, command) => {
                let connection = self.scope().connection;
                let name = self.model.borrow().yard_name(&connection, &yard);
                if name.is_some() {
                    let scope = Scope {
                        connection,
                        yard: name,
                    };
                    self.action(made_from, Action::Plan(scope, command.into(), vec![]));
                } else {
                    self.notice(GONE);
                }
            }
            Action::Project(id, kind) => self.open_project(made_from, &id, kind),
            Action::Open(section) => {
                self.stack.set_visible_child_name(section.title());
            }
            Action::Select(yard) => self.choose(self.scope().connection, Some(yard)),
            Action::Create => {
                self.detect_apps();
                self.creation.present(&self.window);
            }
            Action::CheckApps => {
                self.apps.invalidate();
                self.detect_apps();
                self.read(true);
            }
            Action::App(action) => self.app_action(made_from, *action),
            Action::CreateWith(scope, preset, apps) => {
                match self.request_plan(
                    made_from,
                    scope,
                    ("init".into(), vec!["--profile".into(), preset], None),
                    false,
                ) {
                    Ok(()) => self.operation.borrow_mut().as_mut().unwrap().next_apps = apps,
                    Err(reason) => self.notice(&reason),
                }
            }
            Action::AddProject => {
                self.adding.present(&self.window);
                // It asks whether the host has a connection for private repositories.
                self.render();
            }
            Action::AddSecret => self.secrets.present(&self.window),
            Action::Connect(profile) => {
                self.connecting.show(&self.window, &profile);
            }
            Action::RemoveProject(id) => {
                let scope = self.scope();
                let found = {
                    let model = self.model.borrow();
                    let yard = model.yard();
                    yard.and_then(|yard| {
                        let project = yard.projects.iter().find(|project| project.id == id)?;
                        let action = Planned::remove_project(project, &yard.projects);
                        Some((project.clone(), action))
                    })
                };
                let asked = match found {
                    Some((project, Ok(action))) => {
                        let name = scope.yard.clone().unwrap_or_default();
                        let (_, command, arguments) = action.request(&name).into_parts();
                        let wanted = (command, arguments, Some(project));
                        self.request_plan(made_from, scope, wanted, false)
                    }
                    Some((_, Err(InputError::NameInvalid))) => {
                        Err("Veranda cannot name this project to Subyard.".into())
                    }
                    Some((_, Err(reason))) => Err(reason.text().into()),
                    None => Err(NO_PROJECT.into()),
                };
                if let Err(reason) = asked {
                    self.notice(&reason);
                }
            }
            Action::Done(left) => {
                if self.state_writable.get() && self.state.borrow_mut().follow_up_done(&left) {
                    self.save_state();
                    self.render_details();
                }
            }
            Action::Repository => {
                let key = self.model.borrow().state_key();
                let state = self.state.borrow();
                let draft = key.and_then(|key| state.value(&key, ADDRESS).map(str::to_owned));
                drop(state);
                let dialog = &self.repository.dialog;
                dialog.present(&self.window, draft.as_deref().unwrap_or_default());
            }
            Action::Read => self.read(true),
            Action::TakeShared => {
                if let Err(reason) = self.take_shared(made_from, false) {
                    self.notice(&reason);
                }
            }
            Action::Place => self.render_details(),
            Action::SaveForAll(value) => self.save_for_all(made_from, &value),
            Action::Shared(name) => {
                self.show_shared(name.map_or(View::Settings, View::One));
                self.split.set_show_content(true);
                self.navigator.focus_selected();
            }
            Action::Look => {
                if let Some(reason) = self.refusal(made_from, Function::SettingsHistory) {
                    self.notice(&reason);
                    return;
                }
                // The refusal is None only with what the page was made from.
                if let Some(basis) = made_from {
                    *self.asking.borrow_mut() = Some((basis.clone(), ()));
                    self.worker.borrow().look_at_repository(basis.clone());
                    self.render_details();
                }
            }
            Action::Session(project, kind, copy) => {
                if let Some(reason) = self.refusal(made_from, Function::Sessions) {
                    self.notice(&reason);
                    return;
                }
                if !self.worker.borrow().owner(OwnerCommand::Launch {
                    generation: self.model.borrow().generation,
                    scope: self.scope(),
                    project,
                    kind,
                    copy,
                }) {
                    self.notice(BUSY);
                }
            }
            Action::Plan(scope, command, arguments) => {
                let wanted = (command, arguments, None);
                if let Err(reason) = self.request_plan(made_from, scope, wanted, false) {
                    self.notice(&reason);
                }
            }
        }
    }

    /// Asks for a plan, or says why not. With `enter` the user has an administrator password for the
    /// server.
    pub(super) fn request_plan(
        &self,
        made_from: Option<&Basis>,
        scope: Scope,
        (command, arguments, project): Wanted,
        enter: bool,
    ) -> Result<(), String> {
        if let Some(reason) = self.refusal(made_from, Function::Changes) {
            return Err(reason);
        }
        if let Some(action) = Planned::of_request(&command, &arguments) {
            let model = self.model.borrow();
            let read = model.host().snapshot.as_ref();
            let missing = read.and_then(|read| action.offered(&read.subyard).err());
            if let Some(answer) = missing {
                return Err(answer.text);
            }
        }
        // What is shown is what the host has now, or it was refused above.
        still_there(&self.model.borrow(), &scope, project.as_ref())
            .map_err(|reason| reason.text().to_owned())?;
        let wanted = (command, arguments, project);
        self.send_plan(scope, wanted, (Asked::Object, false), enter)
    }
    /// Only after the page has answered whether it can be asked for.
    pub(super) fn send_plan(
        &self,
        scope: Scope,
        wanted: Wanted,
        (place, take): (Asked, bool),
        enter: bool,
    ) -> Result<(), String> {
        let busy = self
            .operation
            .borrow()
            .as_ref()
            .is_some_and(Operation::busy);
        if busy {
            return Err("Finish or discard the current operation first.".into());
        }
        let (key, from) = {
            let model = self.model.borrow();
            let key = model.state_key_for(&scope.connection, scope.yard.as_deref());
            (key, model.opened())
        };
        let Some(key) = key else {
            return Err(GONE.into());
        };
        let request = self
            .plan_of(&scope, &key, &wanted, enter)
            .ok_or_else(|| BUSY.to_owned())?;
        let (command, arguments, project) = wanted;
        let task = self.task(&scope, &command, &arguments);
        let before = {
            let model = self.model.borrow();
            let mut hosts = model.hosts.iter();
            let host = hosts.find(|host| host.connection == scope.connection);
            let read = host.and_then(|host| host.snapshot.as_ref());
            read.map(|read| read.subyard.version().to_owned())
        };
        let ask = Ask {
            request,
            scope,
            key,
            from,
            command,
            arguments,
            project,
            enter,
            place,
            take,
            basis: None,
        };
        let mut operation = Operation::planning(ask, task);
        operation.target.before = before;
        if let Some(previous) = self.operation.borrow_mut().as_mut() {
            operation.renew_apps(previous);
            self.apps.retire(previous, &self.model.borrow());
        }
        self.plan_focus.set(self.focus().as_ref());
        // While hosts are compared its button cannot be pressed, and for a frame nothing has the
        // focus.
        let from = match self.focus() {
            Some(focus) => focus.ancestor(adw::Dialog::static_type()),
            None => self.window.visible_dialog().and_upcast(),
        };
        self.plan_from.set(from.as_ref());
        *self.operation.borrow_mut() = Some(operation);
        self.wait_for_plan(request);
        self.leave_dialogs();
        self.render_operation();
        // The button that asked for it once more is gone. The next one ends the planning.
        let asked = self.plan_focus.upgrade();
        if asked.is_some_and(|button| button.is_ancestor(&self.bar.root) && !button.is_mapped()) {
            self.bar.focus();
            self.plan_focus.set(self.focus().as_ref());
        }
        Ok(())
    }
    /// Asks the worker for a plan. Returns its number, or none while the worker is busy.
    fn plan_of(
        &self,
        scope: &Scope,
        key: &StateKey,
        (command, arguments, project): &Wanted,
        enter: bool,
    ) -> Option<u64> {
        let request = self
            .next_request
            .get()
            .checked_add(1)
            .expect("operation request exhausted");
        self.next_request.set(request);
        let cancel = Arc::new(Planning::default());
        let chosen = key.yard.clone().zip(project.clone());
        let ask = PlanRequest {
            request,
            scope: scope.clone(),
            command: command.clone(),
            arguments: arguments.clone(),
            chosen: chosen.map(|(yard, project)| Chosen { yard, project }),
            enter,
        };
        let taken = self.worker.borrow().plan(ask, cancel.clone());
        taken.then(|| {
            *self.planning.borrow_mut() = Some(cancel);
            request
        })
    }
    fn task(&self, scope: &Scope, command: &str, arguments: &[String]) -> Task {
        let model = self.model.borrow();
        let new = scope.yard.as_deref().is_some_and(|name| {
            model
                .yard_of(&scope.connection, name)
                .is_none_or(|yard| yard_state(yard, None) == YardState::NotCreated)
        });
        let place = Place {
            host: model.label(&scope.connection),
            yard: scope.yard.as_deref(),
            new,
        };
        Task::new(command, arguments, place)
    }
    /// The host refused to receive and offers to take the shared version: that is the plan that the
    /// user asked for. Returns whether it is asked for now.
    fn way_on(&self, request: u64, error: &NativeError) -> bool {
        let wanted = self.operation.borrow().as_ref().and_then(|operation| {
            // Only the first of the two leads to the other one.
            let first = operation.awaits(request, OperationPhase::Planning)
                && operation.take
                && operation.arguments == take_shared().arguments
                && !operation.discard_requested;
            first.then(|| {
                (
                    operation.scope.clone(),
                    operation.key.clone(),
                    operation.enter,
                )
            })
        });
        let Some(((scope, key, enter), next)) = wanted.zip(way_out(error)) else {
            return false;
        };
        let wanted = (next.command, next.arguments, None);
        let Some(number) = self.plan_of(&scope, &key, &wanted, enter) else {
            return false;
        };
        let (command, arguments, _) = wanted;
        let task = self.task(&scope, &command, &arguments);
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.leads_on(number, arguments, task);
        }
        self.wait_for_plan(number);
        self.render_operation();
        true
    }

    /// A plan can take most of a minute. After a while the bar says that this is expected.
    fn wait_for_plan(&self, request: u64) {
        let weak = self.weak.borrow().clone();
        glib::timeout_add_local_once(LONG_PLANNING, move || {
            let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) else {
                return;
            };
            let mut operation = view.operation.borrow_mut();
            let waits = operation
                .as_mut()
                .is_some_and(|operation| operation.takes_long(request));
            drop(operation);
            if waits {
                view.render_operation();
            }
        });
    }

    /// Asks for the same plan once more, for the same object. That is decided now and never later:
    /// if its host has to be read first, the user asks again after that.
    pub(super) fn replan(&self) {
        self.replan_with(false);
    }
    fn replan_with(&self, asks: bool) {
        let again = self.operation.borrow().as_ref().and_then(|operation| {
            (!operation.busy()).then(|| {
                let wanted = (
                    operation.command.clone(),
                    operation.arguments.clone(),
                    operation.project.clone(),
                );
                let page = (operation.place, operation.take);
                let enter = operation.enter || asks;
                (operation.key.clone(), wanted, enter, page)
            })
        });
        // Without an operation there is no button either.
        if let Some((key, wanted, enter, page)) = again {
            self.ask_at(key, wanted, page, enter);
        }
    }

    /// Asks for what the host offers as the way out of a failure, on the host that failed.
    fn repair(&self, offer: &Offer) {
        let connection = {
            let operation = self.operation.borrow();
            let ended = operation.as_ref().filter(|operation| !operation.busy());
            let Some(operation) = ended else {
                return;
            };
            operation.key.connection.clone()
        };
        let (yard, command, arguments) = offer.request().clone().into_parts();
        let key = self
            .model
            .borrow()
            .state_key_for(&connection, yard.as_deref());
        if self.about_operation.open() {
            self.about_operation.dialog.close();
        }
        let wanted = (command, arguments, None);
        match key {
            Some(key) => self.ask_at(key, wanted, (Asked::Object, false), false),
            None => self.say(GONE),
        }
    }

    /// Asks for a plan for the object with this key, whatever is open now.
    fn ask_at(
        &self,
        key: StateKey,
        (command, arguments, project): Wanted,
        (place, take): (Asked, bool),
        enter: bool,
    ) {
        // It starts with the question that the host refuses.
        let arguments = if take {
            take_shared().arguments
        } else {
            arguments
        };
        if self.flow.borrow().is_some() {
            self.say(CONNECTING);
            return;
        }
        let (known, open, read, silent, scope) = {
            let model = self.model.borrow();
            (
                model.knows(&key.connection),
                model.selection.connection_id == key.connection,
                model.basis().is_some(),
                failure(model.host()).is_some(),
                model.find(&key),
            )
        };
        match scope {
            _ if !known => self.say(REMOVED),
            scope if place == Asked::Shared => {
                let yard = scope.and_then(|scope| scope.yard);
                let request = Request::of(yard, &command, &arguments);
                self.replan_shared(key.connection.clone(), request, take, enter);
            }
            _ if !open => {
                self.go_to(&key);
                self.say(OPENED);
            }
            _ if silent => self.say(SILENT),
            _ if !read => self.say(READING),
            None => self.say(GONE),
            Some(scope) => {
                self.go_to(&key);
                let now = self.model.borrow().basis();
                let request = Request::of(None, &command, &arguments);
                let asked = match request.saves_for_all() {
                    Some(save) => self.save_again(now.as_ref(), save, enter),
                    None if take => self.take_shared(now.as_ref(), enter),
                    None => {
                        let wanted = (command, arguments, project);
                        self.request_plan(now.as_ref(), scope, wanted, enter)
                    }
                };
                if let Err(reason) = asked {
                    self.say(&reason);
                }
            }
        }
    }

    /// Says something at the operation, in the bar and in its dialog.
    pub(super) fn say(&self, text: &str) {
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.note = Some(Refused::said(text));
        }
        self.render_operation();
    }

    /// What was said does not hold any more. The caller renders it.
    pub(super) fn unsay(&self) {
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.note = None;
        }
    }

    /// Selects the object with this key, unless its host is open already. The host stands for a
    /// yard that is gone. A server that is being connected keeps the window: then nothing is
    /// opened, and the answer is false.
    fn go_to(&self, key: &StateKey) -> bool {
        if self.flow.borrow().is_some() || self.closing.get() {
            return false;
        }
        let (yard, here) = {
            let model = self.model.borrow();
            let selected = &model.selection;
            let here = selected.connection_id == key.connection
                && (selected.yard_name.is_none() || selected.yard_key() == key.yard);
            let yard = model.find(key).and_then(|_| key.yard.clone());
            let known = yard.filter(|yard| model.yard_name(&key.connection, yard).is_some());
            (known, here)
        };
        // The last object stays selected behind "Hosts and yards".
        if !here || self.front.get() != Front::Object {
            self.choose(key.connection.clone(), yard);
        }
        true
    }

    /// A dialog that asked for a plan closed: the plan opens if the focus stays where it is now.
    pub(super) fn asked_from_here(&self) {
        let planning = self
            .operation
            .borrow()
            .as_ref()
            .is_some_and(|operation| operation.phase == OperationPhase::Planning);
        if planning {
            self.plan_focus.set(self.focus().as_ref());
        }
    }

    /// What a button of the bar does.
    pub(super) fn press(&self, button: Button) {
        if self.closing.get() {
            return;
        }
        match button {
            Button::Review => self.open_review(),
            Button::ReviewAgain | Button::Update => self.replan(),
            Button::EnterPassword => self.replan_with(true),
            Button::Discard => self.discard_operation(),
            Button::Details => self.show_operation(),
            Button::Cancel => self.cancel_operation(),
            Button::Refresh => self.look_again(),
            Button::DeleteFile => self.ask_delete_source(),
            Button::PutInUse => {
                let next = self.operation.borrow().as_ref().and_then(|op| {
                    let (command, arguments) = op.put_in_use()?.clone();
                    Some((op.key.clone(), (command, arguments, None)))
                });
                if let Some((key, wanted)) = next {
                    self.ask_at(key, wanted, (Asked::Object, false), false);
                }
            }
            Button::Repository => {
                let key = self.operation.borrow().as_ref().map(|op| op.key.clone());
                if let Some(key) = key {
                    self.open_repository(key.connection);
                }
            }
            Button::Dismiss => {
                let mut ended = self.operation.borrow_mut().take();
                if let Some(op) = ended.as_mut() {
                    self.apps.retire(op, &self.model.borrow());
                }
                // It stood for the saved note too.
                let unknown = ended.filter(Operation::tells_unknown);
                if let Some(id) = unknown.and_then(|operation| operation.operation_id) {
                    self.state.borrow_mut().dismiss(&id);
                    self.save_state();
                }
                self.render();
                self.refresh.grab_focus();
            }
        }
    }

    fn open_review(&self) {
        let place = |operation: &Operation| (operation.key.clone(), operation.place);
        let asked = self.operation.borrow().as_ref().map(place);
        let there = asked.is_some_and(|(key, place)| match place {
            Asked::Object => self.go_to(&key),
            Asked::Shared => {
                self.show_shared(self.shared_page.view());
                true
            }
        });
        if there {
            self.present_review();
        }
    }

    fn present_review(&self) {
        self.render_operation();
        let shown = self.operation.borrow().as_ref().and_then(|operation| {
            let obstacle = self.obstacle(operation);
            let model = self.model.borrow();
            let review = operation.review(
                obstacle.map(|(text, _)| text),
                yard_of(&model, operation),
                self.advanced(),
            )?;
            Some((operation.request, review.guarded))
        });
        if let Some((request, guarded)) = shown {
            self.plan.present(&self.window, request, guarded);
            self.render_operation();
        }
    }

    /// The dialog of a plan was closed. If the user did it, that discards the plan it showed.
    pub(super) fn plan_closed(&self) {
        match self.plan.closed() {
            Closed::ByUser(request) => {
                let shown = self
                    .operation
                    .borrow()
                    .as_ref()
                    .is_some_and(|operation| operation.reviews(request));
                if shown {
                    self.discard_operation();
                }
            }
            Closed::Again => self.present_review(),
            Closed::ByProgram => {}
        }
    }

    /// Why the plan under review cannot be confirmed now, and whether a new answer of the host is
    /// what is missing.
    fn obstacle(&self, operation: &Operation) -> Option<(&'static str, bool)> {
        let model = self.model.borrow();
        let idle = model.host().phase == subyard_veranda::model::Phase::Idle;
        let other = |text| Some((text, false));
        if !self.state_writable.get() {
            other(NOT_SAVED)
        } else if !model.knows(&operation.key.connection) {
            other("This server was removed from Veranda. Discard this plan.")
        } else if operation.place == Asked::Object
            && model.selection.connection_id != operation.key.connection
        {
            other("Another server is open now.")
        } else if let Some(now) = model.find(&operation.key) {
            if now != operation.scope {
                other("This yard has another name now. Discard this plan and ask for a new one.")
            } else if operation.place == Asked::Shared {
                self.shared_obstacle(&operation.key.connection)
            } else if failure(model.host()).is_some() {
                Some(("The host does not answer now.", idle))
            } else if model.basis().is_none() {
                Some(if idle {
                    ("This is what was last seen.", true)
                } else {
                    ("The host is being read again. One moment.", false)
                })
            } else if still_there(&model, &now, operation.project.as_ref()).is_err() {
                other(OTHER_PROJECT)
            } else {
                None
            }
        } else {
            other("This yard is gone, or another one has its name now. Discard this plan.")
        }
    }

    pub(super) fn show_operation(&self) {
        let operation = self.operation.borrow();
        let Some(operation) = operation.as_ref() else {
            return;
        };
        let task = &operation.task;
        self.watching.set(operation.submitted());
        if let Some(error) = operation.failure() {
            let model = self.model.borrow();
            let hosts = model.hosts.iter();
            let read = hosts
                .filter(|host| host.connection == operation.key.connection)
                .find_map(|host| host.snapshot.as_ref());
            let causes = operation.causes(|refusal| refusal.offer(&read?.subyard, &read?.owner));
            drop(model);
            let weak = self.weak.borrow().clone();
            let repair = move |offer: &Offer| {
                if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                    view.repair(offer);
                }
            };
            let title = operation
                .bar(false)
                .map(|bar| bar.title)
                .unwrap_or_default();
            let text = "This is what was reported. Nothing was repeated.";
            let support = match self.advanced() {
                true => wording::raw(error),
                false => vec![],
            };
            self.about_operation.show_failure(
                &self.window,
                (&title, text),
                causes,
                support,
                repair,
            );
        } else {
            let text = format!(
                "Confirmed {}. The host reports only when it finishes.",
                operation.confirmed
            );
            self.about_operation.show(
                &self.window,
                (&format!("{}…", task.doing), &text),
                steps(&operation.steps, self.advanced()),
            );
        }
    }

    pub(super) fn show_unknown(&self) {
        self.watching.set(false);
        self.about_operation.show_unknown(&self.window);
    }

    /// Reads the host of the last unknown outcome again. It stays until it is dismissed.
    pub(super) fn refresh_unknown(&self) {
        // The line says why, where none of them can be looked up.
        let last = self.unresolved().into_iter().rfind(|note| note.known);
        if let Some(note) = last {
            self.read_at(&note.key);
        }
    }

    /// Reads the host again where the operation was done and its result was not seen.
    fn look_again(&self) {
        let key = self.operation.borrow().as_ref().map(|op| op.key.clone());
        let Some(key) = key else {
            return;
        };
        if self.model.borrow().knows(&key.connection) {
            if let Some(operation) = self.operation.borrow_mut().as_mut() {
                if operation.app_change {
                    operation.check_apps(Instant::now());
                } else {
                    operation.finding = None;
                }
            }
            self.verify();
            self.render_operation();
            self.read_at(&key);
        } else {
            self.say(REMOVED);
        }
    }

    /// Opens the object with this key and reads its host.
    fn read_at(&self, key: &StateKey) {
        let generation = self.model.borrow().generation;
        if !self.go_to(key) {
            return;
        }
        if self.about_operation.open() {
            self.about_operation.dialog.close();
        }
        // Opening another host reads it already.
        if self.model.borrow().generation == generation || self.model.borrow().basis().is_some() {
            self.read(true);
        }
    }

    /// Shows the end of the time for the plan of this request when it comes. It only draws:
    /// whether the time is over is decided in `settle`.
    fn expire_later(&self, request: u64, deadline: Instant) {
        let weak = self.weak.borrow().clone();
        // The timer counts whole milliseconds and may be early by a part of one.
        let time = deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(1);
        glib::timeout_add_local_once(time, move || {
            if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                let operation = view.operation.borrow();
                let waits = operation.as_ref().is_some_and(|op| op.request == request);
                drop(operation);
                if waits {
                    view.render_operation();
                }
            }
        });
    }

    /// Ends a review whose time is over or whose session was lost or renewed.
    pub(super) fn settle_operation(&self) -> bool {
        self.operation
            .borrow_mut()
            .as_mut()
            .is_some_and(|operation| {
                let ended = veranda_lib::client::OperationPlan::session_ended;
                operation.settle(Instant::now(), ended)
            })
    }

    /// Asks the host of the finished operation what it shows now, whatever page is open.
    pub(super) fn verify(&self) {
        let number = self
            .operation
            .borrow_mut()
            .as_mut()
            .and_then(|op| op.look());
        let operation = self.operation.borrow();
        if let Some((number, operation)) = number.zip(operation.as_ref()) {
            let value = operation.root.secret.as_ref();
            if let Some(purpose) = value.and_then(|value| value.purpose.clone()) {
                let worker = self.worker.borrow();
                worker.look(operation.request, number, purpose);
            }
            return;
        }
        if let Some(operation) = operation.as_ref().filter(|operation| operation.verifying()) {
            if operation.app_change {
                self.read_app_result(operation);
                return;
            }
            let connection = operation.key.connection.clone();
            let release = operation.command == "migrate";
            let worker = self.worker.borrow();
            worker.verify(operation.request, connection, release);
        }
    }

    fn verified(&self, request: u64, result: Result<Box<Verified>, NativeError>) {
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut() else {
            return;
        };
        if !operation.verified(request, result.as_deref()) {
            return;
        }
        let creation = !operation.next_apps.is_empty();
        if creation {
            self.verified_apps(operation, result.as_deref().ok());
        }
        let finished =
            operation.command == "migrate" && operation.finding == Some(Finding::Confirmed);
        let release = operation.target.release.as_ref().filter(|_| finished);
        operation.settled = release.is_some_and(|release| {
            let mut state = self.state.borrow_mut();
            state.finished_update(&operation.key, release.as_str())
        });
        let settled = operation.settled;
        drop(operations);
        if creation {
            // The new yard may already be open when verification completes.
            self.render_pages();
            self.arrive();
        }
        if settled {
            self.save_state();
        }
        self.render_operation();
    }

    /// The bar, the plan under review and the unknown outcomes.
    pub(super) fn render_operation(&self) {
        self.settle_operation();
        self.schedule_app_result();
        let focus = self.focus();
        let unknown = self.render_outcomes();
        let running;
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.settle_follow_ups(&self.state.borrow().follow_ups);
        }
        {
            let operation = self.operation.borrow();
            let operation = operation.as_ref();
            running = operation.is_some_and(Operation::submitted);
            let free = self.flow.borrow().is_none();
            let titles: Vec<_> = unknown.iter().map(|note| note.title.clone()).collect();
            let known = unknown.iter().any(|note| note.known);
            self.about_operation.refresh.set_sensitive(free && known);
            self.bar.set(
                unknown_bar(&titles, (!known).then_some(LOST)).as_ref(),
                operation
                    .and_then(|operation| operation.bar(self.advanced()))
                    .as_ref(),
                free,
            );
            if let Some(operation) = operation {
                let (obstacle, again) = self.obstacle(operation).unzip();
                let model = self.model.borrow();
                let yard = yard_of(&model, operation);
                if let Some(review) = operation.review(obstacle, yard, self.advanced()) {
                    let again = again.unwrap_or_default();
                    self.plan.set(
                        (operation.request, self.advanced()),
                        &review,
                        &operation.steps,
                        again,
                    );
                }
            }
        }
        let reviewing = self
            .operation
            .borrow()
            .as_ref()
            .is_some_and(Operation::reviewing);
        if self.plan.open() && !reviewing {
            self.plan.close();
        }
        // The details of an operation that ended meanwhile would tell of the past.
        let details = &self.about_operation;
        if details.open() && self.watching.get() && !running {
            details.dialog.close();
        }
        let unsaved = self.model.borrow().initialized && !self.state_writable.get();
        reveal(&self.storage, unsaved);
        if self.plan.open() && reviewing && focus.is_some() && self.focus().is_none() {
            self.plan.keep_focus();
        }
    }

    /// Unknown outcomes stay until the user dismisses them. The outcome of a submitted operation
    /// is still awaited, not unknown, and one with its own line is not told twice.
    fn unresolved(&self) -> Vec<Unresolved> {
        let operation = self.operation.borrow();
        let awaited = operation
            .as_ref()
            .filter(|operation| operation.submitted() || operation.tells_unknown())
            .and_then(|operation| operation.operation_id.as_deref());
        let model = self.model.borrow();
        let state = self.state.borrow();
        let notes = state.unknown();
        notes
            .filter(|note| Some(note.operation_id.as_str()) != awaited)
            .map(|note| {
                let (host, yard) = model.note_place(&note.scope);
                let place = Place {
                    host: &host,
                    yard: yard.as_deref(),
                    new: false,
                };
                Unresolved {
                    id: note.operation_id.clone(),
                    title: Task::noted(&note.command, place).title,
                    key: note.scope.clone(),
                    known: model.knows(&note.scope.connection),
                }
            })
            .collect()
    }

    fn render_outcomes(&self) -> Vec<Unresolved> {
        let unknown = self.unresolved();
        let keys = unknown.iter().map(|note| note.id.clone());
        let outcomes = &self.about_operation.outcomes;
        outcomes.update(keys.collect(), |id| {
            let line = OutcomeRow::new();
            let (weak, id) = (self.weak.borrow().clone(), id.clone());
            line.dismiss.connect_clicked(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.dismiss_outcome(&id);
                }
            });
            line
        });
        for ((id, line), note) in outcomes.rows.borrow().iter().zip(&unknown) {
            let title = &note.title;
            let mut text = vec![];
            if !note.known {
                text.push(LOST);
            }
            if self.advanced() {
                text.push(id);
            }
            set_row(&line.row, title, &text.join("\n"));
            set_name(&line.dismiss, &format!("Dismiss {title}"));
            line.dismiss.set_sensitive(self.state_writable.get());
        }
        outcomes.set_count(unknown.len());
        unknown
    }

    fn dismiss_outcome(&self, id: &str) {
        // The banner says that nothing can be saved.
        if !self.state_writable.get() || self.closing.get() {
            return;
        }
        let outcomes = &self.about_operation.outcomes;
        let position = outcomes.rows.borrow().iter().position(|(key, _)| key == id);
        self.state.borrow_mut().dismiss(id);
        self.save_state();
        let mut operation = self.operation.borrow_mut();
        if operation.as_ref().is_some_and(|operation| {
            !operation.busy() && operation.operation_id.as_deref() == Some(id)
        }) {
            operation.take();
        }
        drop(operation);
        self.render_operation();
        // Focus goes to the next outcome, or to the action that the text recommends.
        let rows = outcomes.rows.borrow();
        match position.and_then(|index| rows.iter().nth(index).or_else(|| rows.iter().last())) {
            Some((_, line)) => {
                line.dismiss.grab_focus();
            }
            None => {
                self.about_operation.dialog.leave_for(&self.refresh);
            }
        }
    }

    pub(super) fn execute_operation(&self) {
        if self.closing.get() {
            return;
        }
        // The stream of a server tells nobody that it ended.
        self.settle_operation();
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut() else {
            return;
        };
        // What was true when the button was drawn may not be any more.
        let obstacle = self.obstacle(operation).is_some();
        let plan = operation.executable(Instant::now()).cloned();
        let Some(plan) = plan.filter(|_| !obstacle) else {
            drop(operations);
            self.render_operation();
            return;
        };
        let note = OperationNote {
            scope: operation.key.clone(),
            operation_id: plan.operation_id.clone(),
            command: operation.command.clone(),
            outcome: "unknown".into(),
            release: operation
                .target
                .release
                .as_ref()
                .map(|release| release.as_str().to_owned()),
        };
        let mut state = self.state.borrow().clone();
        if let Err(error) = state.intent(note) {
            self.report(&error);
            return;
        }
        // The operation keeps its plan until it is submitted, so that a retryable nonstart comes
        // back to the same review.
        let request = operation.request;
        let command = if operation.root.streamed {
            OwnerCommand::Intend {
                request,
                operation_id: plan.operation_id,
                state: state.clone(),
            }
        } else {
            OwnerCommand::Execute {
                request,
                plan: Box::new(plan),
                state: state.clone(),
            }
        };
        if self.worker.borrow().owner(command) {
            operation.admitted(rows::clock(Duration::ZERO));
            self.shared_changing(&operation.key);
            *self.state.borrow_mut() = state;
        } else {
            operation.note = Some(Refused::said(BUSY_EXECUTE));
        }
        drop(operations);
        self.render();
    }

    pub(super) fn discard_operation(&self) {
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut() else {
            return;
        };
        // Dropping the stream of a plan leaves the server as it is.
        let unsent = operation.root.streamed && operation.phase == OperationPhase::Review;
        if unsent || operation.phase == OperationPhase::Expired {
            operations.take();
            drop(operations);
            self.render_operation();
            return;
        }
        if let Some(plan_id) = operation.request_discard().map(|plan| plan.plan_id.clone()) {
            if self.worker.borrow().owner(OwnerCommand::Discard {
                request: operation.request,
                plan_id,
            }) {
                operation.discard_admitted();
            } else {
                operation.discard_refused();
            }
        }
        drop(operations);
        self.render_operation();
    }

    pub(super) fn cancel_operation(&self) {
        if self.cancel_stream() {
            self.render_operation();
            return;
        }
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut() else {
            return;
        };
        if operation.cancel_planning() {
            // If the plan is made already, it is discarded when it arrives.
            if let Some(planning) = &*self.planning.borrow() {
                planning.cancel();
            }
        } else if let Some(operation_id) = operation.cancel_target().map(str::to_owned) {
            if self.worker.borrow().owner(OwnerCommand::Cancel {
                request: operation.request,
                operation_id,
            }) {
                operation.cancel_admitted();
            } else {
                operation.cancel_refused();
            }
        }
        drop(operations);
        self.render_operation();
    }

    /// An operation is submitted here, or an owner still runs one that this window no
    /// longer waits for.
    pub(super) fn executing(&self) -> bool {
        self.operation
            .borrow()
            .as_ref()
            .is_some_and(Operation::submitted)
            || self.worker.borrow().executing()
    }

    /// The page asked a host to receive, and it has everything: that is an answer and no plan to
    /// confirm.
    fn nothing_to_receive(&self, request: u64) -> bool {
        let said = self.operation.borrow().as_ref().and_then(|operation| {
            let asked = Request::of(None, &operation.command, &operation.arguments);
            let nothing = operation.awaits(request, OperationPhase::Review)
                && operation.place == Asked::Shared
                && asked == take_shared()
                && operation.changes_nothing();
            nothing.then(|| operation.task.host.clone())
        });
        let Some(host) = said else {
            return false;
        };
        self.shared_ended(End::Done);
        self.discard_operation();
        let host = wording::within(&host);
        self.notice(&format!(
            "Nothing is new: {host} has the newest shared settings."
        ));
        self.render();
        true
    }

    /// Answers of the worker about the current operation.
    pub(super) fn operation_update(&self, update: Update) {
        match update {
            Update::Planned {
                request,
                result,
                purpose,
            } => {
                if let Err(error) = &result {
                    if self.way_on(request, error) {
                        return;
                    }
                }
                // The button that has it can be gone below.
                let focus = self.focus();
                let mut operations = self.operation.borrow_mut();
                let given_up = operations.as_ref().is_some_and(|operation| {
                    operation.awaits(request, OperationPhase::Planning)
                        && operation.discard_requested
                });
                if given_up && result.is_err() {
                    // Nothing was planned, as the user wanted.
                    operations.take();
                } else if let Some(operation) = operations
                    .as_mut()
                    .filter(|operation| operation.awaits(request, OperationPhase::Planning))
                {
                    match result {
                        Ok(plan) => {
                            let deadline = match &plan {
                                Made::Session(plan) => plan.deadline(),
                                Made::Stream(plan) => plan.expires(),
                            };
                            let time = deadline.saturating_duration_since(Instant::now());
                            let obstacle = self.worker.borrow().password_obstacle();
                            operation.reviewed(request, plan, rows::clock(time), obstacle);
                            if let Some(purpose) = purpose {
                                let sheet = purpose.sheet(operation.place());
                                operation.takes_value(Value {
                                    sheet,
                                    next: purpose.put_in_use(),
                                    purpose: Some(purpose),
                                    source: None,
                                    looks: 0,
                                });
                            }
                            self.expire_later(request, deadline);
                        }
                        Err(error) => operation.not_planned(error),
                    }
                }
                let discard = operations.as_ref().is_some_and(Operation::pending_discard);
                drop(operations);
                if discard {
                    self.discard_operation();
                } else if self.nothing_to_receive(request) {
                    return;
                }
                self.render_operation();
                // The plan opens only if the user stayed at the object and at the control where it
                // was requested; otherwise the bar offers it.
                let reviewing = self.operation.borrow().as_ref().is_some_and(|op| {
                    op.awaits(request, OperationPhase::Review)
                        && op.from == self.model.borrow().opened()
                });
                let stayed = focus.as_ref().is_none_or(|focus| {
                    let from = self.plan_from.upgrade();
                    self.plan_focus.upgrade().as_ref() == Some(focus)
                        || from.is_some_and(|dialog| focus.is_ancestor(&dialog))
                });
                if reviewing && stayed && self.flow.borrow().is_none() {
                    self.present_review();
                }
            }
            Update::Verified { request, result } => self.verified(request, result),
            Update::ValueLooked {
                request,
                number,
                look,
            } => {
                let mut operation = self.operation.borrow_mut();
                let taken = operation
                    .as_mut()
                    .is_some_and(|one| one.looked(request, number, look));
                drop(operation);
                if taken {
                    self.render_operation();
                }
            }
            Update::Executed { request, result } => {
                let mut started = None;
                let mut operations = self.operation.borrow_mut();
                if let Some(operation) = operations
                    .as_mut()
                    .filter(|op| op.awaits(request, OperationPhase::Starting))
                {
                    match result {
                        Ok(id) => {
                            started = operation.root.stream.is_some().then(|| id.clone());
                            operation.execution_started(id);
                        }
                        Err(proof) => {
                            if let Some(id) = &operation.operation_id {
                                self.state.borrow_mut().not_submitted(id, &proof);
                                self.save_state();
                            }
                            operation.execution_not_submitted(&proof.0);
                        }
                    }
                }
                let ended = operations
                    .as_ref()
                    .is_some_and(|op| op.request == request && !op.submitted());
                drop(operations);
                if let Some(id) = started {
                    self.send_stream(&id);
                }
                if ended {
                    self.shared_ended(End::NotStarted);
                }
                self.render();
                self.withdraw_close_question();
            }
            Update::Discarded { request, result } => {
                // A plan that the host did not discard ends by itself.
                let _ = result;
                let discarded = self
                    .operation
                    .borrow()
                    .as_ref()
                    .is_some_and(|op| op.awaits(request, OperationPhase::Discarding));
                if discarded {
                    self.operation.borrow_mut().take();
                    self.render_operation();
                }
            }
            Update::OperationCancelled { request, result } => {
                if let Some(operation) = self
                    .operation
                    .borrow_mut()
                    .as_mut()
                    .filter(|op| op.awaits(request, OperationPhase::Cancelling))
                {
                    operation.cancel_answered(result);
                }
                self.render_operation();
            }
            Update::Launched {
                generation,
                scope,
                copy,
                result,
            } => {
                if self.current(generation, &scope) {
                    match result {
                        Ok(command) if copy => {
                            self.window.clipboard().set_text(&command);
                            self.notice("Shell command copied.");
                        }
                        Ok(_) => self.notice("Session opened."),
                        Err(error) => self.report(&error),
                    }
                }
            }
            _ => unreachable!("an update of another part"),
        }
    }
}
