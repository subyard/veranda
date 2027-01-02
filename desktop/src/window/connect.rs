//! Connecting a server, the review of its key and the removal of a connection.
use super::note::Note;
use super::operation_bar::noted;
use super::rows::*;
use super::*;
use subyard_veranda::model::label_with_address;
use subyard_veranda::remote::{View, STEPS};
use veranda_lib::connections::{server_label, server_name, ConnectionSummary};

/// The page that takes the place of the open object while a server is connected.
pub struct ConnectPage {
    pub root: gtk::ScrolledWindow,
    title: gtk::Label,
    steps: Vec<gtk::Label>,
    text: gtk::Label,
    pub address: adw::EntryRow,
    pub name: adw::EntryRow,
    pub(super) name_note: Note,
    address_list: gtk::ListBox,
    prints: Group<&'static str, Print>,
    help: adw::ActionRow,
    consequences: Group<usize, Line>,
    lines: Group<usize, Line>,
    code: gtk::Label,
    pub cancel: gtk::Button,
    pub go_on: gtk::Button,
    pub accept: gtk::Button,
    pub another: gtk::Button,
    pub open: gtk::Button,
}

/// A fingerprint that can be selected and copied.
struct Print {
    root: gtk::Widget,
    value: gtk::Label,
}
impl Row for Print {
    fn root(&self) -> &gtk::Widget {
        &self.root
    }
}
impl Print {
    fn new(label: &str) -> Self {
        let name = text("caption");
        name.add_css_class("dim-label");
        name.set_text(label);
        let value = text("monospace");
        value.set_selectable(true);
        let words = gtk::Box::new(Orientation::Vertical, 6);
        words.set_hexpand(true);
        words.append(&name);
        words.append(&value);
        let copy = gtk::Button::with_label("Copy");
        copy.set_valign(gtk::Align::Center);
        set_name(&copy, "Copy the fingerprint");
        let copied = value.clone();
        copy.connect_clicked(move |button| button.clipboard().set_text(&copied.text()));
        let line = gtk::Box::new(Orientation::Horizontal, 12);
        line.set_margin_top(12);
        line.set_margin_bottom(12);
        line.set_margin_start(12);
        line.set_margin_end(12);
        line.append(&words);
        line.append(&copy);
        let row = gtk::ListBoxRow::builder()
            .child(&line)
            .activatable(false)
            .focusable(false)
            .build();
        Self {
            root: row.upcast(),
            value,
        }
    }
}

impl ConnectPage {
    pub fn new() -> Self {
        let page = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-1");
        let path = gtk::Box::new(Orientation::Horizontal, 12);
        let steps = STEPS.iter().enumerate().map(|(index, step)| {
            let label = gtk::Label::new(Some(&format!("{}. {step}", index + 1)));
            path.append(&label);
            label
        });
        let steps = steps.collect();
        let about = quiet_text("");
        let address = entry_row();
        address.set_title("Server address");
        let name = name_field();
        let name_note = Note::new("error");
        let address_list = boxed();
        address_list.append(&address);
        address_list.append(&name);
        let prints = Group::new("Key of the server");
        let help = row();
        let place = "In the web console of your provider, on the page of this server, or on another computer that already works with it.";
        set_row(&help, "Where to find the fingerprint to compare", place);
        let consequences = Group::new("Accepting will");
        let lines = Group::new("State");
        lines.head.set_visible(false);
        let code = quiet_text("");
        code.set_selectable(true);
        let button = |label| gtk::Button::with_mnemonic(label);
        let (cancel, go_on, accept) = (button("Ca_ncel"), button("C_ontinue"), button("_Accept"));
        let (another, open) = (button("Connect _another"), button("_Open server"));
        for main in [&go_on, &accept, &open] {
            main.add_css_class("suggested-action");
        }
        let buttons = gtk::Box::new(Orientation::Horizontal, 12);
        buttons.set_halign(gtk::Align::End);
        for button in [&cancel, &go_on, &accept, &another, &open] {
            buttons.append(button);
        }
        page.append(&title);
        page.append(&path);
        page.append(&about);
        page.append(&address_list);
        page.append(&name_note.root);
        page.append(&prints.root);
        page.append(&consequences.root);
        page.append(&lines.root);
        page.append(&code);
        page.append(&buttons);
        let root = super::clamped(&page);
        root.set_visible(false);
        Self {
            root,
            title,
            steps,
            text: about,
            address,
            name,
            name_note,
            address_list,
            prints,
            help,
            consequences,
            lines,
            code,
            cancel,
            go_on,
            accept,
            another,
            open,
        }
    }

    fn render(&self, view: &View, phase: Phase, advanced: bool) {
        set_text(&self.title, view.title);
        for (index, step) in self.steps.iter().enumerate() {
            let current = index == view.step;
            let (class, other) = if current {
                ("heading", "dim-label")
            } else {
                ("dim-label", "heading")
            };
            step.remove_css_class(other);
            step.add_css_class(class);
            let state = if current { "This step" } else { "" };
            step.update_property(&[gtk::accessible::Property::Description(state)]);
        }
        set_text(&self.text, &view.text);
        self.text.set_visible(!view.text.is_empty());
        self.address_list.set_visible(view.step == 0);
        self.address.set_sensitive(phase == Phase::Entry);
        self.name.set_sensitive(phase == Phase::Entry);
        let key = view.key.as_ref();
        self.prints.root.set_visible(key.is_some());
        self.consequences.root.set_visible(key.is_some());
        if let Some(key) = key {
            let labels = key.prints.iter().map(|(label, _)| *label).collect();
            // The hint stays below the fingerprints.
            if self.help.parent().is_some() {
                self.prints.list.remove(&self.help);
            }
            self.prints.update(labels, |label| Print::new(label));
            self.prints.list.append(&self.help);
            for ((_, row), (_, print)) in self.prints.rows.borrow().iter().zip(&key.prints) {
                set_text(&row.value, print);
            }
            let lines = key.consequences.iter().enumerate();
            self.consequences.say(
                lines
                    .map(|(index, text)| (index, None, text.clone(), String::new()))
                    .collect(),
            );
            if self.accept.label().as_deref() != Some(key.accept) {
                self.accept.set_label(key.accept);
            }
        }
        let lines = view.lines.iter().cloned().enumerate();
        self.lines.say(
            lines
                .map(|(index, (icon, title, detail))| (index, Some(icon), title, detail))
                .collect(),
        );
        self.lines.root.set_visible(!view.lines.is_empty());
        let code = view.code.as_ref().filter(|_| advanced);
        let code = code.map(|code| format!("Error code: {code}"));
        set_text(&self.code, code.as_deref().unwrap_or_default());
        self.code.set_visible(code.is_some());
        self.cancel.set_visible(phase != Phase::Done);
        self.cancel.set_sensitive(phase != Phase::Cancelling);
        self.go_on.set_visible(view.step == 0);
        self.go_on.set_sensitive(phase == Phase::Entry);
        let again = if view.code.is_some() {
            "_Try again"
        } else {
            "C_ontinue"
        };
        if self.go_on.label().as_deref() != Some(again) {
            self.go_on.set_label(again);
        }
        self.accept.set_visible(phase == Phase::Review);
        self.another.set_visible(phase == Phase::Done);
        self.open.set_visible(phase == Phase::Done);
    }

    /// The fingerprint, which is what has to be read before anything is pressed.
    fn focus_print(&self) {
        if let Some((_, row)) = self.prints.rows.borrow().iter().last() {
            row.value.grab_focus();
        }
    }
}

/// The open dialog for the name of a server.
pub(super) struct RenameDialog {
    id: String,
    dialog: Popup,
    note: Note,
    field: adw::EntryRow,
    buttons: gtk::Box,
    save: gtk::Button,
}
impl RenameDialog {
    fn busy(&self, busy: bool) {
        // The field keeps the keyboard.
        self.field.set_editable(!busy);
        self.buttons.set_sensitive(!busy);
        let save = if busy { "Saving…" } else { "_Save name" };
        self.save.set_label(save);
        self.dialog.set_can_close(!busy);
    }
}

fn name_field() -> adw::EntryRow {
    let name = entry_row();
    name.set_title("Name in Veranda (optional)");
    name
}

impl Window {
    pub(super) fn render_connect(&self, model: &Model) {
        let flow = self.flow.borrow();
        let Some(flow) = &*flow else {
            return;
        };
        self.connect
            .render(&flow.view(model.host()), flow.phase, self.advanced());
        // Another object can be opened once the server is saved.
        self.navigator.list.set_sensitive(flow.phase == Phase::Done);
    }

    fn show_flow(&self) {
        self.render_connect(&self.model.borrow());
    }

    /// Whether a connection can be added, repaired or removed now. The worker holds one trust
    /// request at a time.
    pub(super) fn trusts(&self, model: &Model) -> bool {
        model.initialized
            && self.flow.borrow().is_none()
            && !self.removing.get()
            && !self.renaming.get()
            && !self.closing.get()
            && !self.updates.waiting.get()
    }

    pub(super) fn render_remote_actions(&self, model: &Model) {
        let idle = self.trusts(model);
        self.add_remote.set_sensitive(idle);
        let available = idle && model.selection.connection_id.is_some();
        self.enable("review-key", available);
        self.enable("remove", available);
        self.enable("rename", available);
    }

    /// Asks the native client what removing the selected connection would do.
    pub(super) fn assess_removal(&self) {
        let model = self.model.borrow();
        // The menu of this computer has no such entry, and during a connection or another removal
        // the one is on the screen that has to be finished.
        let Some(connection) = model.selection.connection_id.clone() else {
            return;
        };
        if !self.trusts(&model) {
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

    pub(super) fn rename_remote(&self) {
        let model = self.model.borrow();
        if !self.trusts(&model) || self.window.visible_dialog().is_some() {
            return;
        }
        let host = model.host();
        let (Some(id), Some(address)) = (host.connection.clone(), host.address.as_deref()) else {
            return;
        };
        let content = gtk::Box::new(Orientation::Vertical, 12);
        let title = "Rename in Veranda";
        let heading = heading("title-2");
        heading.set_text(title);
        content.append(&heading);
        let about = quiet_text(
            "This name is kept on this computer. Leave it empty to show the server address.",
        );
        let address = quiet_text(&format!("Server address: {address}"));
        let fields = boxed();
        let field = name_field();
        field.set_text(host.name.as_deref().unwrap_or_default());
        fields.append(&field);
        for part in [
            about.upcast_ref::<gtk::Widget>(),
            address.upcast_ref(),
            fields.upcast_ref(),
        ] {
            content.append(part);
        }
        let (dialog, note, buttons) = noted(title, &content, "error");
        let cancel = gtk::Button::with_mnemonic("_Cancel");
        let save = gtk::Button::with_mnemonic("_Save name");
        save.add_css_class("suggested-action");
        buttons.append(&cancel);
        buttons.append(&save);
        let close = dialog.closer();
        cancel.connect_clicked(move |_| close());
        self.on_click(&save, Self::save_name);
        let act = |act: fn(&Self)| {
            let weak = self.weak.borrow().clone();
            move || {
                if let Some(view) = weak.upgrade() {
                    act(&view);
                }
            }
        };
        let (changed, entered) = (act(|view| view.name_note("")), act(Self::save_name));
        field.connect_changed(move |_| changed());
        field.connect_entry_activated(move |_| entered());
        let closed = act(|view| {
            view.rename.take();
        });
        dialog.connect_closed(move |_| closed());
        dialog.present_on(&self.window, &field);
        *self.rename.borrow_mut() = Some(RenameDialog {
            id,
            dialog,
            note,
            field,
            buttons,
            save,
        });
    }

    fn name_note(&self, text: &str) {
        if let Some(rename) = &*self.rename.borrow() {
            rename.note.say(text);
        }
    }

    /// The dialog stays until the store has answered.
    fn save_name(&self) {
        if !self.trusts(&self.model.borrow()) {
            return;
        }
        let rename = self.rename.borrow();
        let Some(rename) = &*rename else {
            return;
        };
        let name = rename.field.text();
        if let Err(error) = server_name(&name) {
            rename.note.say(&error.plain());
            rename.field.grab_focus();
            return;
        }
        rename.busy(true);
        self.renaming.set(true);
        self.render_remote_actions(&self.model.borrow());
        let id = rename.id.clone();
        self.worker.borrow_mut().rename(id, name.to_string());
    }

    fn renamed(&self, result: Result<ConnectionSummary, NativeError>) {
        self.renaming.set(false);
        match result {
            Ok(connection) => {
                let id = connection.id.clone();
                self.model.borrow_mut().renamed(connection);
                self.rename_operation_host(&id);
                self.render();
                self.leave_rename();
            }
            Err(error) => {
                self.render_remote_actions(&self.model.borrow());
                match &*self.rename.borrow() {
                    Some(rename) => {
                        rename.busy(false);
                        rename.note.say(&error.plain());
                        rename.field.grab_focus();
                    }
                    None => self.report(&error),
                }
            }
        }
    }

    pub(super) fn leave_rename(&self) {
        let dialog = self.rename.borrow().as_ref().map(|it| {
            it.busy(false);
            it.dialog.clone()
        });
        if let Some(dialog) = dialog {
            dialog.close();
        }
    }

    pub(super) fn review_removal(&self, connection: String, removal: veranda_lib::client::Removal) {
        let server = removal.connection();
        let label = server_label(server.name.as_deref(), &server.destination);
        let named = label_with_address(label, Some(&server.destination));
        let body = format!("Veranda forgets {named}, its confirmed key and what you typed for it. Nothing changes on the server.");
        let question = adw::AlertDialog::new(
            Some(&visible(&format!("Remove {label}?"))),
            Some(&visible(&body)),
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
        if !self.trusts(&self.model.borrow()) {
            return;
        }
        let (id, destination, name) = if repair {
            let model = self.model.borrow();
            (
                model.selection.connection_id.clone(),
                model.host().address.clone().unwrap_or_default(),
                model.host().name.clone().unwrap_or_default(),
            )
        } else {
            (None, String::new(), String::new())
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
        let (opener, list) = &self.connect_from;
        opener.set(self.focus().as_ref());
        list.set(!self.split.shows_content());
        self.connect.address.set_text(&destination);
        self.connect.name.set_visible(!repair);
        self.connect.name.set_text(&name);
        self.connect.name_note.say("");
        // The key of a saved server is reviewed at its own address.
        self.connect.address.set_editable(!repair);
        self.connect.root.set_visible(true);
        self.workspace_content.set_visible(false);
        self.probe.view_hidden();
        // The title needs the room.
        self.refresh.set_visible(false);
        self.leave_dialogs();
        self.set_title(names::CONNECT, "");
        self.split.set_show_content(true);
        self.render();
        if repair {
            // The address is the saved one, so the key is asked for at once.
            self.assess_remote();
            self.connect.cancel.grab_focus();
        } else {
            self.connect.address.grab_focus();
        }
    }

    pub(super) fn assess_remote(&self) {
        {
            let mut flow = self.flow.borrow_mut();
            // A second press during a step that is under way has nothing to add.
            let Some(flow) = flow.as_mut().filter(|flow| flow.phase == Phase::Entry) else {
                return;
            };
            let name = self.connect.name.text();
            let name = match server_name(&name) {
                Ok(name) => name,
                Err(error) => {
                    self.connect.name_note.say(&error.plain());
                    self.connect.name.grab_focus();
                    return;
                }
            };
            flow.name = name.map(str::to_owned);
            flow.attempt = std::sync::Arc::new(veranda_lib::client::ConnectionAttempt::default());
            flow.review = None;
            flow.error = None;
            flow.phase = Phase::Assessing;
            flow.address = self.connect.address.text().trim().to_owned();
            self.worker.borrow().assess(
                flow.id,
                flow.address.clone(),
                flow.repair.clone(),
                flow.attempt.clone(),
            );
        }
        self.show_flow();
        // The entry and its button are off now.
        self.connect.cancel.grab_focus();
    }

    pub(super) fn accept_remote(&self) {
        {
            let mut flow = self.flow.borrow_mut();
            // The review answers once; what follows is on the page.
            let Some(flow) = flow.as_mut() else {
                return;
            };
            let Some(review) = flow.accept() else {
                return;
            };
            self.worker.borrow().connect(
                flow.id,
                review,
                self.connect.name.text().to_string(),
                flow.attempt.clone(),
            );
        }
        self.show_flow();
        self.connect.cancel.grab_focus();
    }

    pub(super) fn cancel_remote(&self) {
        {
            let mut flow = self.flow.borrow_mut();
            // A finished flow has nothing to cancel, and one cancellation is enough.
            let Some(flow) = flow
                .as_mut()
                .filter(|flow| !matches!(flow.phase, Phase::Cancelling | Phase::Done))
            else {
                return;
            };
            flow.phase = Phase::Cancelling;
            self.worker
                .borrow_mut()
                .cancel(flow.id, flow.attempt.clone());
        }
        self.show_flow();
    }

    /// Leaves the page of a server that is connected, for another one.
    pub(super) fn connect_another(&self) {
        self.finish_remote();
        self.open_remote(false);
    }

    pub(super) fn finish_remote(&self) {
        self.flow.borrow_mut().take();
        self.connect.root.set_visible(false);
        self.workspace_content.set_visible(true);
        self.navigator.list.set_sensitive(true);
        self.refresh.set_visible(true);
        self.render();
    }

    /// Leaves the page without a new server, back to where it was opened.
    fn leave_remote(&self) {
        self.finish_remote();
        let (opener, list) = &self.connect_from;
        if self.split.is_collapsed() && list.get() {
            self.split.set_show_content(false);
        }
        let opener = opener.upgrade();
        let opener = opener.filter(|widget| widget.is_mapped() && widget.is_sensitive());
        if opener.is_some_and(|widget| widget.grab_focus()) {
            return;
        }
        if self.split.is_collapsed() && list.get() {
            self.navigator.focus_selected();
        } else {
            self.focus_content();
        }
    }

    /// The server is saved. A new one says what was found there; after a repair its page is back.
    fn connected(&self, id: u64) {
        let repaired = {
            let mut flow = self.flow.borrow_mut();
            let flow = flow.as_mut().expect("it was just looked at");
            if !flow.finish_on_connected(id) {
                flow.saved = true;
                return;
            }
            if flow.repair.is_none() {
                flow.phase = Phase::Done;
            }
            flow.repair.is_some()
        };
        if repaired {
            self.connect_from.1.set(false);
            self.leave_remote();
        } else {
            self.show_flow();
            self.connect.open.grab_focus();
        }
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
                let reviewed = match result {
                    Ok(review) => {
                        let mut flow = self.flow.borrow_mut();
                        let flow = flow.as_mut().expect("it was just looked at");
                        if flow.name.is_none() {
                            // The address can be saved already, with a name that stays.
                            let model = self.model.borrow();
                            let at = Some(review.destination());
                            let mut hosts = model.hosts.iter();
                            let saved = hosts.find(|host| host.address.as_deref() == at);
                            flow.name = saved.and_then(|host| host.name.clone());
                        }
                        let known = flow.reviewed(id, review);
                        if !known {
                            // This Veranda does not know how it has to be confirmed.
                            flow.fail(NativeError::new(
                                "unsupported_confirmation",
                                "This key cannot be reviewed. Cancel and try again.",
                            ));
                        }
                        known
                    }
                    Err(error) => {
                        self.flow.borrow_mut().as_mut().unwrap().fail(error);
                        false
                    }
                };
                self.show_flow();
                if reviewed {
                    self.connect.focus_print();
                } else {
                    self.connect.address.grab_focus();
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
                        let saved = connection.id.clone();
                        self.model.borrow_mut().connected(connection);
                        self.rename_operation_host(&saved);
                        self.front.set(Front::Object);
                        self.worker
                            .borrow()
                            .save(self.model.borrow().selection.clone());
                        self.connected(id);
                        self.render();
                        self.read(true);
                    }
                    Err(error) => {
                        {
                            let mut flow = self.flow.borrow_mut();
                            let flow = flow.as_mut().unwrap();
                            if flow.phase == Phase::Cancelling {
                                return;
                            }
                            flow.fail(error);
                        }
                        self.show_flow();
                        self.connect.address.grab_focus();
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
                    self.leave_remote();
                }
            }
            Update::RemovalAssessed { connection, result } => match result {
                Ok(removal) => self.review_removal(connection, removal),
                Err(error) => {
                    self.finish_removal();
                    self.report(&error);
                }
            },
            Update::RemovalDeclined => self.finish_removal(),
            Update::Renamed { result } => self.renamed(result),
            Update::Removed { connection, result } => {
                self.finish_removal();
                if let Err(error) = result {
                    self.report(&error);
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
