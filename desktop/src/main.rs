mod navigation;
mod pages;
mod rows;
use gtk::prelude::*;
use gtk::{gio, glib};
use gtk::{Application, ApplicationWindow, Orientation};
use rows::{set_text, ListKey, ListRow, NavigationKey, NavigationRow, OutcomeRow, Rows};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use subyard_veranda::model::{Model, ReadAction};
use subyard_veranda::operation::{Operation, Phase as OperationPhase, OWNER_BUSY_EXECUTE};
use subyard_veranda::presentation::{readiness_detail, readiness_summary};
use subyard_veranda::remote::{Flow, Phase};
use subyard_veranda::state::{AppState, OperationNote, Scope, StateKey};
use subyard_veranda::trace_sink::{
    TraceRun, TraceView, CORRELATION_ENV, ENV_NAME, OBSERVATION_ENV,
};
use subyard_veranda::worker::{Details, OwnerCommand};
use subyard_veranda::worker::{Update, Worker};
use subyard_veranda::{
    paint,
    view_observation::{Parts, ViewObservation},
};
use veranda_lib::client::product_version;
use veranda_lib::local_fleet::LocalYard;

struct View {
    observation: Option<RefCell<ViewObservation>>,
    paint: Option<paint::PaintHandle>,
    pages: pages::Pages,
    weak: RefCell<Weak<View>>,
    details: RefCell<Option<(u64, Scope, u64, Details)>>,
    state: RefCell<AppState>,
    state_writable: Cell<bool>,
    state_revision: Cell<u64>,
    operation: RefCell<Option<Operation>>,
    next_request: Cell<u64>,
    window: ApplicationWindow,
    navigation: gtk::ListBox,
    navigation_visibility: navigation::Visibility,
    heading: gtk::Label,
    status: gtk::Label,
    detail: gtk::Label,
    list: gtk::Box,
    list_page: gtk::StackPage,
    stack: gtk::Stack,
    switcher: gtk::StackSwitcher,
    refresh: gtk::Button,
    add_remote: gtk::Button,
    repair: gtk::Button,
    remove: gtk::Button,
    remote_panel: gtk::Box,
    workspace_content: gtk::Box,
    destination: gtk::Entry,
    remote_title: gtk::Label,
    remote_detail: gtk::Label,
    assess: gtk::Button,
    accept: gtk::Button,
    cancel: gtk::Button,
    flow: RefCell<Option<Flow>>,
    next_flow: Cell<u64>,
    rows: RefCell<Rows<NavigationKey, NavigationRow>>,
    list_rows: RefCell<Rows<ListKey, ListRow>>,
    outcome_rows: RefCell<Rows<String, OutcomeRow>>,
    /// The selection shown by the last render.
    shown: RefCell<Option<NavigationKey>>,
    /// The control that lost focus because a refresh disabled it.
    lost_focus: glib::WeakRef<gtk::Widget>,
    /// What had focus when the user requested a plan.
    plan_focus: glib::WeakRef<gtk::Widget>,
    close_question: RefCell<Option<gio::Cancellable>>,
    /// A connection removal is being reviewed or carried out.
    removing: Cell<bool>,
    model: RefCell<Model>,
    worker: RefCell<Worker>,
    rendering: Cell<bool>,
    closing: Cell<bool>,
    closed: Cell<bool>,
}

impl View {
    fn scope(&self) -> Scope {
        let model = self.model.borrow();
        Scope {
            connection: model.selection.connection_id.clone(),
            yard: model.selection.yard_name.clone(),
        }
    }
    fn current(&self, generation: u64, scope: &Scope) -> bool {
        !self.closing.get()
            && self.model.borrow().generation == generation
            && self.scope() == *scope
    }
    fn request_details(&self) {
        if self.model.borrow().initialized && self.model.borrow().host().fresh {
            self.worker
                .borrow()
                .details(self.model.borrow().generation, self.scope());
        }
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
    fn callback(&self) -> pages::Callback {
        let weak = self.weak.borrow().clone();
        let scope = self.scope();
        let generation = self.model.borrow().generation;
        Rc::new(move |action| {
            if let Some(view) = weak
                .upgrade()
                .filter(|view| view.current(generation, &scope))
            {
                view.action(action);
            }
        })
    }
    fn observation_rendered(&self, details_rendered: bool) {
        let Some(observation) = &self.observation else {
            return;
        };
        if let Some(application) = observation
            .borrow_mut()
            .rendered(&self.model.borrow(), details_rendered)
        {
            if let Some(paint) = &self.paint {
                paint.applied(application.revision, &application.batch);
            }
        }
    }
    fn render_details(&self) -> bool {
        let focus = self.focus();
        let rendered = self.render_pages();
        self.render_project_actions(rendered);
        self.keep_focus(focus);
        rendered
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
            // Execute never gets focus by itself, so its review does.
            if before == self.pages.execute {
                self.focus_review();
                return;
            }
            self.lost_focus.set(Some(&before));
        }
        if let Some(widget) = self.lost_focus.upgrade() {
            if widget.is_mapped() && widget.is_sensitive() && widget.grab_focus() {
                self.lost_focus.set(None);
            }
        }
    }
    /// Reads the review out without preselecting its text.
    fn focus_review(&self) {
        self.pages.operation_text.grab_focus();
        self.pages.operation_text.select_region(0, 0);
    }
    /// Sessions of projects use owner descriptors; the rows contain names only.
    fn render_project_actions(&self, enabled: bool) {
        let model = self.model.borrow();
        let offered = model.host().snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .capabilities
                .iter()
                .any(|cap| cap == "session-prepare-v1")
        });
        let enabled = enabled && self.flow.borrow().is_none();
        for (_, row) in self.list_rows.borrow().iter() {
            row.set_actions(offered, enabled);
        }
    }
    fn open_project(&self, id: &str, kind: &str) {
        let project = self
            .model
            .borrow()
            .yard()
            .and_then(|yard| yard.projects.iter().find(|project| project.id == id))
            .map(subyard_veranda::model::session_project);
        if project.is_some() {
            self.action(pages::Action::Session(project, kind.into(), false));
        }
    }
    fn render_pages(&self) -> bool {
        let scope = self.scope();
        let generation = self.model.borrow().generation;
        let key = self.model.borrow().state_key();
        let details = self.details.borrow();
        let current = details.as_ref().filter(|(g, s, invalidation, _)| {
            *g == generation
                && *s == scope
                && self.model.borrow().host().fresh
                && self
                    .worker
                    .borrow()
                    .read_is_current(&scope.connection, *invalidation)
        });
        if let (Some((_, _, _, details)), Some(key)) = (current, &key) {
            let enabled = self.model.borrow().host().fresh && self.flow.borrow().is_none();
            self.pages.render(
                &self.stack,
                pages::PageContext {
                    generation,
                    scope: &scope,
                    key,
                    state: &self.state.borrow(),
                },
                details,
                enabled,
                self.state_writable.get(),
                self.callback(),
            );
            true
        } else {
            self.pages.unavailable(
                &self.stack,
                generation,
                &scope,
                "Details unavailable. Select an available owner or Refresh.",
                self.state_writable.get(),
            );
            let model = self.model.borrow();
            if let Some(snapshot) = &model.host().snapshot {
                self.pages.render_actions(
                    &scope,
                    &snapshot.capabilities,
                    model.host().fresh,
                    self.state_writable.get(),
                    &self.callback(),
                );
            } else {
                self.pages.hide_actions();
            }
            false
        }
    }
    fn action(&self, action: pages::Action) {
        if self.closing.get() {
            return;
        }
        match action {
            pages::Action::Draft(field, value) => {
                if !self.state_writable.get() {
                    return;
                }
                let Some(key) = self.model.borrow().state_key() else {
                    return;
                };
                match self.state.borrow_mut().remember(key, field, value) {
                    Ok(()) => {}
                    Err(error) => {
                        self.status.set_text(&error.summary());
                        return;
                    }
                }
                self.save_state();
            }
            pages::Action::Error(message) => self.status.set_text(&message),
            pages::Action::Session(project, kind, copy) => {
                if !self.model.borrow().host().fresh {
                    return;
                }
                if !self.worker.borrow().owner(OwnerCommand::Launch {
                    generation: self.model.borrow().generation,
                    scope: self.scope(),
                    project,
                    kind,
                    copy,
                }) {
                    self.status.set_text(
                        "Another owner request is being prepared. Try again after it finishes.",
                    );
                }
            }
            pages::Action::Plan(scope, command, arguments) => {
                if !self.state_writable.get()
                    || !self.model.borrow().host().fresh
                    || self
                        .operation
                        .borrow()
                        .as_ref()
                        .is_some_and(Operation::busy)
                {
                    self.status.set_text("Finish or discard the current owner operation before reviewing another plan.");
                    return;
                }
                let request = self
                    .next_request
                    .get()
                    .checked_add(1)
                    .expect("operation request exhausted");
                self.next_request.set(request);
                if self.worker.borrow().owner(OwnerCommand::Plan {
                    request,
                    scope: scope.clone(),
                    command: command.clone(),
                    arguments,
                }) {
                    self.plan_focus.set(self.focus().as_ref());
                    let key = self
                        .model
                        .borrow()
                        .state_key_for(&scope.connection, scope.yard.as_deref());
                    let mut operation = Operation::planning(request, scope, command);
                    operation.key = key;
                    *self.operation.borrow_mut() = Some(operation);
                    self.render_operation();
                } else {
                    self.status.set_text(
                        "Another owner request is being prepared. Try again after it finishes.",
                    );
                }
            }
        }
    }
    fn render_operation(&self) {
        let operations = self.operation.borrow();
        let operation = operations.as_ref();
        let shown = |phases: &[OperationPhase]| {
            operation.is_some_and(|operation| phases.contains(&operation.phase))
        };
        let writable = self.state_writable.get();
        let mut text = operation.map_or_else(String::new, |operation| {
            format!(
                "Owner operation · {} / {}\n{}",
                operation
                    .scope
                    .connection
                    .as_deref()
                    .unwrap_or("Local owner"),
                operation.scope.yard.as_deref().unwrap_or("Host"),
                operation.text
            )
        });
        if !writable && operation.is_none() {
            text = "Draft storage is unavailable or changed in another process. Reopen Veranda before editing drafts or executing owner operations.".into();
        }
        let pages = &self.pages;
        pages.set_operation_text(&text);
        pages.execute.set_visible(shown(&[OperationPhase::Review]));
        pages.execute.set_sensitive(
            writable
                && operation.is_some_and(|operation| {
                    operation.executable_review().is_some()
                        && operation.scope.connection == self.scope().connection
                        && self.reviewed_key(operation).is_some()
                })
                && self.model.borrow().host().fresh,
        );
        pages.discard.set_visible(shown(&[
            OperationPhase::Planning,
            OperationPhase::Review,
            OperationPhase::Discarding,
        ]));
        pages
            .discard
            .set_sensitive(shown(&[OperationPhase::Planning, OperationPhase::Review]));
        pages.cancel.set_visible(shown(&[
            OperationPhase::Starting,
            OperationPhase::Running,
            OperationPhase::Cancelling,
        ]));
        pages
            .cancel
            .set_sensitive(shown(&[OperationPhase::Running]));
        let outcomes = self.render_outcomes(operation);
        pages.operation.set_visible(!text.is_empty() || outcomes);
    }
    /// Unknown outcomes stay until the user dismisses them. The outcome of a
    /// submitted operation is still awaited, not unknown.
    fn render_outcomes(&self, operation: Option<&Operation>) -> bool {
        let awaited = operation
            .filter(|operation| operation.submitted())
            .and_then(|operation| operation.operation_id.as_deref());
        let state = self.state.borrow();
        let unknown: Vec<_> = state
            .operations
            .iter()
            .filter(|note| note.outcome == "unknown" && Some(note.operation_id.as_str()) != awaited)
            .collect();
        let keys = unknown
            .iter()
            .map(|note| note.operation_id.clone())
            .collect();
        let mut rows = self.outcome_rows.borrow_mut();
        rows.update(&self.pages.outcomes, keys, |id| {
            let note = unknown
                .iter()
                .find(|note| &note.operation_id == id)
                .expect("each key names a note");
            let row = OutcomeRow::new(&format!(
                "Dismiss unknown outcome of {} {}",
                note.command, note.operation_id
            ));
            let weak = self.weak.borrow().clone();
            let id = id.clone();
            row.dismiss.connect_clicked(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.dismiss_outcome(&id);
                }
            });
            row
        });
        let model = self.model.borrow();
        for ((_, row), note) in rows.iter().zip(&unknown) {
            row.set(&format!("Outcome unknown · Owner {} · {} · {}. Refresh and prepare a fresh plan before retrying.", model.owner_name(&note.scope), note.command, note.operation_id));
            row.dismiss.set_sensitive(self.state_writable.get());
        }
        self.pages.outcomes_scroll.set_visible(!unknown.is_empty());
        !unknown.is_empty()
    }
    fn dismiss_outcome(&self, id: &str) {
        if !self.state_writable.get() || self.closing.get() {
            return;
        }
        let position = self
            .outcome_rows
            .borrow()
            .iter()
            .position(|(key, _)| key == id);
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
        // Focus goes to the next outcome, or to the action the text recommended.
        let rows = self.outcome_rows.borrow();
        match position.and_then(|index| rows.iter().nth(index).or_else(|| rows.iter().last())) {
            Some((_, row)) => row.dismiss.grab_focus(),
            None => self.refresh.grab_focus(),
        };
    }
    /// The state key of a plan's yard, unless its name now addresses another yard.
    fn reviewed_key(&self, operation: &Operation) -> Option<StateKey> {
        self.model
            .borrow()
            .state_key_for(&operation.scope.connection, operation.scope.yard.as_deref())
            .filter(|key| operation.key.as_ref() == Some(key))
    }
    fn execute_operation(&self) {
        if !self.state_writable.get() || self.closing.get() {
            return;
        }
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut().filter(|op| {
            op.scope.connection == self.scope().connection && self.model.borrow().host().fresh
        }) else {
            return;
        };
        let Some(plan) = operation.executable_review() else {
            return;
        };
        let Some(key) = self.reviewed_key(operation) else {
            return;
        };
        let note = OperationNote {
            scope: key,
            operation_id: plan.operation_id.clone(),
            command: operation.command.clone(),
            outcome: "unknown".into(),
        };
        let mut state = self.state.borrow().clone();
        if let Err(error) = state.intent(note) {
            self.status.set_text(&error.summary());
            return;
        }
        // The review was decided executable above; main-thread callbacks cannot
        // interleave with this synchronous bounded queue operation, so an
        // admitted execute always leaves Review. Keep a copy until submission
        // succeeds so a retryable nonstart can restore the same review.
        let plan = plan.clone();
        if self.worker.borrow().owner(OwnerCommand::Execute {
            request: operation.request,
            plan,
            state: state.clone(),
        }) {
            let consumed = operation.take_review().is_some();
            debug_assert!(consumed, "admitted execute must leave Review");
            *self.state.borrow_mut() = state;
        } else {
            self.status.set_text(OWNER_BUSY_EXECUTE);
        }
        drop(operations);
        self.render_operation();
    }
    fn discard_operation(&self) {
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut() else {
            return;
        };
        if let Some(plan_id) = operation.request_discard().map(|plan| plan.plan_id.clone()) {
            if self.worker.borrow().owner(OwnerCommand::Discard {
                request: operation.request,
                plan_id,
            }) {
                operation.discard_admitted();
            } else {
                self.status.set_text(operation.discard_refused());
            }
        }
        drop(operations);
        self.render_operation();
    }
    fn cancel_operation(&self) {
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut() else {
            return;
        };
        if let Some(operation_id) = operation.cancel_target().map(str::to_owned) {
            if self.worker.borrow().owner(OwnerCommand::Cancel {
                request: operation.request,
                operation_id,
            }) {
                operation.cancel_admitted();
            } else {
                self.status.set_text(operation.cancel_refused());
            }
        }
        drop(operations);
        self.render_operation();
    }

    fn render(&self) {
        self.rendering.set(true);
        let focus = self.focus();
        let model = self.model.borrow();
        let selection = (
            model.selection.connection_id.clone(),
            model.yard().map(LocalYard::key),
        );
        self.render_navigation(&model, &selection);
        set_text(&self.status, &model.host().status);
        self.render_remote_actions(&model);
        let mut names = vec![];
        let list_name;
        if let Some(yard) = model.yard() {
            set_text(
                &self.heading,
                &format!("{} / {}", model.host().label, yard.name),
            );
            set_text(
                &self.detail,
                &format!(
                    "Yard state: {}\nKind: {}{}\n{} projects{}\nObserved: {}",
                    yard.state,
                    yard.kind.label(),
                    yard.role
                        .as_ref()
                        .map_or_else(String::new, |role| format!("\nRole: {}", role.label())),
                    yard.projects.len(),
                    yard.readiness
                        .as_ref()
                        .map_or_else(String::new, |readiness| format!(
                            "\n{}",
                            readiness_detail(readiness)
                        )),
                    model.host().snapshot.as_ref().unwrap().observed_at
                ),
            );
            list_name = "Projects";
            for project in &yard.projects {
                names.push((ListKey::Project(project.id.clone()), project.name.clone()));
            }
            if yard.projects.is_empty() {
                names.push((ListKey::Empty("No projects"), "No projects".into()));
            }
        } else {
            set_text(&self.heading, &model.host().label);
            list_name = "Yards";
            if let Some(snapshot) = &model.host().snapshot {
                set_text(
                    &self.detail,
                    &format!(
                        "Owner: {}\nYard {} · Veranda {}\n{} yards\nObserved: {}",
                        snapshot.owner.id,
                        snapshot.engine_version,
                        product_version(),
                        snapshot.owner.yards.len(),
                        snapshot.observed_at
                    ),
                );
                for yard in &snapshot.owner.yards {
                    let text = format!(
                        "{} — {} · {}{}",
                        yard.name,
                        yard.state,
                        yard.kind.label(),
                        yard.role
                            .as_ref()
                            .map_or_else(String::new, |role| format!(" · {}", role.label()))
                    );
                    names.push((ListKey::Yard(yard.key()), text));
                }
                if snapshot.owner.yards.is_empty() {
                    names.push((ListKey::Empty("No yards"), "No yards".into()));
                }
            } else {
                set_text(
                    &self.detail,
                    "Select this owner or Refresh to load its fleet.",
                );
            }
        }
        self.render_list(names);
        self.list_page.set_title(list_name);
        self.list_page.set_name(list_name);
        self.stack.set_visible_child_name(&model.selection.tab);
        drop(model);
        let details_rendered = self.render_details();
        self.render_operation();
        self.keep_focus(focus);
        self.rendering.set(false);
        self.observation_rendered(details_rendered);
    }

    fn render_navigation(&self, model: &Model, selection: &NavigationKey) {
        let follow = self.navigation_visibility.following();
        let mut texts = vec![];
        for host in &model.hosts {
            let key = (host.connection.clone(), None);
            texts.push((key, host.label.clone(), None, None));
            for yard in host
                .snapshot
                .iter()
                .flat_map(|snapshot| &snapshot.owner.yards)
            {
                let readiness = yard.readiness.as_ref().and_then(readiness_summary);
                texts.push((
                    (host.connection.clone(), Some(yard.key())),
                    readiness.as_ref().map_or_else(
                        || yard.name.clone(),
                        |readiness| format!("{} · {readiness}", yard.name),
                    ),
                    Some(format!("{} / {}", host.label, yard.name)),
                    readiness.map(|readiness| format!("Readiness: {readiness}")),
                ));
            }
        }
        let mut rows = self.rows.borrow_mut();
        let focused = self.navigation.focus_child();
        rows.update(
            &self.navigation,
            texts.iter().map(|(key, ..)| key.clone()).collect(),
            |(_, yard)| NavigationRow::new(yard.is_some()),
        );
        for ((_, row), (_, text, accessible, description)) in rows.iter().zip(texts) {
            row.set(&text, accessible.as_deref(), description);
        }
        let Some(row) = rows.get(selection).map(|row| row.row.clone()) else {
            return;
        };
        drop(rows);
        if self.navigation.selected_row().as_ref() != Some(&row) {
            self.navigation.select_row(Some(&row));
        }
        // A removed focused row hands its focus to the selection.
        if focused.is_some_and(|focused| focused.parent().is_none()) {
            row.grab_focus();
        }
        let changed = self.shown.replace(Some(selection.clone())).as_ref() != Some(selection);
        if changed || follow {
            self.navigation_visibility.reveal(&row);
        } else {
            self.navigation_visibility.leave();
        }
    }

    fn render_list(&self, names: Vec<(ListKey, String)>) {
        let mut rows = self.list_rows.borrow_mut();
        rows.update(
            &self.list,
            names.iter().map(|(key, _)| key.clone()).collect(),
            |key| {
                let ListKey::Project(id) = key else {
                    return ListRow::name("");
                };
                let weak = self.weak.borrow().clone();
                let id = id.clone();
                ListRow::project(Rc::new(move |kind| {
                    if let Some(view) = weak.upgrade() {
                        view.open_project(&id, kind);
                    }
                }))
            },
        );
        for ((_, row), (_, text)) in rows.iter().zip(&names) {
            row.set(text);
        }
    }

    fn render_remote_actions(&self, model: &Model) {
        // The worker holds one trust request at a time, so a removal excludes a flow.
        let idle = model.initialized
            && self.flow.borrow().is_none()
            && !self.removing.get()
            && !self.closing.get();
        self.add_remote.set_sensitive(idle);
        let available = idle && model.selection.connection_id.is_some();
        self.repair.set_sensitive(available);
        self.remove.set_sensitive(available);
        if model.host().host_key_changed() {
            self.repair.add_css_class("suggested-action");
        } else {
            self.repair.remove_css_class("suggested-action");
        }
    }

    /// Asks the native client what removing the selected connection would do.
    fn assess_removal(&self) {
        let model = self.model.borrow();
        let Some(connection) = model.selection.connection_id.clone() else {
            return;
        };
        if self.flow.borrow().is_some() || self.removing.get() {
            return;
        }
        if self.operation.borrow().as_ref().is_some_and(|operation| {
            operation.busy() && operation.scope.connection.as_ref() == Some(&connection)
        }) {
            self.status.set_text(
                "Finish or discard the current owner operation before removing this connection.",
            );
            return;
        }
        self.removing.set(true);
        self.render_remote_actions(&model);
        self.worker.borrow().assess_removal(connection);
    }
    fn review_removal(&self, connection: String, removal: veranda_lib::client::Removal) {
        let question = gtk::AlertDialog::builder()
            .modal(true)
            .message(format!("Remove {}?", removal.connection().destination))
            .detail(removal.consequences().join("\n"))
            .buttons(["Keep connection", "Remove"])
            .default_button(0)
            .cancel_button(0)
            .build();
        let weak = self.weak.borrow().clone();
        let token = removal.id().to_owned();
        question.choose(Some(&self.window), gio::Cancellable::NONE, move |answer| {
            let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) else {
                return;
            };
            view.worker
                .borrow()
                .remove(connection, token, answer == Ok(1));
        });
    }
    fn finish_removal(&self) {
        self.removing.set(false);
        self.render_remote_actions(&self.model.borrow());
    }

    /// An operation is submitted here, or an owner still runs one that this window no
    /// longer waits for.
    fn executing(&self) -> bool {
        self.operation
            .borrow()
            .as_ref()
            .is_some_and(Operation::submitted)
            || self.worker.borrow().executing()
    }
    /// Closing would end a running operation, so the user decides first.
    fn ask_to_close(&self) {
        if self.close_question.borrow().is_some() {
            return;
        }
        let question = gtk::AlertDialog::builder()
            .modal(true)
            .message("An owner operation is still running")
            .detail("Keep the window open to let it finish. Or cancel the operation: the window closes when the owner reports the outcome, which can take a few minutes.")
            .buttons(["Keep window open", "Cancel operation and close"])
            .default_button(0)
            .cancel_button(0)
            .build();
        let cancellable = gio::Cancellable::new();
        *self.close_question.borrow_mut() = Some(cancellable.clone());
        let weak = self.weak.borrow().clone();
        question.choose(Some(&self.window), Some(&cancellable), move |answer| {
            let Some(view) = weak.upgrade() else {
                return;
            };
            view.close_question.take();
            if answer == Ok(1) {
                view.close();
            }
        });
    }
    /// The window stays open to show an outcome that arrived during the question.
    fn withdraw_close_question(&self) {
        if self.close_question.borrow().is_none() || self.executing() {
            return;
        }
        let question = self.close_question.borrow().clone();
        if let Some(question) = question {
            question.cancel();
        }
    }
    fn close(&self) {
        if self.closing.replace(true) {
            return;
        }
        if let Some(observation) = &self.observation {
            observation.borrow_mut().close();
        }
        self.navigation_visibility.cancel();
        self.refresh.set_sensitive(false);
        self.add_remote.set_sensitive(false);
        self.repair.set_sensitive(false);
        self.remove.set_sensitive(false);
        self.remote_panel.set_sensitive(false);
        self.pages.operation.set_sensitive(false);
        if self.flow.borrow().is_some() {
            self.cancel_remote();
        }
        self.navigation.set_sensitive(false);
        self.status.set_text(if self.executing() {
            "Cancelling the operation. The window closes when the owner reports the outcome…"
        } else {
            "Closing connections…"
        });
        self.worker.borrow_mut().close();
    }

    fn open_remote(&self, repair: bool) {
        if self.flow.borrow().is_some() || self.removing.get() || !self.model.borrow().initialized {
            return;
        }
        let (id, destination) = if repair {
            let model = self.model.borrow();
            (
                model.selection.connection_id.clone(),
                model.host().label.clone(),
            )
        } else {
            (None, String::new())
        };
        if repair && id.is_none() {
            return;
        }
        let next = self
            .next_flow
            .get()
            .checked_add(1)
            .expect("flow counter exhausted");
        self.next_flow.set(next);
        *self.flow.borrow_mut() = Some(Flow::new(next, id));
        self.remote_title.set_text(if repair {
            "Repair host key"
        } else {
            "Connect remote host"
        });
        self.destination.set_text(&destination);
        self.destination.set_editable(!repair);
        self.destination.set_sensitive(true);
        self.remote_detail.set_text("Use the system SSH agent. Enter host or user@host, optionally :port. Verify the public fingerprint independently before accepting.");
        self.assess.set_sensitive(true);
        self.accept.set_visible(false);
        self.cancel.set_sensitive(true);
        if let Some(observation) = &self.observation {
            observation.borrow_mut().close();
        }
        self.remote_panel.set_visible(true);
        self.workspace_content.set_visible(false);
        self.navigation.set_sensitive(false);
        self.refresh.set_sensitive(false);
        self.add_remote.set_sensitive(false);
        self.repair.set_sensitive(false);
        self.remove.set_sensitive(false);
        self.destination.grab_focus();
    }

    fn assess_remote(&self) {
        let mut flow = self.flow.borrow_mut();
        let Some(flow) = flow.as_mut().filter(|flow| flow.phase == Phase::Entry) else {
            return;
        };
        flow.attempt = std::sync::Arc::new(veranda_lib::client::ConnectionAttempt::default());
        flow.review = None;
        flow.phase = Phase::Assessing;
        self.assess.set_sensitive(false);
        self.destination.set_sensitive(false);
        self.remote_detail
            .set_text("Assessing the public SSH host key…");
        self.worker.borrow().assess(
            flow.id,
            self.destination.text().to_string(),
            flow.repair.clone(),
            flow.attempt.clone(),
        );
    }

    fn accept_remote(&self) {
        let mut flow = self.flow.borrow_mut();
        let Some(flow) = flow.as_mut() else {
            return;
        };
        let Some(review) = flow.accept() else {
            return;
        };
        self.accept.set_sensitive(false);
        self.remote_detail.set_text("Connecting with the system SSH agent; verifying versions, capabilities and owner identity…");
        self.worker
            .borrow()
            .connect(flow.id, review, flow.attempt.clone());
    }

    fn cancel_remote(&self) {
        let mut flow = self.flow.borrow_mut();
        let Some(flow) = flow.as_mut().filter(|flow| flow.phase != Phase::Cancelling) else {
            return;
        };
        flow.phase = Phase::Cancelling;
        self.assess.set_sensitive(false);
        self.accept.set_sensitive(false);
        self.cancel.set_sensitive(false);
        self.remote_detail.set_text("Cancelling connection…");
        self.worker
            .borrow_mut()
            .cancel(flow.id, flow.attempt.clone());
    }

    fn finish_remote(&self) {
        self.flow.borrow_mut().take();
        self.remote_panel.set_visible(false);
        self.workspace_content.set_visible(true);
        self.navigation.set_sensitive(true);
        self.refresh.set_sensitive(true);
        self.render_remote_actions(&self.model.borrow());
    }

    fn read(&self, explicit: bool) {
        self.read_observed(explicit, false);
    }
    fn read_observed(&self, explicit: bool, retry: bool) {
        let model = self.model.borrow();
        let start = self
            .observation
            .as_ref()
            .map(|observation| observation.borrow_mut().request(&model, retry));
        let admitted = self.worker.borrow().read(
            model.generation,
            model.selection.connection_id.clone(),
            model.selection.yard_name.clone(),
            explicit,
        );
        if !admitted {
            if let (Some(observation), Some(start)) = (&self.observation, start) {
                observation.borrow_mut().refused(&start);
            }
        }
        if admitted {
            self.worker.borrow().details(
                model.generation,
                Scope {
                    connection: model.selection.connection_id.clone(),
                    yard: model.selection.yard_name.clone(),
                },
            );
            drop(model);
            let status = self.model.borrow_mut().reading();
            self.status.set_text(status);
        }
    }

    fn events(&self) {
        if !self.model.borrow().initialized {
            return;
        }
        for event in self.worker.borrow().take_operations() {
            if let Some(id) = &event.operation_id {
                let changed = self
                    .operation
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(|operation| {
                        operation.terminal(id, &event.state, event.message.as_deref().unwrap_or(""))
                    });
                if changed {
                    self.state.borrow_mut().outcome(id, &event.state);
                    self.save_state();
                    self.render_operation();
                } else if self.operation.borrow().as_ref().is_some_and(|operation| {
                    operation.operation_id.as_ref() == Some(id)
                        && matches!(
                            operation.phase,
                            OperationPhase::Running | OperationPhase::Cancelling
                        )
                }) {
                    self.pages.operation_text.set_text(&format!(
                        "{}: {}",
                        event.state,
                        event.message.as_deref().unwrap_or("")
                    ));
                }
            }
        }
        self.withdraw_close_question();
        let mut changed = false;
        let mut read = false;
        for (connection, available) in self.worker.borrow().take_events() {
            changed = true;
            read |= self.model.borrow_mut().invalidate(&connection, available);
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
}

fn store_root() -> Result<PathBuf, &'static str> {
    let root = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or("A user data directory is required.")?;
    if !root.is_absolute() {
        return Err("The user data directory must be absolute.");
    }
    Ok(root.join("subyard/veranda"))
}

fn activate(app: &Application, root: PathBuf, trace: Option<TraceView>) {
    build_ui(app, root, trace);
}
fn build_ui(app: &Application, root: PathBuf, trace: Option<TraceView>) {
    let observation = trace.as_ref().map(|trace| trace.observation.clone());
    if let Some(observation) = &observation {
        observation.activation();
    }
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }
    let worker_trace = observation.as_ref().and_then(|observation| {
        observation
            .worker_started()
            .map(|token| (observation.clone(), token))
    });
    let (worker, updates) = match &observation {
        Some(observation) => Worker::observed(root, observation.clone()),
        None => Worker::start(root),
    };
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Subyard Veranda")
        .default_width(1000)
        .default_height(680)
        .build();
    if let Some(trace) = &trace {
        trace.observe_native(&window);
    }
    let (shell, paint) = paint::shell(Orientation::Vertical, 0, observation.clone());
    let bar = gtk::Box::new(Orientation::Horizontal, 12);
    bar.set_margin_start(12);
    bar.set_margin_end(12);
    bar.set_margin_top(12);
    bar.set_margin_bottom(12);
    let title = gtk::Label::new(Some("Subyard Veranda"));
    title.set_hexpand(true);
    title.set_xalign(0.0);
    let refresh = gtk::Button::with_mnemonic("_Refresh");
    refresh.set_sensitive(false);
    bar.append(&title);
    let add_remote = gtk::Button::with_mnemonic("_Connect remote host");
    add_remote.set_sensitive(false);
    let repair = gtk::Button::with_mnemonic("Repair host _key");
    repair.set_sensitive(false);
    let remove = gtk::Button::with_mnemonic("Remove connec_tion");
    remove.set_sensitive(false);
    bar.append(&remove);
    bar.append(&repair);
    bar.append(&refresh);
    shell.append(&bar);
    let remote_panel = gtk::Box::new(Orientation::Vertical, 8);
    remote_panel.set_margin_start(24);
    remote_panel.set_margin_end(24);
    remote_panel.set_margin_bottom(16);
    let remote_title = gtk::Label::new(None);
    remote_title.set_xalign(0.0);
    remote_title.add_css_class("title-2");
    let destination = gtk::Entry::builder()
        .placeholder_text("user@host:port")
        .max_length(320)
        .build();
    destination.update_property(&[gtk::accessible::Property::Label("Remote SSH destination")]);
    let remote_detail = gtk::Label::new(None);
    remote_detail.set_xalign(0.0);
    remote_detail.set_wrap(true);
    remote_detail.set_selectable(true);
    let actions = gtk::Box::new(Orientation::Horizontal, 12);
    let assess = gtk::Button::with_mnemonic("_Review host key");
    let accept = gtk::Button::with_mnemonic("_Accept and connect");
    let cancel = gtk::Button::with_mnemonic("Ca_ncel");
    actions.append(&assess);
    actions.append(&accept);
    actions.append(&cancel);
    remote_panel.append(&remote_title);
    remote_panel.append(&destination);
    remote_panel.append(&remote_detail);
    remote_panel.append(&actions);
    remote_panel.set_visible(false);
    let body = gtk::Paned::new(Orientation::Horizontal);
    let navigation = gtk::ListBox::new();
    navigation.set_selection_mode(gtk::SelectionMode::Single);
    navigation.set_sensitive(false);
    navigation.update_property(&[gtk::accessible::Property::Label("Owner hosts and yards")]);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&navigation)
        .min_content_width(240)
        .build();
    let navigator = gtk::Box::new(Orientation::Vertical, 12);
    scroll.set_vexpand(true);
    navigator.append(&scroll);
    navigator.append(&add_remote);
    body.set_start_child(Some(&navigator));
    body.set_resize_start_child(false);
    let workspace = gtk::Box::new(Orientation::Vertical, 16);
    workspace.set_margin_start(24);
    workspace.set_margin_end(24);
    workspace.set_margin_top(16);
    workspace.set_margin_bottom(16);
    let heading = gtk::Label::new(Some("Local owner"));
    heading.set_xalign(0.0);
    heading.add_css_class("title-1");
    let status = gtk::Label::new(Some("Connecting…"));
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.set_selectable(true);
    let stack = gtk::Stack::new();
    stack.set_sensitive(false);
    stack.set_vexpand(true);
    let switcher = gtk::StackSwitcher::builder()
        .stack(&stack)
        .halign(gtk::Align::Start)
        .build();
    switcher.set_sensitive(false);
    let detail = gtk::Label::new(None);
    detail.set_xalign(0.0);
    detail.set_yalign(0.0);
    detail.set_wrap(true);
    detail.set_selectable(true);
    let overview = gtk::Box::new(Orientation::Vertical, 12);
    overview.append(&detail);
    stack.add_titled(&overview, Some("Overview"), "Overview");
    let list = gtk::Box::new(Orientation::Vertical, 12);
    // A scrollable workspace keeps arbitrarily long typed names visible.
    let list_content = gtk::Box::new(Orientation::Vertical, 12);
    list_content.append(&list);
    let list_scroll = gtk::ScrolledWindow::builder().child(&list_content).build();
    let list_page = stack.add_titled(&list_scroll, Some("Yards"), "Yards");
    let pages = pages::Pages::new(&stack);
    list_content.append(&pages.creation);
    overview.append(&pages.actions);
    let workspace_content = gtk::Box::new(Orientation::Vertical, 16);
    workspace_content.set_vexpand(true);
    workspace_content.append(&heading);
    workspace_content.append(&status);
    workspace_content.append(&switcher);
    workspace_content.append(&pages.operation);
    workspace_content.append(&stack);
    workspace.append(&workspace_content);
    workspace.append(&remote_panel);
    body.set_end_child(Some(&workspace));
    body.set_vexpand(true);
    shell.append(&body);
    window.set_child(Some(&shell));
    let view = Rc::new(View {
        observation: trace.map(|trace| RefCell::new(trace.coordinator())),
        paint,
        pages,
        weak: RefCell::new(Weak::new()),
        details: RefCell::new(None),
        state: RefCell::new(AppState::default()),
        state_writable: Cell::new(false),
        state_revision: Cell::new(0),
        operation: RefCell::new(None),
        next_request: Cell::new(0),
        window: window.clone(),
        navigation_visibility: navigation::Visibility::new(&navigation, &scroll),
        navigation,
        heading,
        status,
        detail,
        list,
        list_page,
        stack,
        switcher,
        refresh,
        add_remote,
        repair,
        remove,
        remote_panel,
        workspace_content,
        destination,
        remote_title,
        remote_detail,
        assess,
        accept,
        cancel,
        flow: RefCell::new(None),
        next_flow: Cell::new(0),
        rows: RefCell::default(),
        list_rows: RefCell::default(),
        outcome_rows: RefCell::default(),
        shown: RefCell::new(None),
        lost_focus: glib::WeakRef::new(),
        plan_focus: glib::WeakRef::new(),
        close_question: RefCell::new(None),
        removing: Cell::new(false),
        model: RefCell::new(Model::new(vec![])),
        worker: RefCell::new(worker),
        rendering: Cell::new(false),
        closing: Cell::new(false),
        closed: Cell::new(false),
    });
    *view.weak.borrow_mut() = Rc::downgrade(&view);
    if let Some(paint) = &view.paint {
        let weak = Rc::downgrade(&view);
        paint.snapshot_ready(Rc::new(move || {
            weak.upgrade().is_some_and(|view| {
                !view.closing.get()
                    && view.navigation_visibility.snapshot_ready()
                    && view
                        .observation
                        .as_ref()
                        .is_some_and(|observation| observation.borrow().snapshot_ready())
            })
        }));
    }
    let weak = Rc::downgrade(&view);
    view.pages.execute.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade() {
            view.execute_operation();
        }
    });
    let weak = Rc::downgrade(&view);
    view.pages.discard.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade() {
            view.discard_operation();
        }
    });
    let weak = Rc::downgrade(&view);
    view.pages.cancel.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade() {
            view.cancel_operation();
        }
    });
    let weak = Rc::downgrade(&view);
    view.add_remote.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
            view.open_remote(false);
        }
    });
    let weak = Rc::downgrade(&view);
    view.repair.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
            view.open_remote(true);
        }
    });
    let weak = Rc::downgrade(&view);
    view.remove.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
            view.assess_removal();
        }
    });
    let weak = Rc::downgrade(&view);
    view.assess.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
            view.assess_remote();
        }
    });
    let weak = Rc::downgrade(&view);
    view.destination.connect_activate(move |_| {
        if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
            view.assess_remote();
        }
    });
    let weak = Rc::downgrade(&view);
    view.accept.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
            view.accept_remote();
        }
    });
    let weak = Rc::downgrade(&view);
    view.cancel.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
            view.cancel_remote();
        }
    });
    let weak = Rc::downgrade(&view);
    view.navigation.connect_row_selected(move |_, row| {
        let Some(view) = weak
            .upgrade()
            .filter(|view| !view.rendering.get() && !view.closing.get())
        else {
            return;
        };
        let Some((connection, yard)) =
            row.and_then(|row| view.rows.borrow().key(row.index() as usize).cloned())
        else {
            return;
        };
        // The row stands for a yard, not for whichever yard has its name now.
        let yard = match yard {
            None => None,
            Some(key) => match view.model.borrow().yard_name(&connection, &key) {
                Some(name) => Some(name),
                None => return,
            },
        };
        let selection_start = view.observation.as_ref().map(|observation| {
            observation.borrow_mut().selection_start(
                &view.model.borrow(),
                Scope {
                    connection: connection.clone(),
                    yard: yard.clone(),
                },
            )
        });
        let needs_read = view.model.borrow_mut().select(connection, yard);
        if let (Some(observation), Some(start)) = (&view.observation, selection_start) {
            observation
                .borrow_mut()
                .selected(&view.model.borrow(), start);
        }
        view.worker
            .borrow()
            .save(view.model.borrow().selection.clone());
        view.render();
        if needs_read {
            view.read(true);
        } else {
            view.request_details();
        }
    });
    let weak = Rc::downgrade(&view);
    view.refresh.connect_clicked(move |_| {
        if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
            view.read(true);
        }
    });
    let weak = Rc::downgrade(&view);
    view.stack.connect_visible_child_name_notify(move |stack| {
        let Some(view) = weak.upgrade().filter(|view| {
            !view.rendering.get() && !view.closing.get() && view.model.borrow().initialized
        }) else {
            return;
        };
        if let Some(tab) = stack.visible_child_name() {
            if view.model.borrow_mut().select_tab(tab.to_string()) {
                if let Some(observation) = &view.observation {
                    observation.borrow_mut().changed(&view.model.borrow());
                }
                view.worker
                    .borrow()
                    .save(view.model.borrow().selection.clone());
            }
        }
    });
    let weak = Rc::downgrade(&view);
    window.connect_close_request(move |_| {
        let Some(view) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        if view.closed.get() {
            return glib::Propagation::Proceed;
        }
        if !view.closing.get() && view.executing() {
            view.ask_to_close();
        } else {
            view.close();
        }
        glib::Propagation::Stop
    });
    glib::spawn_future_local(async move {
        while let Ok(update) = updates.recv().await {
            if matches!(update, Update::Closed) {
                if let Some((observation, token)) = &worker_trace {
                    observation.worker_closed(*token);
                }
                view.closed.set(true);
                view.window.close();
                break;
            }
            if view.closing.get() {
                if let Some(coordinator) = &view.observation {
                    match update {
                        Update::Fleet { observation, .. } | Update::Details { observation, .. } => {
                            coordinator.borrow().discard(observation)
                        }
                        _ => {}
                    }
                }
                continue;
            }
            // A full notification channel can contain command replies. Drain
            // the latest event state on every wake so the final state survives.
            view.events();
            match update {
                Update::Initialized {
                    connections,
                    selection,
                    local,
                    remote,
                    preference_error,
                    state,
                } => {
                    if view.model.borrow().initialized {
                        continue;
                    }
                    match state {
                        Ok(state) => {
                            *view.state.borrow_mut() = state;
                            view.state_writable.set(true);
                        }
                        Err(error) => {
                            view.pages.operation.set_visible(true);
                            view.pages.operation_text.set_text(&error.summary());
                        }
                    }
                    let mut model = Model::new(connections);
                    model.update(&None, local);
                    if let Some((connection, result)) = remote {
                        model.update(&connection, result);
                    }
                    model.initialize(selection.map(|selection| *selection));
                    *view.model.borrow_mut() = model;
                    view.events();
                    view.navigation.set_sensitive(true);
                    view.stack.set_sensitive(true);
                    view.switcher.set_sensitive(true);
                    view.refresh.set_sensitive(true);
                    view.render();
                    view.request_details();
                    if let Some(error) = preference_error {
                        view.status.set_text(&error.summary());
                    }
                }
                Update::Fleet {
                    generation,
                    connection,
                    invalidation,
                    result,
                    observation,
                } => {
                    let success = result.is_ok();
                    let returned_owner = view
                        .observation
                        .as_ref()
                        .filter(|coordinator| coordinator.borrow().collects_sources())
                        .and_then(|_| result.as_ref().ok().map(|fleet| fleet.owner.id.clone()));
                    let current = view
                        .worker
                        .borrow()
                        .read_is_current(&connection, invalidation);
                    let action = view.model.borrow_mut().read_complete(
                        generation,
                        &connection,
                        current,
                        result,
                    );
                    if let Some(coordinator) = &view.observation {
                        coordinator.borrow_mut().fleet_identified(
                            &view.model.borrow(),
                            subyard_veranda::view_observation::FleetAcceptance {
                                generation,
                                connection: &connection,
                                current,
                                action: &action,
                            },
                            invalidation,
                            success,
                            returned_owner.as_deref(),
                            observation,
                        );
                    }
                    match action {
                        ReadAction::Applied => {
                            view.render();
                            view.request_details();
                        }
                        ReadAction::Retry => view.read_observed(false, true),
                        ReadAction::Ignored => {}
                    }
                }
                Update::Saved { selection, result } => {
                    if selection == view.model.borrow().selection {
                        if let Err(error) = result {
                            view.status.set_text(&error.summary());
                        }
                    }
                }
                Update::Reviewed { id, result } => {
                    let current = view
                        .flow
                        .borrow()
                        .as_ref()
                        .is_some_and(|flow| flow.accepts(id, Phase::Assessing));
                    if !current {
                        continue;
                    }
                    match result {
                        Ok(review) => {
                            let previous = review
                                .previous_fingerprint()
                                .map(|fp| format!("Previous fingerprint: {fp}\n"))
                                .unwrap_or_default();
                            view.remote_detail.set_text(&format!(
                                "{}\n{}Fingerprint: {}\n{}",
                                review.destination(),
                                previous,
                                review.fingerprint(),
                                review.consequences().join("\n")
                            ));
                            view.accept.set_label(if review.confirmation() == "never" {
                                "_Connect"
                            } else {
                                "_Accept and connect"
                            });
                            if view
                                .flow
                                .borrow_mut()
                                .as_mut()
                                .unwrap()
                                .reviewed(id, review)
                            {
                                view.accept.set_visible(true);
                                view.accept.set_sensitive(true);
                                view.accept.grab_focus();
                            } else {
                                view.remote_detail.set_text("The trust assessment has unsupported confirmation metadata. Cancel and try again.");
                            }
                        }
                        Err(error) => {
                            view.remote_detail.set_text(&error.summary());
                            view.flow.borrow_mut().as_mut().unwrap().phase = Phase::Entry;
                            view.destination.set_sensitive(true);
                            view.assess.set_sensitive(true);
                        }
                    }
                }
                Update::Connected { id, result } => {
                    let current = view.flow.borrow().as_ref().is_some_and(|flow| {
                        flow.id == id && matches!(flow.phase, Phase::Connecting | Phase::Cancelling)
                    });
                    if !current {
                        continue;
                    }
                    match result {
                        Ok(connection) => {
                            view.model.borrow_mut().connected(connection);
                            view.worker
                                .borrow()
                                .save(view.model.borrow().selection.clone());
                            let finish =
                                view.flow.borrow().as_ref().unwrap().finish_on_connected(id);
                            if finish {
                                view.finish_remote();
                            } else {
                                view.remote_detail.set_text(
                                    "The connection was registered. Finishing connection cleanup…",
                                );
                            }
                            view.render();
                            view.read(true);
                        }
                        Err(error) => {
                            if view.flow.borrow().as_ref().unwrap().phase == Phase::Cancelling {
                                continue;
                            }
                            view.remote_detail.set_text(&error.summary());
                            view.flow.borrow_mut().as_mut().unwrap().phase = Phase::Entry;
                            view.destination.set_sensitive(true);
                            view.assess.set_sensitive(true);
                            view.accept.set_visible(false);
                        }
                    }
                }
                Update::Cancelled { id } => {
                    if view
                        .flow
                        .borrow()
                        .as_ref()
                        .is_some_and(|flow| flow.accepts(id, Phase::Cancelling))
                    {
                        view.finish_remote();
                    }
                }
                Update::RemovalAssessed { connection, result } => match result {
                    Ok(removal) => view.review_removal(connection, removal),
                    Err(error) => {
                        view.finish_removal();
                        view.status.set_text(&error.summary());
                    }
                },
                Update::RemovalDeclined => view.finish_removal(),
                Update::Removed { connection, result } => {
                    view.finish_removal();
                    if let Err(error) = result {
                        view.status.set_text(&error.summary());
                        continue;
                    }
                    view.state.borrow_mut().forget_drafts(&connection);
                    view.save_state();
                    let read = view.model.borrow_mut().removed(&connection);
                    if read.is_some() {
                        view.worker
                            .borrow()
                            .save(view.model.borrow().selection.clone());
                    }
                    view.render();
                    if view.focus().is_none() {
                        if let Some(row) = view.navigation.selected_row() {
                            row.grab_focus();
                        }
                    }
                    if read == Some(true) {
                        view.read(true);
                    }
                }
                Update::Details {
                    generation,
                    scope,
                    invalidation,
                    result,
                    observation,
                } => {
                    if view.current(generation, &scope) {
                        match result {
                            Ok(details)
                                if view
                                    .worker
                                    .borrow()
                                    .read_is_current(&scope.connection, invalidation) =>
                            {
                                if let Some(coordinator) = &view.observation {
                                    coordinator.borrow_mut().details(
                                        &view.model.borrow(),
                                        generation,
                                        &scope,
                                        invalidation,
                                        Parts::details(&details),
                                        observation,
                                    );
                                }
                                *view.details.borrow_mut() =
                                    Some((generation, scope, invalidation, details));
                                view.render();
                            }
                            Ok(_) => {
                                if let Some(coordinator) = &view.observation {
                                    coordinator.borrow_mut().deferred(observation);
                                }
                                view.request_details();
                            }
                            Err(error) => {
                                if let Some(coordinator) = &view.observation {
                                    coordinator
                                        .borrow_mut()
                                        .details_failed(&view.model.borrow(), observation);
                                }
                                *view.details.borrow_mut() = None;
                                let details_rendered = view.render_details();
                                view.status.set_text(&error.summary());
                                view.observation_rendered(details_rendered);
                            }
                        }
                    } else if let Some(coordinator) = &view.observation {
                        coordinator.borrow().discard(observation);
                    }
                }
                Update::StateSaved {
                    revision: _,
                    result,
                } => {
                    if let Err(error) = result {
                        if !veranda_lib::client::retryable_not_submitted(&error) {
                            view.state_writable.set(false);
                        }
                        view.status.set_text(&error.summary());
                        view.render_operation();
                    }
                }
                Update::Planned { request, result } => {
                    let mut operations = view.operation.borrow_mut();
                    if let Some(operation) = operations.as_mut().filter(|operation| {
                        operation.request == request && operation.phase == OperationPhase::Planning
                    }) {
                        match result {
                            Ok(plan) => {
                                operation.reviewed(request, plan);
                            }
                            Err(error) => {
                                operation.phase = OperationPhase::Finished;
                                operation.text = error.summary();
                            }
                        }
                    }
                    let discard = operations.as_ref().is_some_and(Operation::pending_discard);
                    drop(operations);
                    if discard {
                        view.discard_operation();
                    }
                    view.render_operation();
                    // The review takes focus only if the user stayed where the plan was
                    // requested. Its text does, never a button, so that it is read out
                    // and no key press acts on it by accident.
                    let reviewing = view
                        .operation
                        .borrow()
                        .as_ref()
                        .is_some_and(|op| op.phase == OperationPhase::Review);
                    let focus = view.focus();
                    if reviewing && (focus.is_none() || focus == view.plan_focus.upgrade()) {
                        view.focus_review();
                    }
                }
                Update::Executed { request, result } => {
                    let mut operations = view.operation.borrow_mut();
                    if let Some(operation) = operations
                        .as_mut()
                        .filter(|op| op.request == request && op.phase == OperationPhase::Starting)
                    {
                        match result {
                            Ok(id) => {
                                operation.execution_started(id);
                            }
                            Err(proof) => {
                                if let Some(id) = &operation.operation_id {
                                    view.state.borrow_mut().not_submitted(id, &proof);
                                    view.save_state();
                                }
                                operation.execution_not_submitted(&proof.0);
                            }
                        }
                    }
                    drop(operations);
                    view.render_operation();
                    view.withdraw_close_question();
                }
                Update::Discarded { request, result } => {
                    if let Some(operation) = view.operation.borrow_mut().as_mut().filter(|op| {
                        op.request == request && op.phase == OperationPhase::Discarding
                    }) {
                        operation.phase = OperationPhase::Finished;
                        operation.text = match result {
                            Ok(()) => "Plan discarded. Prepare a fresh plan to continue.".into(),
                            Err(error) => error.summary(),
                        };
                    }
                    view.render_operation();
                }
                Update::OperationCancelled { request, result } => {
                    if let Some(operation) = view.operation.borrow_mut().as_mut().filter(|op| {
                        op.request == request && op.phase == OperationPhase::Cancelling
                    }) {
                        operation.text = match result {
                            Ok(()) => {
                                "Cancellation requested. Waiting for the owner outcome…".into()
                            }
                            Err(error) => {
                                format!("{} · Waiting for the owner outcome.", error.summary())
                            }
                        };
                    }
                    view.render_operation();
                }
                Update::Launched {
                    generation,
                    scope,
                    copy,
                    result,
                } => {
                    if view.current(generation, &scope) {
                        match result {
                            Ok(command) if copy => {
                                view.window.clipboard().set_text(&command);
                                view.status.set_text("Shell command copied.");
                            }
                            Ok(_) => view.status.set_text("Session opened."),
                            Err(error) => view.status.set_text(&error.summary()),
                        }
                    }
                }
                Update::Events => {}
                Update::Closed => unreachable!(),
            }
        }
    });
    window.present();
}

enum Startup {
    Version,
    Run(Option<TraceRun>),
    Unknown,
}
#[cfg(test)]
fn startup(
    args: impl Iterator<Item = std::ffi::OsString>,
    output: impl FnOnce() -> Option<std::ffi::OsString>,
) -> Startup {
    startup_with_config(args, output, || None)
}
#[cfg(test)]
fn startup_with_config(
    args: impl Iterator<Item = std::ffi::OsString>,
    output: impl FnOnce() -> Option<std::ffi::OsString>,
    config: impl FnOnce() -> Option<std::ffi::OsString>,
) -> Startup {
    startup_with_options(args, output, config, || None)
}
fn startup_with_options(
    args: impl Iterator<Item = std::ffi::OsString>,
    output: impl FnOnce() -> Option<std::ffi::OsString>,
    config: impl FnOnce() -> Option<std::ffi::OsString>,
    resources: impl FnOnce() -> Option<std::ffi::OsString>,
) -> Startup {
    if args.eq([std::ffi::OsString::from("--version")]) {
        Startup::Version
    } else {
        match output() {
            None => Startup::Run(None),
            Some(output) => match (config(), resources()) {
                (None, None) => Startup::Run(TraceRun::configured(Some(output))),
                (Some(_), Some(_)) => Startup::Unknown,
                (None, Some(config)) => match TraceRun::configured_observation(output, config) {
                    Ok(run) => Startup::Run(Some(run)),
                    Err(_) => Startup::Unknown,
                },
                (Some(config), None) => match TraceRun::configured_runtime(output, config) {
                    Ok(run) => Startup::Run(Some(run)),
                    Err(_) => Startup::Unknown,
                },
            },
        }
    }
}
fn main() -> glib::ExitCode {
    // Package verification must not initialize GTK, owner I/O or app-local state.
    let trace = match startup_with_options(
        std::env::args_os().skip(1),
        || std::env::var_os(ENV_NAME),
        || std::env::var_os(CORRELATION_ENV),
        || std::env::var_os(OBSERVATION_ENV),
    ) {
        Startup::Version => {
            println!("Subyard Veranda {}", product_version());
            return glib::ExitCode::SUCCESS;
        }
        Startup::Run(trace) => trace,
        Startup::Unknown => {
            eprintln!("Veranda trace: UNKNOWN");
            None
        }
    };
    let root = match store_root() {
        Ok(root) => root,
        Err(message) => {
            eprintln!("{message}");
            return glib::ExitCode::FAILURE;
        }
    };
    let app = Application::builder()
        .application_id("org.subyard.Veranda")
        .build();
    let observation = trace.as_ref().map(TraceRun::view);
    app.connect_activate(move |app| activate(app, root.clone(), observation.clone()));
    let code = app.run();
    if let Some(trace) = trace {
        if trace.finish(code == glib::ExitCode::SUCCESS).is_err() {
            eprintln!("Veranda trace: UNKNOWN");
        }
    }
    code
}

#[cfg(all(test, target_os = "linux"))]
mod window_tests;

#[cfg(test)]
mod startup_tests {
    use super::*;
    #[test]
    fn version_returns_before_opt_in_lookup_or_any_ui_store_or_owner_work() {
        assert!(matches!(
            startup(
                [std::ffi::OsString::from("--version")].into_iter(),
                || panic!("version must not read trace environment")
            ),
            Startup::Version
        ));
    }
    #[test]
    fn unset_opt_in_keeps_the_existing_unobserved_startup() {
        let reads = Cell::new(0);
        assert!(matches!(
            startup(std::iter::empty(), || {
                reads.set(reads.get() + 1);
                None
            }),
            Startup::Run(None)
        ));
        assert_eq!(reads.get(), 1);
        assert!(matches!(
            startup(["--version".into(), "other".into()].into_iter(), || None),
            Startup::Run(None)
        ));
    }
    #[test]
    fn runtime_config_lookup_is_lazy_and_version_precedes_both_lookups() {
        assert!(matches!(
            startup_with_config(
                ["--version".into()].into_iter(),
                || panic!("trace lookup"),
                || panic!("config lookup")
            ),
            Startup::Version
        ));
        assert!(matches!(
            startup_with_config(
                std::iter::empty(),
                || None,
                || panic!("no config lookup without trace")
            ),
            Startup::Run(None)
        ));
        assert!(matches!(
            startup_with_config(
                std::iter::empty(),
                || Some("/missing/trace".into()),
                || Some("/missing/config".into())
            ),
            Startup::Unknown
        ));
    }
    #[test]
    fn usage_options_preserve_version_default_and_refuse_ambiguous_requests() {
        assert!(matches!(
            startup_with_options(
                ["--version".into()].into_iter(),
                || panic!(),
                || panic!(),
                || panic!()
            ),
            Startup::Version
        ));
        assert!(matches!(
            startup_with_options(std::iter::empty(), || None, || panic!(), || panic!()),
            Startup::Run(None)
        ));
        assert!(matches!(
            startup_with_options(
                std::iter::empty(),
                || Some("/unused".into()),
                || Some("/legacy".into()),
                || Some("/usage".into())
            ),
            Startup::Unknown
        ));
        assert!(matches!(
            startup_with_options(
                std::iter::empty(),
                || Some("/unused".into()),
                || None,
                || Some("/absent".into())
            ),
            Startup::Unknown
        ));
    }
}
