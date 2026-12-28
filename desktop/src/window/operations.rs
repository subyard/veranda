//! One operation at a time: its plan, its run and its outcome.
use super::*;
use std::time::{Duration, Instant};
use subyard_veranda::operation::{causes, unknown_bar, Ask, Button, Closed};

/// Shown where nothing can be saved, so that no edit and no operation is possible.
pub(super) const NOT_SAVED: &str =
    "Veranda cannot save on this computer, so nothing can be changed. Close Veranda and open it again.";

const GONE: &str = "This yard is gone, or another one has its name now. Nothing was asked for it.";
const REMOVED: &str = "This server was removed from Veranda.";
const LOST: &str =
    "The server was removed from Veranda, so its state cannot be read from here any more.";
const WAITING: &str = "The server is being read. After that the plan is asked for again.";
const NOT_READ: &str = "The server does not answer now, so no new plan was asked for.";
const LEFT: &str = "Another server was opened, so no new plan was asked for.";

/// An operation that nobody knows the outcome of.
struct Unresolved {
    id: String,
    title: String,
    key: StateKey,
    /// The server is still one of Veranda's, so its state can be read.
    known: bool,
}

impl Window {
    pub(super) fn open_project(&self, id: &str, kind: &str) {
        let project = self
            .model
            .borrow()
            .yard()
            .and_then(|yard| yard.projects.iter().find(|project| project.id == id))
            .map(subyard_veranda::model::session_project);
        if project.is_some() {
            self.action(crate::pages::Action::Session(project, kind.into(), false));
        }
    }

    pub(super) fn action(&self, action: crate::pages::Action) {
        if self.closing.get() {
            return;
        }
        match action {
            crate::pages::Action::Draft(field, value) => {
                if !self.state_writable.get() {
                    return;
                }
                let Some(key) = self.model.borrow().state_key() else {
                    return;
                };
                match self.state.borrow_mut().remember(key, field, value) {
                    Ok(()) => {}
                    Err(error) => {
                        self.trouble(&error.summary());
                        return;
                    }
                }
                self.save_state();
            }
            crate::pages::Action::Power(yard, command) => {
                let connection = self.scope().connection;
                let name = self.model.borrow().yard_name(&connection, &yard);
                if name.is_some() {
                    let scope = Scope {
                        connection,
                        yard: name,
                    };
                    self.action(crate::pages::Action::Plan(scope, command.into(), vec![]));
                }
            }
            crate::pages::Action::Project(id, kind) => self.open_project(&id, kind),
            crate::pages::Action::Open(section) => {
                self.stack.set_visible_child_name(section.title());
            }
            crate::pages::Action::Select(yard) => self.choose(self.scope().connection, Some(yard)),
            crate::pages::Action::Create => self.creation.present(Some(&self.window)),
            crate::pages::Action::Error(message) => self.notice(&message),
            crate::pages::Action::Session(project, kind, copy) => {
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
                    self.notice(
                        "Another owner request is being prepared. Try again after it finishes.",
                    );
                }
            }
            crate::pages::Action::Plan(scope, command, arguments) => {
                self.request_plan(scope, command, arguments);
            }
        }
    }

    fn request_plan(&self, scope: Scope, command: String, arguments: Vec<String>) {
        if !self.state_writable.get() || !self.model.borrow().host().fresh {
            return;
        }
        let busy = self
            .operation
            .borrow()
            .as_ref()
            .is_some_and(|operation| operation.busy() && !operation.expired());
        if busy {
            self.notice("Finish or discard the current operation first.");
            return;
        }
        let (key, from) = {
            let model = self.model.borrow();
            let key = model.state_key_for(&scope.connection, scope.yard.as_deref());
            (key, model.opened())
        };
        let Some(key) = key else {
            return;
        };
        let request = self
            .next_request
            .get()
            .checked_add(1)
            .expect("operation request exhausted");
        self.next_request.set(request);
        if !self.worker.borrow().owner(OwnerCommand::Plan {
            request,
            scope: scope.clone(),
            command: command.clone(),
            arguments: arguments.clone(),
        }) {
            self.notice("Veranda is still waiting for another answer. Try again in a moment.");
            return;
        }
        let operation = {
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
            let task = Task::new(&command, &arguments, place);
            let ask = Ask {
                request,
                scope,
                key,
                from,
                command,
                arguments,
            };
            Operation::planning(ask, task)
        };
        self.plan_focus.set(self.focus().as_ref());
        let focus = self.focus();
        self.plan_from.set(
            focus
                .and_then(|focus| focus.ancestor(adw::Dialog::static_type()))
                .as_ref(),
        );
        *self.operation.borrow_mut() = Some(operation);
        self.close_creation();
        self.render_operation();
    }

    /// Asks for the same plan once more, for the same object. Its host is read before that if it
    /// is not open now.
    pub(super) fn replan(&self) {
        let key = self.operation.borrow().as_ref().and_then(|operation| {
            let key = operation.renewable().then(|| operation.key.clone());
            key.filter(|_| self.flow.borrow().is_none())
        });
        let Some(key) = key else {
            return;
        };
        if !self.model.borrow().knows(&key.connection) {
            self.say(REMOVED);
            return;
        }
        let read = {
            let model = self.model.borrow();
            model.selection.connection_id == key.connection && model.host().fresh
        };
        if read {
            self.renew();
            return;
        }
        self.go_to(&key);
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.renewing = true;
        }
        self.say(WAITING);
        if self.model.borrow().host().phase != subyard_veranda::model::Phase::Reading {
            self.read(true);
        }
    }

    /// The host of a plan was read: a renewal that waits for it goes on once, or says why not.
    pub(super) fn renew_after(&self, connection: &Option<String>) {
        let waits = {
            let mut operation = self.operation.borrow_mut();
            operation.as_mut().is_some_and(|operation| {
                operation.key.connection == *connection && std::mem::take(&mut operation.renewing)
            })
        };
        if !waits {
            return;
        }
        if self.model.borrow().host().fresh {
            self.renew();
        } else {
            self.say(NOT_READ);
        }
    }

    fn renew(&self) {
        let again = self.operation.borrow_mut().as_mut().map(|operation| {
            operation.note = None;
            (
                operation.key.clone(),
                operation.command.clone(),
                operation.arguments.clone(),
            )
        });
        let Some((key, command, arguments)) = again else {
            return;
        };
        let scope = self.model.borrow().find(&key);
        if let Some(scope) = scope {
            self.go_to(&key);
            self.request_plan(scope, command, arguments);
        } else {
            self.say(GONE);
        }
        self.render_operation();
    }

    /// Says something at the operation, in the bar and in its dialog.
    fn say(&self, text: &str) {
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.note = Some(text.into());
        }
        self.render_operation();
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
        if !here {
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
            Button::ReviewAgain => self.replan(),
            Button::Discard => self.discard_operation(),
            Button::Details => self.show_operation(),
            Button::Cancel => self.cancel_operation(),
            Button::Refresh => self.refresh_unknown(),
            Button::Dismiss => {
                self.operation.borrow_mut().take();
                self.render_operation();
                self.refresh.grab_focus();
            }
        }
    }

    fn open_review(&self) {
        let key = self.operation.borrow().as_ref().map(|op| op.key.clone());
        if key.is_some_and(|key| self.go_to(&key)) {
            self.present_review();
        }
    }

    fn present_review(&self) {
        self.render_operation();
        let shown = self.operation.borrow().as_ref().and_then(|operation| {
            let obstacle = self.obstacle(operation);
            let review = operation.review(obstacle)?;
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
                let shown = self.operation.borrow().as_ref().is_some_and(|operation| {
                    operation.request == request && operation.phase == OperationPhase::Review
                });
                if shown {
                    self.discard_operation();
                }
            }
            Closed::Again => self.present_review(),
            Closed::ByProgram => {}
        }
    }

    /// Why the plan under review cannot be confirmed now.
    fn obstacle(&self, operation: &Operation) -> Option<&'static str> {
        let model = self.model.borrow();
        if !self.state_writable.get() {
            Some(NOT_SAVED)
        } else if !model.knows(&operation.key.connection) {
            Some("This server was removed from Veranda. Discard this plan.")
        } else if model.selection.connection_id != operation.key.connection {
            Some("Another server is open now.")
        } else if let Some(now) = model.find(&operation.key) {
            if now != operation.scope {
                Some("This yard has another name now. Discard this plan and ask for a new one.")
            } else if failure(model.host()).is_some() {
                Some("The host does not answer now.")
            } else if !model.host().fresh {
                Some("The host is being read again. One moment.")
            } else {
                None
            }
        } else {
            Some("This yard is gone, or another one has its name now. Discard this plan.")
        }
    }

    fn show_operation(&self) {
        let operation = self.operation.borrow();
        let Some(operation) = operation.as_ref() else {
            return;
        };
        let task = &operation.task;
        self.watching.set(operation.submitted());
        if let Some(error) = operation.failure() {
            let rows = causes(error)
                .into_iter()
                .map(|(cause, next)| (cause, next.unwrap_or_default()));
            let title = operation.bar().map(|bar| bar.title).unwrap_or_default();
            let text = "This is what was reported. Nothing was repeated.";
            let support = (error.code.as_str(), &*error.detail());
            self.about_operation
                .show(&self.window, (&title, text), rows.collect(), Some(support));
        } else {
            let steps = operation.steps.iter();
            let steps = steps.map(|step| (step.title.clone(), step.text.clone()));
            let text = format!(
                "Confirmed {}. The host reports only when it finishes.",
                operation.confirmed
            );
            self.about_operation.show(
                &self.window,
                (&format!("{}…", task.doing), &text),
                steps.collect(),
                None,
            );
        }
    }

    pub(super) fn show_unknown(&self) {
        self.watching.set(false);
        self.about_operation.show_unknown(&self.window);
    }

    /// Reads the host of the last unknown outcome again. It stays until it is dismissed.
    pub(super) fn refresh_unknown(&self) {
        let last = self.unresolved().into_iter().rfind(|note| note.known);
        let Some(note) = last else {
            return;
        };
        let generation = self.model.borrow().generation;
        if !self.go_to(&note.key) {
            return;
        }
        if self.about_operation.open() {
            self.about_operation.dialog.close();
        }
        // Opening another host reads it already.
        if self.model.borrow().generation == generation || self.model.borrow().host().fresh {
            self.read(true);
        }
    }

    /// Shows the end of the time for the plan of this request when it comes. Whether it is over
    /// is always asked of the plan itself.
    fn expire_later(&self, request: u64, deadline: Instant) {
        let weak = self.weak.borrow().clone();
        // The timer counts whole milliseconds and may be early by a part of one.
        let time = deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(1);
        glib::timeout_add_local_once(time, move || {
            let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) else {
                return;
            };
            let over = {
                let mut operation = view.operation.borrow_mut();
                let operation = operation.as_mut().filter(|op| op.request == request);
                operation.is_some_and(|operation| {
                    let over = operation.expired();
                    if over {
                        operation.note = None;
                    }
                    over
                })
            };
            if over {
                view.render_operation();
            }
        });
    }

    /// Drops a review whose session was lost or renewed.
    pub(super) fn withdraw_review(&self) -> bool {
        self.operation
            .borrow_mut()
            .as_mut()
            .is_some_and(|operation| {
                operation.withdraw_review(veranda_lib::client::OperationPlan::session_ended)
            })
    }

    /// The bar, the plan under review and the unknown outcomes.
    pub(super) fn render_operation(&self) {
        self.withdraw_review();
        let focus = self.focus();
        self.leave_renewal();
        let unknown = self.render_outcomes();
        let running;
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
                operation.and_then(Operation::bar).as_ref(),
                free,
            );
            if let Some(operation) = operation {
                if let Some(review) = operation.review(self.obstacle(operation)) {
                    self.plan.set(operation.request, &review, &operation.steps);
                }
            }
        }
        let reviewing = self
            .operation
            .borrow()
            .as_ref()
            .is_some_and(|operation| operation.phase == OperationPhase::Review);
        if self.plan.open() && !reviewing {
            self.plan.close();
        }
        // The details of an operation that ended meanwhile would tell of the past.
        let details = &self.about_operation;
        if details.open() && self.watching.get() && !running {
            details.dialog.close();
        }
        self.storage
            .set_revealed(self.model.borrow().initialized && !self.state_writable.get());
        if self.plan.open() && reviewing && focus.is_some() && self.focus().is_none() {
            self.plan.keep_focus();
        }
    }

    /// The user opened another host before the one of a renewal was read.
    fn leave_renewal(&self) {
        let connection = self.model.borrow().selection.connection_id.clone();
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            if operation.renewing && operation.key.connection != connection {
                operation.renewing = false;
                operation.note = Some(LEFT.into());
            }
        }
    }

    /// Unknown outcomes stay until the user dismisses them. The outcome of a submitted operation
    /// is still awaited, not unknown.
    fn unresolved(&self) -> Vec<Unresolved> {
        let operation = self.operation.borrow();
        let awaited = operation
            .as_ref()
            .filter(|operation| operation.submitted())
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
                    title: Task::new(&note.command, &[], place).title,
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
            if note.known {
                set_row(&line.row, title, id);
            } else {
                set_row(&line.row, title, &format!("{LOST}\n{id}"));
            }
            set_name(&line.dismiss, &format!("Dismiss {title} {id}"));
            line.dismiss.set_sensitive(self.state_writable.get());
        }
        outcomes.set_count(unknown.len());
        unknown
    }

    fn dismiss_outcome(&self, id: &str) {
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
                self.about_operation.dialog.close();
                self.refresh.grab_focus();
            }
        }
    }

    pub(super) fn execute_operation(&self) {
        if !self.state_writable.get() || self.closing.get() {
            return;
        }
        // What was true when the button was drawn may not be any more.
        let ready = self.operation.borrow().as_ref().is_some_and(|operation| {
            self.obstacle(operation).is_none() && operation.executable_review().is_some()
        });
        if !ready {
            self.render_operation();
            return;
        }
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut() else {
            return;
        };
        let Some(plan) = operation.executable_review() else {
            return;
        };
        let key = operation.key.clone();
        let note = OperationNote {
            scope: key,
            operation_id: plan.operation_id.clone(),
            command: operation.command.clone(),
            outcome: "unknown".into(),
        };
        let mut state = self.state.borrow().clone();
        if let Err(error) = state.intent(note) {
            self.trouble(&error.summary());
            return;
        }
        // The review was decided executable above; main-thread callbacks cannot
        // interleave with this synchronous bounded queue operation, so an
        // admitted execute always leaves Review. Keep a copy until submission
        // succeeds so a retryable nonstart can restore the same review.
        let plan = plan.clone();
        if self.worker.borrow().owner(OwnerCommand::Execute {
            request: operation.request,
            plan: Box::new(plan),
            state: state.clone(),
        }) {
            operation.confirmed = rows::clock(Duration::ZERO);
            let consumed = operation.take_review().is_some();
            debug_assert!(consumed, "admitted execute must leave Review");
            *self.state.borrow_mut() = state;
        } else {
            operation.note = Some(BUSY_EXECUTE.into());
        }
        drop(operations);
        self.render();
    }

    pub(super) fn discard_operation(&self) {
        let mut operations = self.operation.borrow_mut();
        let Some(operation) = operations.as_mut() else {
            return;
        };
        if operation.expired() {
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

    /// Answers of the worker about the current operation.
    pub(super) fn operation_update(&self, update: Update) {
        match update {
            Update::Planned { request, result } => {
                let mut operations = self.operation.borrow_mut();
                if let Some(operation) = operations.as_mut().filter(|operation| {
                    operation.request == request && operation.phase == OperationPhase::Planning
                }) {
                    match result {
                        Ok(plan) => {
                            let deadline = plan.deadline();
                            let time = deadline.saturating_duration_since(Instant::now());
                            operation.reviewed(request, *plan, rows::clock(time));
                            self.expire_later(request, deadline);
                        }
                        Err(error) => operation.not_planned(error),
                    }
                }
                let discard = operations.as_ref().is_some_and(Operation::pending_discard);
                drop(operations);
                if discard {
                    self.discard_operation();
                }
                self.render_operation();
                // The plan opens only if the user stayed at the object and at the control where it
                // was requested; otherwise the bar offers it.
                let reviewing = self.operation.borrow().as_ref().is_some_and(|op| {
                    op.phase == OperationPhase::Review
                        && op.request == request
                        && op.from == self.model.borrow().opened()
                });
                let focus = self.focus();
                let stayed = focus.as_ref().is_none_or(|focus| {
                    let from = self.plan_from.upgrade();
                    self.plan_focus.upgrade().as_ref() == Some(focus)
                        || from.is_some_and(|dialog| focus.is_ancestor(&dialog))
                });
                if reviewing && stayed && self.flow.borrow().is_none() {
                    self.present_review();
                }
            }
            Update::Executed { request, result } => {
                let mut operations = self.operation.borrow_mut();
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
                                self.state.borrow_mut().not_submitted(id, &proof);
                                self.save_state();
                            }
                            operation.execution_not_submitted(&proof.0);
                        }
                    }
                }
                drop(operations);
                self.render();
                self.withdraw_close_question();
            }
            Update::Discarded { request, result } => {
                // A plan that the host did not discard ends by itself.
                let _ = result;
                let discarded = self.operation.borrow().as_ref().is_some_and(|op| {
                    op.request == request && op.phase == OperationPhase::Discarding
                });
                if discarded {
                    self.operation.borrow_mut().take();
                    self.render_operation();
                }
            }
            Update::OperationCancelled { request, result } => {
                if let Some(operation) =
                    self.operation.borrow_mut().as_mut().filter(|op| {
                        op.request == request && op.phase == OperationPhase::Cancelling
                    })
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
                        Err(error) => self.trouble(&error.summary()),
                    }
                }
            }
            _ => unreachable!("an update of another part"),
        }
    }
}
