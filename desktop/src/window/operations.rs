//! One operation at a time: its plan, its run and its outcome.
use super::*;

impl Window {
    /// Reads the review out without preselecting its text.
    pub(super) fn focus_review(&self) {
        self.pages.operation_text.grab_focus();
        self.pages.operation_text.select_region(0, 0);
    }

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
                if !self.state_writable.get()
                    || !self.model.borrow().host().fresh
                    || self
                        .operation
                        .borrow()
                        .as_ref()
                        .is_some_and(Operation::busy)
                {
                    self.notice("Finish or discard the current owner operation before reviewing another plan.");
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
                    self.close_creation();
                    let key = self
                        .model
                        .borrow()
                        .state_key_for(&scope.connection, scope.yard.as_deref());
                    let mut operation = Operation::planning(request, scope, command);
                    operation.key = key;
                    *self.operation.borrow_mut() = Some(operation);
                    self.render_operation();
                } else {
                    self.notice(
                        "Another owner request is being prepared. Try again after it finishes.",
                    );
                }
            }
        }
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

    pub(super) fn render_operation(&self) {
        self.withdraw_review();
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
                    .unwrap_or("This computer"),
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
        let reason = operation.and_then(|operation| operation.cancellation.clone());
        let gate = Gate {
            open: reason.is_none(),
            reason,
        };
        allow(&pages.cancel, &gate, shown(&[OperationPhase::Running]));
        let outcomes = self.render_outcomes(operation);
        pages.operation.set_visible(!text.is_empty() || outcomes);
    }

    /// Unknown outcomes stay until the user dismisses them. The outcome of a
    /// submitted operation is still awaited, not unknown.
    pub(super) fn render_outcomes(&self, operation: Option<&Operation>) -> bool {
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

    pub(super) fn dismiss_outcome(&self, id: &str) {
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
    pub(super) fn reviewed_key(&self, operation: &Operation) -> Option<StateKey> {
        self.model
            .borrow()
            .state_key_for(&operation.scope.connection, operation.scope.yard.as_deref())
            .filter(|key| operation.key.as_ref() == Some(key))
    }

    pub(super) fn execute_operation(&self) {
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
            let consumed = operation.take_review().is_some();
            debug_assert!(consumed, "admitted execute must leave Review");
            *self.state.borrow_mut() = state;
        } else {
            self.notice(OWNER_BUSY_EXECUTE);
        }
        drop(operations);
        self.render();
    }

    pub(super) fn discard_operation(&self) {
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
                self.notice(operation.discard_refused());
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
                self.notice(operation.cancel_refused());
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
                    self.discard_operation();
                }
                self.render_operation();
                // The review takes focus only if the user stayed where the plan was
                // requested. Its text does, never a button, so that it is read out
                // and no key press acts on it by accident.
                let reviewing = self
                    .operation
                    .borrow()
                    .as_ref()
                    .is_some_and(|op| op.phase == OperationPhase::Review);
                let focus = self.focus();
                if reviewing && (focus.is_none() || focus == self.plan_focus.upgrade()) {
                    self.focus_review();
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
                if let Some(operation) =
                    self.operation.borrow_mut().as_mut().filter(|op| {
                        op.request == request && op.phase == OperationPhase::Discarding
                    })
                {
                    operation.phase = OperationPhase::Finished;
                    operation.text = match result {
                        Ok(()) => "Plan discarded. Prepare a fresh plan to continue.".into(),
                        Err(error) => error.summary(),
                    };
                }
                self.render_operation();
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
