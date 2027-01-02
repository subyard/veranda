//! The forms that lead to a plan for a secret: its name, or the fields of a connection. None of
//! them takes the secret itself: that is asked for after the plan is confirmed.
use super::action::{Action, Callback, Sender};
use super::note::Note;
use super::popup::Popup;
use super::rows::*;
use super::settings::Object;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::connection::Connection;
use subyard_veranda::sections::Gate;
use subyard_veranda::state::{Scope, StateKey};
use subyard_veranda::wording::on;
use veranda_lib::credentials::{Change, NewCredential};
use veranda_lib::profile_setup::Form;

/// The parts that both forms have.
struct Sheet {
    dialog: Popup,
    title: gtk::Label,
    origin: gtk::Label,
    fields: gtk::ListBox,
    note: Note,
    review: gtk::Button,
    scope: RefCell<Option<Scope>>,
    /// The plan can be asked for now, whatever is entered.
    usable: Cell<bool>,
    sender: Sender,
}
impl Sheet {
    fn new(title: &str, about: Option<&gtk::Widget>) -> Self {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let heading = heading("title-2");
        heading.set_text(title);
        let origin = quiet_text("");
        let fields = boxed();
        content.append(&heading);
        content.append(&origin);
        if let Some(about) = about {
            content.append(about);
        }
        content.append(&fields);
        let (dialog, note, buttons) = super::operation_bar::noted(title, &content, "dim-label");
        let sender = Sender::default();
        let send = sender.clone();
        note.again.connect_clicked(move |_| send.send(Action::Read));
        let review = gtk::Button::with_mnemonic("_Review plan");
        review.add_css_class("suggested-action");
        buttons.append(&review);
        Self {
            dialog,
            title: heading,
            origin,
            fields,
            note,
            review,
            scope: RefCell::default(),
            usable: Cell::new(false),
            sender,
        }
    }
    /// Says what is in the way, or else `problem` with what is entered.
    fn check(&self, gate: Option<&Gate>, reading: bool, problem: Result<(), String>, hint: &str) {
        self.review
            .set_sensitive(self.usable.get() && problem.is_ok());
        if let Some(reason) = gate.and_then(|gate| gate.reason.as_ref()) {
            self.note.say(reason);
        } else if !self.usable.get() {
            self.note.old(reading);
        } else {
            self.note.say(match &problem {
                Err(problem) if !problem.is_empty() => problem,
                _ => hint,
            });
        }
    }
    fn ask(&self, command: &str, arguments: Vec<String>) {
        if let Some(scope) = self.scope.borrow().clone().filter(|_| self.usable.get()) {
            self.sender
                .send(Action::Plan(scope, command.into(), arguments));
        }
    }
}

const HINT: &str =
    "You enter the secret after you have confirmed the plan, which shows who can read it.";

/// Names a secret to add to the selected host.
pub struct AddSecretDialog {
    pub dialog: Popup,
    sheet: Sheet,
    name: adw::EntryRow,
    host: RefCell<Option<StateKey>>,
    gate: RefCell<Gate>,
    reading: Cell<bool>,
}
impl AddSecretDialog {
    pub fn new() -> Rc<Self> {
        let sheet = Sheet::new("Add secret", None);
        let name = entry_row();
        name.set_title("Name");
        sheet.fields.append(&name);
        let view = Rc::new(Self {
            dialog: sheet.dialog.clone(),
            sheet,
            name,
            host: RefCell::default(),
            gate: RefCell::default(),
            reading: Cell::new(false),
        });
        let weak = Rc::downgrade(&view);
        view.name.connect_changed(move |_| {
            if let Some(view) = weak.upgrade() {
                view.check();
            }
        });
        let weak = Rc::downgrade(&view);
        let ask = move || {
            if let Some(view) = weak
                .upgrade()
                .filter(|view| view.sheet.review.is_sensitive())
            {
                view.ask();
            }
        };
        let entered = ask.clone();
        view.name.connect_entry_activated(move |_| entered());
        view.sheet.review.connect_clicked(move |_| ask());
        view
    }
    fn change(&self) -> Result<Change, String> {
        let name = self.name.text();
        if name.is_empty() {
            return Err(String::new());
        }
        // The host chooses the kind, which its plan shows.
        let new = NewCredential::new(&name, None).map_err(|error| error.message)?;
        Ok(Change::Add(new))
    }
    fn ask(&self) {
        if let Ok(change) = self.change() {
            self.sheet.ask("keys", change.arguments());
        }
    }
    fn check(&self) {
        let problem = self.change().map(|_| ());
        let hint = format!("The name is not secret: hosts that share secrets see it. {HINT}");
        self.sheet.check(
            Some(&self.gate.borrow()),
            self.reading.get(),
            problem,
            &hint,
        );
    }
    pub fn render(&self, object: &Object<'_>, (gate, usable): &(Gate, bool), callback: Callback) {
        self.sheet.sender.set(callback);
        *self.sheet.scope.borrow_mut() = Some(object.scope.clone());
        if self.host.borrow().as_ref() != object.key {
            *self.host.borrow_mut() = object.key.cloned();
            self.name.set_text("");
        }
        set_text(
            &self.sheet.origin,
            &format!("It is stored {}.", on(object.host)),
        );
        self.sheet.usable.set(gate.open && *usable);
        self.reading.set(object.reading);
        *self.gate.borrow_mut() = gate.clone();
        self.check();
    }
    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.present_on(parent, &self.name);
    }
}

/// The form of an environment that needs a connection. The host describes it.
pub struct ConnectDialog {
    pub dialog: Popup,
    sheet: Sheet,
    about: gtk::Label,
    rows: RefCell<Vec<adw::EntryRow>>,
    /// The yard and the form that the rows were made for.
    made_for: RefCell<Option<(StateKey, Form)>>,
    /// What was entered went with the fields that the host changed.
    emptied: Cell<bool>,
    yard: RefCell<Option<StateKey>>,
    connections: RefCell<Vec<Connection>>,
    gate: RefCell<Gate>,
    reading: Cell<bool>,
}
impl ConnectDialog {
    pub fn new() -> Rc<Self> {
        let about = text("body");
        let sheet = Sheet::new("Connect", Some(about.upcast_ref()));
        let view = Rc::new(Self {
            dialog: sheet.dialog.clone(),
            sheet,
            about,
            rows: RefCell::default(),
            made_for: RefCell::default(),
            yard: RefCell::default(),
            connections: RefCell::default(),
            gate: RefCell::default(),
            reading: Cell::new(false),
            emptied: Cell::new(false),
        });
        let weak = Rc::downgrade(&view);
        view.sheet.review.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.ask();
            }
        });
        view
    }
    /// The request, or the first thing that is wrong with what is entered.
    fn request(&self) -> Result<Vec<String>, String> {
        let made_for = self.made_for.borrow();
        // The rows stand for the fields of this form and of no other.
        let form = made_for
            .as_ref()
            .filter(|(yard, form)| {
                self.yard.borrow().as_ref() == Some(yard)
                    && self.offered(form.profile()).as_ref() == Some(form)
            })
            .map(|(_, form)| form)
            .ok_or("This connection is not offered here now.")?;
        let rows = self.rows.borrow();
        let values: Vec<_> = rows
            .iter()
            .map(|row| row.text().trim().to_owned())
            .collect();
        for (field, value) in form.fields().iter().zip(&values) {
            if let Some(problem) = field.problem(value).filter(|_| !value.is_empty()) {
                return Err(format!("{}: {problem}", field.label()));
            }
        }
        if values.iter().any(String::is_empty) {
            return Err(if self.emptied.get() {
                "The host has changed this form. Enter the values again.".into()
            } else {
                String::new()
            });
        }
        form.arguments(&values).map_err(|error| error.message)
    }
    fn ask(&self) {
        if let Ok(arguments) = self.request() {
            self.sheet.ask("profile", arguments);
        }
    }
    fn check(&self) {
        let problem = self.request().map(|_| ());
        self.sheet
            .check(Some(&self.gate.borrow()), self.reading.get(), problem, HINT);
    }
    pub fn render(
        self: &Rc<Self>,
        object: &Object<'_>,
        connections: Vec<Connection>,
        current: bool,
        callback: Callback,
    ) {
        self.sheet.sender.set(callback);
        *self.sheet.scope.borrow_mut() = Some(object.scope.clone());
        *self.yard.borrow_mut() = object.key.cloned();
        *self.connections.borrow_mut() = connections;
        self.sheet.usable.set(object.changes.open && current);
        self.reading.set(object.reading);
        *self.gate.borrow_mut() = object.changes.clone();
        set_text(
            &self.sheet.origin,
            &format!("The connection is stored {}.", on(object.host)),
        );
        self.renew();
        self.check();
    }
    /// The form as the host describes it now.
    fn offered(&self, profile: &str) -> Option<Form> {
        let connections = self.connections.borrow();
        let found = connections.iter().find(|one| one.profile == profile);
        found.and_then(|one| one.form.clone())
    }
    /// The host can change the fields while the form is open. What was entered goes, so that it
    /// never stands under the name of another field.
    fn renew(self: &Rc<Self>) {
        let (yard, form) = match &*self.made_for.borrow() {
            Some((yard, form)) => (yard.clone(), form.clone()),
            None => return,
        };
        let same = self.yard.borrow().as_ref() == Some(&yard);
        let new = self.offered(form.profile()).filter(|new| *new != form);
        if let Some(new) = new.filter(|_| same) {
            let focused = self.sheet.fields.focus_child().is_some();
            let entered = self.rows.borrow().iter().any(|row| !row.text().is_empty());
            self.make(Some((yard, new)));
            self.emptied.set(entered);
            if let Some(first) = self.rows.borrow().first().filter(|_| focused) {
                first.grab_focus();
            }
        }
    }
    fn make(self: &Rc<Self>, wanted: Option<(StateKey, Form)>) {
        *self.made_for.borrow_mut() = wanted;
        let made_for = self.made_for.borrow();
        let Some((_, form)) = &*made_for else {
            return;
        };
        for old in self.rows.take() {
            self.sheet.fields.remove(&old);
        }
        set_text(&self.sheet.title, form.title());
        // The words of the host are text and never a link.
        set_text(&self.about, &form.instructions().join("\n"));
        self.about.set_visible(!form.instructions().is_empty());
        self.sheet.fields.set_visible(!form.fields().is_empty());
        let rows = form.fields().iter().map(|field| {
            let row = entry_row();
            row.set_title(&visible(field.label()));
            row.set_input_purpose(gtk::InputPurpose::Digits);
            let weak = Rc::downgrade(self);
            row.connect_changed(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.check();
                }
            });
            let weak = Rc::downgrade(self);
            row.connect_entry_activated(move |_| {
                if let Some(view) = weak
                    .upgrade()
                    .filter(|view| view.sheet.review.is_sensitive())
                {
                    view.ask();
                }
            });
            self.sheet.fields.append(&row);
            row
        });
        *self.rows.borrow_mut() = rows.collect();
    }
    pub fn show(self: &Rc<Self>, parent: &impl IsA<gtk::Widget>, profile: &str) {
        let wanted = self.yard.borrow().clone().zip(self.offered(profile));
        self.emptied.set(false);
        if wanted.is_some() && *self.made_for.borrow() != wanted {
            self.make(wanted);
        }
        self.check();
        let rows = self.rows.borrow();
        match rows.first() {
            Some(first) => self.dialog.present_on(parent, first),
            None => self.dialog.present(parent),
        }
    }
}
