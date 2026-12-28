//! The dialog for the administrator password. It belongs to its operation, not to the page behind
//! it: it opens over whatever is shown and stays there when that changes.
use super::note::Note;
use super::operation_bar::{fill, noted};
use super::rows::*;
use super::*;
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
    error: Note,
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
        let question = text("heading");
        let explained = text("dim-label");
        for part in [
            title.upcast_ref::<gtk::Widget>(),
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
        bottom.prepend(&question);
        let cancel = gtk::Button::with_mnemonic("_Cancel");
        let go_on = gtk::Button::with_mnemonic("C_ontinue");
        go_on.add_css_class("suggested-action");
        for button in [&cancel, &go_on] {
            button.set_valign(gtk::Align::Center);
            buttons.append(button);
        }
        dialog.set_default_widget(Some(&go_on));
        let shown = dialog.clone();
        cancel.connect_clicked(move |_| shown.close());
        Self {
            dialog,
            title,
            intro,
            steps,
            question,
            fields,
            field: RefCell::default(),
            explained,
            error,
            go_on,
            key: RefCell::default(),
            showing: RefCell::default(),
            count: Cell::new(0),
        }
    }

    /// Shows the first question that waits. Another one takes a new dialog, so that nobody types
    /// the rest of one password into the field of another host.
    fn follow(&self, parent: &impl IsA<gtk::Widget>, front: Option<(&Key, &Dialog)>) {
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
            let field = self.set(dialog);
            self.dialog.set_focus(Some(&field));
            self.dialog.present(parent);
            field.grab_focus();
        }
    }
    fn set(&self, dialog: &Dialog) -> adw::PasswordEntryRow {
        set_text(&self.title, dialog.title);
        set_text(&self.intro, &dialog.intro);
        let steps = dialog.steps.iter();
        fill(&self.steps, steps.map(|step| (step.clone(), String::new())));
        self.steps.set_visible(!dialog.steps.is_empty());
        let question = dialog.question.as_deref().unwrap_or_default();
        set_text(&self.question, question);
        self.question.set_visible(!question.is_empty());
        set_text(&self.explained, &dialog.note);
        self.error.say(dialog.error.unwrap_or_default());
        let field = Field::new(&dialog.label);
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
    typed: Rc<RefCell<Typed>>,
}
impl Field {
    fn new(label: &str) -> Self {
        let row = adw::PasswordEntryRow::builder()
            .use_markup(false)
            .title(label)
            .activates_default(true)
            .build();
        let text: gtk::Text = row.delegate().and_downcast().expect("the row has a text");
        // It would bring dots back that stand for nothing.
        text.set_enable_undo(false);
        let typed = Rc::new(RefCell::new(Typed::default()));
        // Set while the field gets its dots, or the text that its button shows.
        let own = Rc::new(Cell::new(false));
        let (keep, quiet) = (typed.clone(), own.clone());
        text.connect_insert_text(move |text, new, position| {
            if quiet.get() {
                return;
            }
            let at = usize::try_from(*position).unwrap_or(usize::MAX);
            keep.borrow_mut().insert(at, new);
            if !readable(text) {
                text.stop_signal_emission_by_name("insert-text");
                quiet.set(true);
                text.insert_text(&password::dots(new), position);
                quiet.set(false);
            }
        });
        let (keep, quiet) = (typed.clone(), own.clone());
        text.connect_delete_text(move |_, start, end| {
            if !quiet.get() {
                let at = |position| usize::try_from(position).unwrap_or(usize::MAX);
                keep.borrow_mut().remove(at(start), at(end));
            }
        });
        let keep = typed.clone();
        text.connect_visibility_notify(move |text| {
            let content = if readable(text) {
                keep.borrow().readable().to_owned()
            } else {
                keep.borrow().dots()
            };
            let position = text.position();
            own.set(true);
            text.set_text(&content);
            own.set(false);
            text.set_position(position);
        });
        Self { row, typed }
    }
    fn typed(&self) -> Secret {
        self.typed.borrow().secret()
    }
}
fn readable(text: &gtk::Text) -> bool {
    text.property("visibility")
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
        self.password
            .follow(&self.window, self.questions.borrow().front());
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
    fn not_sent(&self, id: &str, told: Told, by_user: bool) {
        self.forget_intent(id);
        let mut operation = self.operation.borrow_mut();
        let named = |operation: &&mut Operation| operation.operation_id.as_deref() == Some(id);
        if let Some(operation) = operation.as_mut().filter(named) {
            operation.not_sent(told, by_user);
        }
        drop(operation);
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
