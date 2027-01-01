//! The dialog for the administrator password, and for a value that a host stores. It belongs to
//! its operation, not to the page behind it: it opens over whatever is shown and stays there when
//! that changes.
use super::note::Note;
use super::operation_bar::{fill, noted};
use super::rows::*;
use super::*;
use gtk::glib::translate::ToGlibPtr;
use std::ops::Range;
use std::time::Instant;
use subyard_veranda::operation::{Closed, Showing};
use subyard_veranda::password::{self, Dialog, Key, Told, Typed};
use subyard_veranda::secret::{self, Source};
use subyard_veranda::worker::NotSubmitted;
use veranda_lib::askpass::Event;
use veranda_lib::protected::Secret;
use veranda_lib::secret_input::Deletion;

pub struct PasswordDialog {
    dialog: Popup,
    title: gtk::Label,
    intro: gtk::Label,
    warning: gtk::Label,
    steps: gtk::ListBox,
    question: gtk::Label,
    fields: gtk::ListBox,
    /// A new one for each question, so that nothing of the last one is left, also not that its
    /// text was shown.
    field: RefCell<Option<Field>>,
    explained: gtk::Label,
    /// In place of the field: the file that has the value.
    from_file: FromFile,
    error: Rc<Note>,
    go_on: gtk::Button,
    /// What it asks for.
    key: RefCell<Option<Key>>,
    showing: RefCell<Showing>,
    count: Cell<u64>,
}
impl PasswordDialog {
    pub fn new() -> Self {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        let intro = text("body");
        let warning = text("warning");
        let (steps, fields) = (boxed(), boxed());
        // As long as the computer makes it: it scrolls, and the keyboard reaches it.
        let question = text("heading");
        question.set_selectable(true);
        let explained = text("dim-label");
        for part in [
            title.upcast_ref::<gtk::Widget>(),
            question.upcast_ref(),
            intro.upcast_ref(),
            warning.upcast_ref(),
            steps.upcast_ref(),
            explained.upcast_ref(),
        ] {
            content.append(part);
        }
        let (dialog, error, buttons) = noted("Administrator password", &content, "error");
        // Beside the buttons, so that a long list of steps never hides the field.
        let bottom = error.root.parent().and_downcast::<gtk::Box>();
        let bottom = bottom.expect("the note is above the buttons");
        bottom.set_spacing(8);
        let from_file = FromFile::new();
        bottom.prepend(&from_file.root);
        bottom.prepend(&fields);
        let cancel = gtk::Button::with_mnemonic("_Cancel");
        let go_on = gtk::Button::with_mnemonic("C_ontinue");
        go_on.add_css_class("suggested-action");
        for button in [&cancel, &go_on] {
            button.set_valign(gtk::Align::Center);
            buttons.append(button);
        }
        dialog.set_default_widget(Some(&go_on));
        let close = dialog.closer();
        cancel.connect_clicked(move |_| close());
        Self {
            dialog,
            title,
            intro,
            warning,
            steps,
            question,
            fields,
            field: RefCell::default(),
            explained,
            from_file,
            error: Rc::new(error),
            go_on,
            key: RefCell::default(),
            showing: RefCell::default(),
            count: Cell::new(0),
        }
    }

    /// Shows the first question that waits. Another one takes a new dialog, so that nobody types
    /// the rest of one password into the field of another host.
    fn follow(&self, parent: &impl IsA<gtk::Widget>, questions: &Queue) {
        let front = questions.front();
        if self.key.borrow().as_ref() == front.map(|(key, _)| key) {
            return;
        }
        self.key.take();
        let leave = self.showing.borrow_mut().leave();
        if leave {
            self.dialog.close();
        }
        self.empty();
        let Some((key, dialog)) = front else {
            return;
        };
        let count = self.count.get() + 1;
        self.count.set(count);
        // Otherwise it is shown as soon as the last one is gone.
        if self.showing.borrow_mut().show(count) {
            *self.key.borrow_mut() = Some(key.clone());
            let field = self.set(dialog, questions.limit());
            self.dialog.present_on(parent, &field);
            // The question had the focus for a moment, which selects it.
            self.question.select_region(0, 0);
        }
    }
    fn set(&self, dialog: &Dialog, limit: usize) -> adw::PasswordEntryRow {
        set_text(&self.title, dialog.title);
        set_text(&self.intro, &dialog.intro);
        set_text(&self.warning, &dialog.warning);
        self.warning.set_visible(!dialog.warning.is_empty());
        let (first, more) = dialog.lines();
        let line = |step: &String| (step.clone(), String::new());
        fill(&self.steps, first.iter().map(line));
        if !more.is_empty() {
            let rest = expander(&format!("{} more steps", more.len()));
            for step in more {
                let row = row();
                set_row(&row, step, "");
                rest.add_row(&row);
            }
            self.steps.append(&rest);
        }
        self.steps.set_visible(!dialog.steps.is_empty());
        let question = dialog.question.as_deref().unwrap_or_default();
        set_text(&self.question, question);
        self.question.set_visible(!question.is_empty());
        set_text(&self.explained, &dialog.note);
        self.error.say(dialog.error.unwrap_or_default());
        self.from_file.set(None);
        self.from_file.root.set_visible(dialog.stored);
        self.fields.set_visible(true);
        self.go_on
            .set_label(if dialog.stored { "_Save" } else { "C_ontinue" });
        let field = Field::new(&dialog.label, limit, dialog.stored, &self.error);
        let row = field.row.clone();
        self.fields.append(&row);
        *self.field.borrow_mut() = Some(field);
        row
    }
    /// Nothing that was typed outlives its question.
    fn empty(&self) {
        if let Some(field) = self.field.take() {
            field.row.set_text("");
            self.fields.remove(&field.row);
        }
        self.from_file.set(None);
    }
    /// The value is that of a file now, and what was typed is gone.
    fn take_file(&self, source: Source, value: Secret) {
        if let Some(field) = &*self.field.borrow() {
            field.row.set_text("");
        }
        self.error
            .say(secret::line_break(&value).unwrap_or_default());
        self.from_file.set(Some((source, value)));
        self.fields.set_visible(false);
        self.from_file.remove.grab_focus();
    }
    fn leave_file(&self) {
        self.from_file.set(None);
        self.fields.set_visible(true);
        self.unfit("");
    }
    /// A copy to send, and the file that it is from.
    fn value(&self) -> (Secret, Option<Source>) {
        if let Some((source, value)) = &*self.from_file.value.borrow() {
            return (Secret::new(value.expose().to_vec()), Some(source.clone()));
        }
        (self.typed(), None)
    }
    fn typed(&self) -> Secret {
        let field = self.field.borrow();
        let empty = || Secret::new(vec![]);
        field.as_ref().map_or_else(empty, Field::typed)
    }
    fn unfit(&self, text: &str) {
        self.error.say(text);
        if let Some(field) = &*self.field.borrow() {
            field.row.grab_focus();
        }
    }
}

#[cfg(test)]
thread_local! {
    /// The file that the next press of "Choose file…" gets.
    pub static CHOSEN: std::cell::Cell<Option<std::path::PathBuf>> = const { std::cell::Cell::new(None) };
}

/// A value can come from a file instead of the field, never from both.
struct FromFile {
    root: gtk::Box,
    choose: gtk::Button,
    list: gtk::ListBox,
    row: adw::ActionRow,
    remove: gtk::Button,
    value: RefCell<Option<(Source, Secret)>>,
}
impl FromFile {
    fn new() -> Self {
        let root = gtk::Box::new(Orientation::Vertical, 8);
        let choose = gtk::Button::with_mnemonic("Choose _file…");
        choose.set_halign(gtk::Align::Start);
        let (list, row) = (boxed(), row());
        let remove = gtk::Button::with_mnemonic("_Enter instead");
        remove.set_valign(gtk::Align::Center);
        row.add_suffix(&remove);
        list.append(&row);
        root.append(&choose);
        root.append(&list);
        Self {
            root,
            choose,
            list,
            row,
            remove,
            value: RefCell::default(),
        }
    }
    fn set(&self, value: Option<(Source, Secret)>) {
        self.choose.set_visible(value.is_none());
        self.list.set_visible(value.is_some());
        if let Some((source, value)) = &value {
            let size = format!("{} bytes", value.len());
            set_row(&self.row, &source.name(), &size);
        }
        *self.value.borrow_mut() = value;
    }
}

/// The hidden field. What is typed goes to [`Typed`]; GTK gets as many dots.
struct Field {
    row: adw::PasswordEntryRow,
    held: Rc<Held>,
}
struct Held {
    typed: RefCell<Typed>,
    /// Set while the field gets its dots, or the text that its button shows.
    own: Cell<bool>,
    note: Rc<Note>,
    /// The note is about the last edit.
    noted: Cell<bool>,
    /// The host stores what is typed, also a line break.
    stored: bool,
}
impl Field {
    fn new(label: &str, limit: usize, stored: bool, note: &Rc<Note>) -> Self {
        let row = adw::PasswordEntryRow::builder()
            .use_markup(false)
            .title(label)
            .activates_default(true)
            .build();
        let text: gtk::Text = row.delegate().and_downcast().expect("the row has a text");
        // It would bring dots back that stand for nothing.
        text.set_enable_undo(false);
        let held = Rc::new(Held {
            typed: RefCell::new(Typed::new(limit)),
            own: Cell::new(false),
            note: note.clone(),
            noted: Cell::new(false),
            stored,
        });
        let to = held.clone();
        text.connect_insert_text(move |text, new, position| {
            if !to.own.get() {
                to.insert(text, new, position);
            }
        });
        let to = held.clone();
        text.connect_delete_text(move |_, start, end| {
            if !to.own.get() {
                to.typed.borrow_mut().remove(place(start), place(end));
                to.accepted();
            }
        });
        let to = held.clone();
        // Once for a whole edit, also if it replaces a selection.
        text.connect_changed(move |text| {
            if !to.own.get() {
                to.settle(text);
            }
        });
        let to = held.clone();
        text.connect_visibility_notify(move |text| to.swap(text));
        Self { row, held }
    }
    fn typed(&self) -> Secret {
        self.held.typed.borrow().secret()
    }
}
impl Held {
    fn insert(&self, text: &gtk::Text, new: &str, position: &mut i32) {
        let inserted = self.typed.borrow_mut().insert(place(*position), new);
        match inserted {
            // GTK inserts it.
            Ok(()) if readable(text) => self.accepted(),
            Ok(()) => {
                text.stop_signal_emission_by_name("insert-text");
                self.own.set(true);
                text.insert_text(&password::dots(new), position);
                self.own.set(false);
                self.accepted();
                self.settle(text);
            }
            Err(back) => {
                text.stop_signal_emission_by_name("insert-text");
                *position = i32::try_from(back.start).unwrap_or(-1);
                self.own.set(true);
                self.put(text, back, position);
                self.own.set(false);
                self.say(password::TOO_LONG);
                self.settle(text);
            }
        }
        *position = (*position).min(i32::from(text.text_length()));
    }
    /// The button shows the text or hides it. The cursor and the selection stay.
    fn swap(&self, text: &gtk::Text) {
        let cursor = text.position();
        let other = text
            .selection_bounds()
            .map_or(cursor, |(start, end)| start + end - cursor);
        self.own.set(true);
        text.set_text("");
        let all = 0..self.typed.borrow().count();
        self.put(text, all, &mut 0);
        self.own.set(false);
        text.select_region(other, cursor);
        self.settle(text);
    }
    fn put(&self, text: &gtk::Text, range: Range<usize>, position: &mut i32) {
        let shown = self.typed.borrow().shown(range, readable(text));
        let length = i32::try_from(shown.len() - 1).unwrap_or(0);
        let field = text.upcast_ref::<gtk::Editable>();
        // The safe call would make a copy and free it as it is.
        // SAFETY: the text has this length and a zero byte behind it, and outlives the call.
        unsafe {
            gtk::ffi::gtk_editable_insert_text(
                field.to_glib_none().0,
                shown.expose().as_ptr().cast(),
                length,
                position,
            );
        }
    }
    /// The edit is complete. The field must show as many characters as would be sent.
    fn settle(&self, text: &gtk::Text) {
        self.typed.borrow_mut().edited();
        if usize::from(text.text_length()) != self.typed.borrow().count() {
            self.typed.borrow_mut().clear();
            self.own.set(true);
            text.set_text("");
            self.own.set(false);
            self.say(password::EMPTIED);
        }
        // What went wrong with the edit comes first.
        if self.stored && !self.noted.get() {
            let hint = secret::typed_line_break(&self.typed.borrow().secret());
            if let Some(hint) = hint {
                self.say(hint);
            }
        }
    }
    fn say(&self, what: &str) {
        self.note.say(what);
        self.noted.set(true);
    }
    fn accepted(&self) {
        if self.noted.take() {
            self.note.say("");
        }
    }
}
fn readable(text: &gtk::Text) -> bool {
    text.property("visibility")
}
/// GTK says -1 for the end.
fn place(position: i32) -> usize {
    usize::try_from(position).unwrap_or(usize::MAX)
}

impl Window {
    pub(super) fn connect_password(&self) {
        self.on_click(&self.password.go_on, Self::answer_password);
        self.on_click(&self.password.from_file.choose, Self::choose_secret_file);
        self.on_click(&self.password.from_file.remove, |view| {
            view.password.leave_file();
        });
        let weak = self.weak.borrow().clone();
        self.password.dialog.connect_closed(move |_| {
            let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) else {
                return;
            };
            let closed = view.password.showing.borrow_mut().closed();
            let key = view.password.key.borrow().clone();
            match key {
                Some(key) if matches!(closed, Closed::ByUser(_)) => view.cancel_password(&key),
                _ => view.follow_password(),
            }
        });
    }

    /// Shows the question that is first now, and who waits for it.
    fn follow_password(&self) {
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            let id = operation.operation_id.as_deref();
            let asks = id.is_some_and(|id| self.questions.borrow().asks_for(id));
            operation.root.asking = asks && operation.submitted();
        }
        self.password.follow(&self.window, &self.questions.borrow());
        self.render_operation();
    }

    /// This computer has a question, or it needs no answer any more.
    pub(super) fn password_event(&self, event: Event) {
        match event {
            Event::Asked(question) => {
                let dialog = {
                    let operation = self.operation.borrow();
                    let works = operation.iter().filter_map(|one| one.root.work.as_ref());
                    Dialog::local(&question, works)
                };
                let key = Key::Question(question.id);
                self.questions.borrow_mut().add(key, dialog, question.reply);
            }
            Event::Closed(id) => {
                self.questions.borrow_mut().remove(&Key::Question(id));
            }
        }
        self.follow_password();
    }

    /// The intent of the plan of this operation is saved, so its stream can go on.
    pub(super) fn send_stream(&self, id: &str) {
        let (stream, dialog) = {
            let mut operation = self.operation.borrow_mut();
            let Some(operation) = operation.as_mut() else {
                return;
            };
            let Some(stream) = operation.root.stream.take() else {
                return;
            };
            let root = &operation.root;
            let expires = stream.expires();
            let dialog = match (&root.secret, &root.work) {
                (Some(value), _) => Some(value.sheet.dialog(operation.place(), id, expires)),
                (None, Some(work)) => Some(Dialog::server(&operation.task.host, work, expires)),
                _ => None,
            };
            (stream, dialog)
        };
        // What is told about the stream from now on comes after the question is in the queue.
        let reply = self.worker.borrow().send(stream);
        if let Some((reply, dialog)) = reply.zip(dialog) {
            let key = Key::Stream(id.into());
            self.questions.borrow_mut().add(key, dialog, reply);
        }
        self.follow_password();
    }

    /// The stream of a server ended. That matters only while its question is open.
    pub(super) fn stream_lost(&self, id: &str) {
        let key = Key::Stream(id.into());
        let told = self.questions.borrow_mut().lose(&key, Instant::now());
        if let Some(told) = told {
            self.not_sent(id, told, false);
            self.follow_password();
        }
    }

    fn answer_password(&self) {
        let Some(key) = self.password.key.borrow().clone() else {
            return;
        };
        let (value, source) = self.password.value();
        let answered = self.questions.borrow_mut().answer(&key, value);
        if let Err(unfit) = answered {
            self.password.unfit(password::unfit(unfit));
            return;
        }
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.root.given |= operation.root.asking;
            // This computer can ask for its own password meanwhile, which has no file.
            let value = operation.root.secret.as_mut();
            if let Some(value) = value.filter(|_| matches!(key, Key::Stream(_))) {
                value.source = source;
            }
        }
        self.follow_password();
    }

    fn choose_secret_file(&self) {
        // The dialog for files is one of the system, which a test cannot press.
        #[cfg(test)]
        if let (Some(key), Some(path)) = (self.password.key.borrow().clone(), CHOSEN.take()) {
            return self.read_secret_file(key, path);
        }
        let chooser = gtk::FileDialog::builder()
            .title("Choose the file with the secret")
            .modal(true)
            .build();
        let weak = self.weak.borrow().clone();
        let key = self.password.key.borrow().clone();
        chooser.open(Some(&self.window), gio::Cancellable::NONE, move |chosen| {
            let view = weak.upgrade().filter(|view| !view.closing.get());
            let path = chosen.ok().and_then(|file| file.path());
            if let (Some(view), Some(key), Some(path)) = (view, key, path) {
                view.read_secret_file(key, path);
            }
        });
    }
    /// Reads it off the thread of the window: the file can be on a slow disk.
    fn read_secret_file(&self, key: Key, path: std::path::PathBuf) {
        let weak = self.weak.borrow().clone();
        let limit = self.questions.borrow().limit();
        glib::spawn_future_local(async move {
            let read = move || {
                let (value, file) = veranda_lib::secret_input::from_file(&path, limit)?;
                Ok::<_, NativeError>((Source::new(file), value))
            };
            let read = gio::spawn_blocking(read).await;
            let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) else {
                return;
            };
            // Another question has another limit, and its user chose no file.
            if view.password.key.borrow().as_ref() != Some(&key) {
                return;
            }
            match read {
                Ok(Ok((source, value))) => view.password.take_file(source, value),
                Ok(Err(error)) => view.password.unfit(&error.message),
                Err(_) => view.password.unfit("Veranda cannot read this file."),
            }
        });
    }

    /// The value is on the host, and the user may not want to keep the file that had it.
    pub(super) fn ask_delete_source(&self) {
        let (source, host) = {
            let operation = self.operation.borrow();
            let Some(operation) = operation.as_ref() else {
                return;
            };
            let Some(source) = operation.source().cloned() else {
                return;
            };
            (source, operation.place().to_string())
        };
        let question = adw::AlertDialog::new(
            Some(&format!("Delete {}?", visible(&source.name()))),
            Some(&format!("The file is deleted from this computer and cannot be brought back. The value stays stored on {}.", visible(&host))),
        );
        question.add_responses(&[("keep", "_Keep file"), ("delete", "_Delete file")]);
        question.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        question.set_default_response(Some("keep"));
        question.set_close_response("keep");
        let weak = self.weak.borrow().clone();
        question.connect_response(None, move |_, answer| {
            if let Some(view) = weak.upgrade().filter(|_| answer == "delete") {
                view.delete_source(source.clone());
            }
        });
        question.present(Some(&self.window));
    }
    /// Off the thread of the window: the file can be on a slow disk.
    fn delete_source(&self, source: Source) {
        let weak = self.weak.borrow().clone();
        glib::spawn_future_local(async move {
            let file = source.clone();
            let end = gio::spawn_blocking(move || file.delete()).await;
            let Some(view) = weak.upgrade().filter(|view| !view.closing.get()) else {
                return;
            };
            let (text, stays) = secret::deleted(end.unwrap_or(Deletion::Failed));
            let mut operation = view.operation.borrow_mut();
            let same = operation
                .as_mut()
                .filter(|one| !stays && one.source() == Some(&source));
            if let Some(operation) = same {
                operation.forget_source();
            }
            drop(operation);
            view.render_operation();
            view.notice(text);
        });
    }

    /// The user wants no operation without a password. Nothing is repeated.
    fn cancel_password(&self, key: &Key) {
        let cancelled = self.questions.borrow_mut().cancel(key);
        match key {
            Key::Stream(id) => {
                let operation = self.operation.borrow();
                let stores = operation
                    .as_ref()
                    .is_some_and(|one| one.root.secret.is_some());
                drop(operation);
                let told = match stores {
                    true => secret::cancelled(),
                    false => password::dialog_cancelled(false),
                };
                self.not_sent(id, told, true);
            }
            Key::Question(_) => {
                let mut operation = self.operation.borrow_mut();
                let named = operation.as_mut().filter(|operation| {
                    let id = operation.operation_id.as_ref();
                    operation.submitted() && id.is_some_and(|id| cancelled.contains(id))
                });
                if let Some(operation) = named {
                    operation.declined();
                }
            }
        }
        self.follow_password();
    }

    /// Ends the stream of the running operation. Returns whether it has one. A question that is
    /// open goes first, because the end of the stream would explain it differently.
    pub(super) fn cancel_stream(&self) -> bool {
        let id = {
            let operation = self.operation.borrow();
            let running = operation.as_ref().filter(|one| one.root.streamed);
            running.and_then(|operation| operation.cancel_target().map(str::to_owned))
        };
        let Some(id) = id else {
            return false;
        };
        let key = Key::Stream(id);
        if self
            .questions
            .borrow()
            .front()
            .is_some_and(|(front, _)| *front == key)
        {
            self.cancel_password(&key);
            return true;
        }
        if let Some(planning) = &*self.planning.borrow() {
            planning.cancel();
        }
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.cancel_admitted();
        }
        true
    }

    /// A confirmed plan of a server was not sent, so its saved intent is no unknown outcome.
    fn not_sent(&self, id: &str, told: Told, by_user: bool) {
        self.forget_intent(id);
        let mut operation = self.operation.borrow_mut();
        let named = |operation: &&mut Operation| operation.operation_id.as_deref() == Some(id);
        let kept = operation.as_mut().filter(named).map(|operation| {
            operation.not_sent(told, by_user);
        });
        drop(operation);
        if kept.is_some() {
            self.shared_ended(End::NotStarted);
        }
        self.withdraw_close_question();
    }
    fn forget_intent(&self, id: &str) {
        let proof = NotSubmitted(NativeError::new(
            "not_sent",
            "Nothing was sent to the host.",
        ));
        self.state.borrow_mut().not_submitted(id, &proof);
        self.save_state();
    }

    /// The window closes: nobody answers any more, and a plan that was not sent never is.
    pub(super) fn leave_password(&self) {
        let mut operation = self.operation.borrow_mut();
        let unsent = operation.as_mut().and_then(Operation::leave_unsent);
        drop(operation);
        if let Some(id) = unsent {
            self.forget_intent(&id);
        }
        self.questions.borrow_mut().clear();
        self.password.empty();
        self.password.dialog.close();
    }
}
