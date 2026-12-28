//! Connecting a server, the review of its key and the removal of a connection.
use super::*;

impl Window {
    pub(super) fn render_remote_actions(&self, model: &Model) {
        // The worker holds one trust request at a time, so a removal excludes a flow.
        let idle = model.initialized
            && self.flow.borrow().is_none()
            && !self.removing.get()
            && !self.closing.get();
        self.add_remote.set_sensitive(idle);
        let available = idle && model.selection.connection_id.is_some();
        self.enable("review-key", available);
        self.enable("remove", available);
    }

    /// Asks the native client what removing the selected connection would do.
    pub(super) fn assess_removal(&self) {
        let model = self.model.borrow();
        // The menu of this computer has no such entry, and during a connection or another removal
        // the one is on the screen that has to be finished.
        let Some(connection) = model.selection.connection_id.clone() else {
            return;
        };
        if self.flow.borrow().is_some() || self.removing.get() {
            return;
        }
        if self.operation.borrow().as_ref().is_some_and(|operation| {
            operation.busy() && operation.scope.connection.as_ref() == Some(&connection)
        }) {
            self.notice("Finish or discard the current operation on this server first.");
            return;
        }
        self.removing.set(true);
        self.render_remote_actions(&model);
        self.worker.borrow().assess_removal(connection);
    }

    pub(super) fn review_removal(&self, connection: String, removal: veranda_lib::client::Removal) {
        let question = adw::AlertDialog::new(
            Some(&format!("Remove {}?", removal.connection().destination)),
            Some(&removal.consequences().join("\n")),
        );
        question.add_responses(&[("keep", "Keep server"), ("remove", "Remove server")]);
        question.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        question.set_close_response("keep");
        let weak = self.weak.borrow().clone();
        let token = removal.id().to_owned();
        let answered = Cell::new(false);
        question.connect_response(None, move |_, answer| {
            // The buttons work while the dialog fades out, but the review answers once.
            if answered.replace(true) {
                return;
            }
            if let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) {
                let remove = answer == "remove";
                view.worker
                    .borrow()
                    .remove(connection.clone(), token.clone(), remove);
            }
        });
        Popup::question(question).present(&self.window);
    }

    pub(super) fn finish_removal(&self) {
        self.removing.set(false);
        self.render_remote_actions(&self.model.borrow());
    }

    pub(super) fn open_remote(&self, repair: bool) {
        // The page or the question that has to be finished first is on the screen.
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
        let title = if repair {
            "Review the server key"
        } else {
            names::CONNECT
        };
        self.remote_title.set_text(title);
        self.destination.set_text(&destination);
        self.destination.set_editable(!repair);
        self.destination.set_sensitive(true);
        self.remote_detail.set_text("Use the system SSH agent. Enter host or user@host, optionally :port. Verify the public fingerprint independently before accepting.");
        self.assess.set_sensitive(true);
        self.accept.set_visible(false);
        self.cancel.set_sensitive(true);
        self.remote_panel.set_visible(true);
        self.workspace_content.set_visible(false);
        self.probe.view_hidden();
        self.navigator.list.set_sensitive(false);
        self.refresh.set_sensitive(false);
        self.creation.close();
        self.settings.dialog.dialog.close();
        self.set_title(title, "");
        self.split.set_show_content(true);
        self.render();
        self.destination.grab_focus();
    }

    pub(super) fn assess_remote(&self) {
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

    pub(super) fn accept_remote(&self) {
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

    pub(super) fn cancel_remote(&self) {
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

    pub(super) fn finish_remote(&self) {
        self.flow.borrow_mut().take();
        self.remote_panel.set_visible(false);
        self.workspace_content.set_visible(true);
        self.navigator.list.set_sensitive(true);
        self.refresh.set_sensitive(true);
        self.render();
    }

    /// Answers of the worker about a server that is added, repaired or removed.
    pub(super) fn connection_update(&self, update: Update) {
        match update {
            Update::Reviewed { id, result } => {
                let current = self
                    .flow
                    .borrow()
                    .as_ref()
                    .is_some_and(|flow| flow.accepts(id, Phase::Assessing));
                if !current {
                    return;
                }
                match result {
                    Ok(review) => {
                        let previous = review
                            .previous_fingerprint()
                            .map(|fp| format!("Previous fingerprint: {fp}\n"))
                            .unwrap_or_default();
                        self.remote_detail.set_text(&format!(
                            "{}\n{}Fingerprint: {}\n{}",
                            review.destination(),
                            previous,
                            review.fingerprint(),
                            review.consequences().join("\n")
                        ));
                        self.accept.set_label(if review.confirmation() == "never" {
                            "_Connect"
                        } else {
                            "_Accept and connect"
                        });
                        if self
                            .flow
                            .borrow_mut()
                            .as_mut()
                            .unwrap()
                            .reviewed(id, review)
                        {
                            self.accept.set_visible(true);
                            self.accept.set_sensitive(true);
                            self.accept.grab_focus();
                        } else {
                            self.remote_detail.set_text("The trust assessment has unsupported confirmation metadata. Cancel and try again.");
                        }
                    }
                    Err(error) => {
                        self.remote_detail.set_text(&error.summary());
                        self.flow.borrow_mut().as_mut().unwrap().phase = Phase::Entry;
                        self.destination.set_sensitive(true);
                        self.assess.set_sensitive(true);
                    }
                }
            }
            Update::Connected { id, result } => {
                let current = self.flow.borrow().as_ref().is_some_and(|flow| {
                    flow.id == id && matches!(flow.phase, Phase::Connecting | Phase::Cancelling)
                });
                if !current {
                    return;
                }
                match result {
                    Ok(connection) => {
                        self.model.borrow_mut().connected(connection);
                        self.worker
                            .borrow()
                            .save(self.model.borrow().selection.clone());
                        let finish = self.flow.borrow().as_ref().unwrap().finish_on_connected(id);
                        if finish {
                            self.finish_remote();
                        } else {
                            self.remote_detail.set_text(
                                "The connection was registered. Finishing connection cleanup…",
                            );
                        }
                        self.render();
                        self.read(true);
                    }
                    Err(error) => {
                        if self.flow.borrow().as_ref().unwrap().phase == Phase::Cancelling {
                            return;
                        }
                        self.remote_detail.set_text(&error.summary());
                        self.flow.borrow_mut().as_mut().unwrap().phase = Phase::Entry;
                        self.destination.set_sensitive(true);
                        self.assess.set_sensitive(true);
                        self.accept.set_visible(false);
                    }
                }
            }
            Update::Cancelled { id } => {
                if self
                    .flow
                    .borrow()
                    .as_ref()
                    .is_some_and(|flow| flow.accepts(id, Phase::Cancelling))
                {
                    self.finish_remote();
                }
            }
            Update::RemovalAssessed { connection, result } => match result {
                Ok(removal) => self.review_removal(connection, removal),
                Err(error) => {
                    self.finish_removal();
                    self.trouble(&error.summary());
                }
            },
            Update::RemovalDeclined => self.finish_removal(),
            Update::Removed { connection, result } => {
                self.finish_removal();
                if let Err(error) = result {
                    self.trouble(&error.summary());
                    return;
                }
                self.state.borrow_mut().forget_drafts(&connection);
                self.save_state();
                let read = self.model.borrow_mut().removed(&connection);
                if read.is_some() {
                    self.worker
                        .borrow()
                        .save(self.model.borrow().selection.clone());
                }
                self.render();
                if self.focus().is_none() {
                    self.navigator.focus_selected();
                }
                if read == Some(true) {
                    self.read(true);
                }
            }
            _ => unreachable!("an update of another part"),
        }
    }
}
