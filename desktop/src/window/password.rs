//! The dialog for the administrator password. It belongs to its operation, not to the page behind
//! it: it opens over whatever is shown and stays there when that changes.
use super::note::Note;
use super::operation_bar::{fill, noted};
use super::rows::*;
use super::*;
use gtk::glib::translate::ToGlibPtr;
use std::ops::Range;
use std::time::Instant;
use subyard_veranda::operation::{Closed, Showing};
use subyard_veranda::password::{self, Dialog, Key, Told, Typed};
use subyard_veranda::worker::NotSubmitted;
use veranda_lib::askpass::Event;
use veranda_lib::protected::Secret;

pub struct PasswordDialog {
    dialog: Popup,
    title: gtk::Label,
    intro: gtk::Label,
    steps: gtk::ListBox,
    question: gtk::Label,
    fields: gtk::ListBox,
    /// A new one for each question, so that nothing of the last one is left, also not that its
    /// text was shown.
    field: RefCell<Option<Field>>,
    explained: gtk::Label,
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
        let (steps, fields) = (boxed(), boxed());
        // As long as the computer makes it: it scrolls, and the keyboard reaches it.
        let question = text("heading");
        question.set_selectable(true);
        let explained = text("dim-label");
        for part in [
            title.upcast_ref::<gtk::Widget>(),
            question.upcast_ref(),
            intro.upcast_ref(),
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
            steps,
            question,
            fields,
            field: RefCell::default(),
            explained,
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
        let (first, more) = password::folded(&dialog.steps);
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
        let field = Field::new(&dialog.label, limit, &self.error);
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
}
impl Field {
    fn new(label: &str, limit: usize, note: &Rc<Note>) -> Self {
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
        let pair = {
            let mut operation = self.operation.borrow_mut();
            let operation = operation.as_mut().filter(|one| one.pair.is_some());
            operation.and_then(|one| one.root.stream.take().zip(one.pair.clone()))
        };
        if let Some((stream, pair)) = pair {
            self.send_pairing(id, stream, pair.to);
            return;
        }
        let (stream, dialog) = {
            let mut operation = self.operation.borrow_mut();
            let Some(operation) = operation.as_mut() else {
                return;
            };
            let Some(stream) = operation.root.stream.take() else {
                return;
            };
            let work = operation.root.work.as_ref();
            let expires = stream.expires();
            let dialog = work.map(|work| Dialog::server(&operation.task.host, work, expires));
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
        let answered = self
            .questions
            .borrow_mut()
            .answer(&key, self.password.typed());
        if let Err(unfit) = answered {
            self.password.unfit(password::unfit(unfit));
            return;
        }
        if let Some(operation) = self.operation.borrow_mut().as_mut() {
            operation.root.given |= operation.root.asking;
        }
        self.follow_password();
    }

    /// The user wants no operation without a password. Nothing is repeated.
    fn cancel_password(&self, key: &Key) {
        let cancelled = self.questions.borrow_mut().cancel(key);
        match key {
            Key::Stream(id) => self.not_sent(id, password::dialog_cancelled(false), true),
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
    pub(super) fn not_sent(&self, id: &str, told: Told, by_user: bool) {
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
    pub(super) fn forget_intent(&self, id: &str) {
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
