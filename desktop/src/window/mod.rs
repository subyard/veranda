//! The window: its frame, what it shows and how it follows the worker.
mod connect;
mod operations;
use crate::rows::{
    allow, set_text, ListKey, ListRow, NavigationKey, NavigationRow, OutcomeRow, Rows,
};
use adw::prelude::*;
use adw::{Application, ApplicationWindow};
use gtk::Orientation;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use subyard_veranda::model::{Model, ReadAction};
use subyard_veranda::operation::{Operation, Phase as OperationPhase, OWNER_BUSY_EXECUTE};
use subyard_veranda::presentation::{readiness_detail, readiness_summary, Gate};
use subyard_veranda::probe::Probe;
use subyard_veranda::profiles::ProfileForm;
use subyard_veranda::remote::{Flow, Phase};
use subyard_veranda::state::{AppState, OperationNote, Scope, StateKey};
use subyard_veranda::worker::{Details, OwnerCommand};
use subyard_veranda::worker::{Update, Worker};
use veranda_lib::client::product_version;
use veranda_lib::functions::Function;
use veranda_lib::local_fleet::LocalYard;

struct Window {
    probe: Probe,
    pages: crate::pages::Pages,
    weak: RefCell<Weak<Window>>,
    details: RefCell<Option<(u64, Scope, u64, Details)>>,
    state: RefCell<AppState>,
    state_writable: Cell<bool>,
    state_revision: Cell<u64>,
    operation: RefCell<Option<Operation>>,
    next_request: Cell<u64>,
    window: ApplicationWindow,
    navigation: gtk::ListBox,
    navigation_visibility: crate::navigation::Visibility,
    heading: gtk::Label,
    status: gtk::Label,
    /// In place of every page of a host whose Subyard is not admitted.
    refused: crate::placeholder::Placeholder,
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

impl Window {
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

    /// Brings the profile drafts in line with fresh details, so that settled ones end.
    /// Returns what to tell the user about it.
    fn settle_profiles(&self, details: &Details) -> Option<&'static str> {
        let (Details::Yard(details), Some(key), true) = (
            details,
            self.model.borrow().state_key(),
            self.state_writable.get(),
        ) else {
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
        (converted == Some(false)).then_some("There are too many unsaved drafts to keep the earlier profile selection. Select the profiles again.")
    }

    fn callback(&self) -> crate::pages::Callback {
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

    fn render_details(&self) {
        let focus = self.focus();
        let rendered = self.render_pages();
        self.render_project_actions(rendered);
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

    /// Sessions of projects use owner descriptors; the rows contain names only.
    fn render_project_actions(&self, enabled: bool) {
        let model = self.model.borrow();
        let Some(snapshot) = &model.host().snapshot else {
            return;
        };
        let ready = enabled && self.flow.borrow().is_none();
        let gate = Gate::new(&snapshot.subyard, Function::Sessions, ready);
        for (_, row) in self.list_rows.borrow().iter() {
            row.set_actions(&gate);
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
                crate::pages::PageContext {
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
            let model = self.model.borrow();
            self.pages.unavailable(
                &self.stack,
                generation,
                &scope,
                "Details unavailable. Select an available owner or Refresh.",
                self.state_writable.get(),
                model.host().snapshot.as_ref().map(|read| &read.subyard),
            );
            if let Some(snapshot) = &model.host().snapshot {
                self.pages.render_actions(
                    &scope,
                    &snapshot.subyard,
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

    fn render(&self) {
        self.rendering.set(true);
        let focus = self.focus();
        let model = self.model.borrow();
        let selection = (
            model.selection.connection_id.clone(),
            model.yard().map(LocalYard::key),
        );
        self.probe.view_shown(model.generation, &selection);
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
        // Each assignment rebuilds the tab's label, even with an equal text.
        if self.list_page.name().as_deref() != Some(list_name) {
            self.list_page.set_title(list_name);
            self.list_page.set_name(list_name);
        }
        self.stack.set_visible_child_name(&model.selection.tab);
        let refused = model.host().refused().map(|answer| answer.text.as_str());
        self.refused.show(refused);
        self.switcher.set_visible(refused.is_none());
        self.stack.set_visible(refused.is_none());
        drop(model);
        self.render_details();
        self.render_operation();
        self.keep_focus(focus);
        self.rendering.set(false);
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
            // Keeps the scroll position that the user chose.
            self.navigation_visibility.cancel();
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

    fn read(&self, explicit: bool) {
        let model = self.model.borrow();
        let admitted = self.worker.borrow().read(
            model.generation,
            model.selection.connection_id.clone(),
            model.selection.yard_name.clone(),
            explicit,
        );
        if admitted {
            // The details are requested once this read is applied.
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
        if self.withdraw_review() {
            self.render_operation();
        }
        let mut changed = false;
        let mut read = false;
        for (connection, available) in self.worker.borrow().take_events() {
            changed = true;
            read |= self.model.borrow_mut().invalidate(&connection, available);
            if self.model.borrow().selection.connection_id != connection {
                self.probe.event_discarded(&connection);
            }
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
                    Ok(state) => {
                        *self.state.borrow_mut() = state;
                        self.state_writable.set(true);
                    }
                    Err(error) => {
                        self.pages.operation.set_visible(true);
                        self.pages.operation_text.set_text(&error.summary());
                    }
                }
                let mut model = Model::new(connections);
                model.update(&None, *local);
                if let Some((connection, result)) = remote.map(|remote| *remote) {
                    model.update(&connection, result);
                }
                model.initialize(selection.map(|selection| *selection));
                *self.model.borrow_mut() = model;
                self.events();
                self.navigation.set_sensitive(true);
                self.stack.set_sensitive(true);
                self.switcher.set_sensitive(true);
                self.refresh.set_sensitive(true);
                self.render();
                self.request_details();
                if let Some(error) = preference_error {
                    self.status.set_text(&error.summary());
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
            Update::Saved { selection, result } => {
                if selection == self.model.borrow().selection {
                    if let Err(error) = result {
                        self.status.set_text(&error.summary());
                    }
                }
            }
            Update::Details {
                generation,
                scope,
                invalidation,
                result,
            } => {
                if self.current(generation, &scope) {
                    match result {
                        Ok(details)
                            if self
                                .worker
                                .borrow()
                                .read_is_current(&scope.connection, invalidation) =>
                        {
                            let notice = self.settle_profiles(&details);
                            *self.details.borrow_mut() =
                                Some((generation, scope, invalidation, details));
                            self.render();
                            if let Some(notice) = notice {
                                self.status.set_text(notice);
                            }
                        }
                        Ok(_) => {
                            self.request_details();
                        }
                        Err(error) => {
                            *self.details.borrow_mut() = None;
                            self.render_details();
                            self.status.set_text(&error.summary());
                        }
                    }
                }
            }
            Update::StateSaved {
                revision: _,
                result,
            } => {
                if let Err(error) = result {
                    if !veranda_lib::client::retryable_not_submitted(&error) {
                        self.state_writable.set(false);
                    }
                    self.status.set_text(&error.summary());
                    self.render_operation();
                }
            }
            Update::Events => {}
            Update::Closed => unreachable!(),
            Update::Planned { .. }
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

pub fn build_ui(app: &Application, root: PathBuf, probe: Probe) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }
    let (worker, updates) = Worker::start(root, probe.clone());
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Subyard Veranda")
        .default_width(1000)
        .default_height(680)
        .build();
    probe.attach(window.upcast_ref());
    let shell = gtk::Box::new(Orientation::Vertical, 0);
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
    let heading = gtk::Label::new(Some("This computer"));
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
    let pages = crate::pages::Pages::new(&stack);
    list_content.append(&pages.creation.root);
    overview.append(&pages.actions);
    let workspace_content = gtk::Box::new(Orientation::Vertical, 16);
    workspace_content.set_vexpand(true);
    workspace_content.append(&heading);
    workspace_content.append(&status);
    let refused = crate::placeholder::Placeholder::new();
    workspace_content.append(&refused.label);
    workspace_content.append(&switcher);
    workspace_content.append(&pages.operation);
    workspace_content.append(&stack);
    workspace.append(&workspace_content);
    workspace.append(&remote_panel);
    body.set_end_child(Some(&workspace));
    body.set_vexpand(true);
    shell.append(&body);
    let frame = adw::ToolbarView::new();
    frame.add_top_bar(&adw::HeaderBar::new());
    frame.set_content(Some(&shell));
    window.set_content(Some(&frame));
    let view = Rc::new(Window {
        probe,
        pages,
        weak: RefCell::new(Weak::new()),
        details: RefCell::new(None),
        state: RefCell::new(AppState::default()),
        state_writable: Cell::new(false),
        state_revision: Cell::new(0),
        operation: RefCell::new(None),
        next_request: Cell::new(0),
        window: window.clone(),
        navigation_visibility: crate::navigation::Visibility::new(&navigation, &scroll),
        navigation,
        heading,
        status,
        refused,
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
        let scope = Scope {
            connection: connection.clone(),
            yard: yard.clone(),
        };
        view.probe.selection_started(&scope);
        let needs_read = view.model.borrow_mut().select(connection, yard);
        view.worker
            .borrow()
            .save(view.model.borrow().selection.clone());
        view.render();
        let shown = view.scope() == scope && view.model.borrow().host().snapshot.is_some();
        view.probe.selection_finished(&scope, shown);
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
        }
    });
    window.present();
}
