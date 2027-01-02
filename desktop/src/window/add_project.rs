//! Naming a Git repository to copy into the open yard. The plan of the host shows the rest.
use super::action::{Action, Callback, Sender};
use super::note::Note;
use super::popup::Popup;
use super::rows::*;
use super::settings::Object;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::sections::{Gate, Section};
use subyard_veranda::state::{Scope, StateKey};
use subyard_veranda::wording::on;
use veranda_lib::actions::{Action as Planned, GitAddress, InputError, ProjectName};
use veranda_lib::local_fleet::{LocalProject, LocalYard};

pub struct AddProjectDialog {
    pub dialog: Popup,
    origin: gtk::Label,
    address: adw::EntryRow,
    name: adw::EntryRow,
    note: Note,
    review: gtk::Button,
    /// Leads to the connection that a private repository needs.
    private: gtk::Box,
    /// The yard that the entries were made for. Another one starts with empty fields. They are
    /// not saved: an address can tell more than the user wants to keep.
    yard: RefCell<Option<StateKey>>,
    scope: RefCell<Option<Scope>>,
    /// What the yard has already.
    projects: RefCell<Vec<LocalProject>>,
    /// The free name that Veranda wrote into the field, until the user changes it.
    proposed: RefCell<Option<String>>,
    /// The address had a password and was taken out of the field.
    refused: Cell<bool>,
    usable: Cell<bool>,
    /// Why nothing can be added now, whatever is entered.
    reason: RefCell<Option<String>>,
    sender: Sender,
}
impl AddProjectDialog {
    pub fn new() -> Rc<Self> {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        title.set_text("Add project");
        let origin = quiet_text("");
        let fields = boxed();
        let address = entry_row();
        address.set_title("Git address");
        address.set_input_purpose(gtk::InputPurpose::Url);
        // Undo would bring back a password that was taken out.
        if let Some(text) = address.delegate().and_downcast::<gtk::Text>() {
            text.set_enable_undo(false);
        }
        let name = entry_row();
        name.set_title("Name in the yard (optional)");
        fields.append(&address);
        fields.append(&name);
        content.append(&title);
        content.append(&origin);
        content.append(&fields);
        let private = gtk::Box::new(Orientation::Horizontal, 8);
        private.append(&{
            let text = quiet_text("Private repository on GitHub?");
            text.set_valign(gtk::Align::Center);
            text
        });
        let connect = gtk::Button::with_mnemonic("_GitHub connection…");
        connect.add_css_class("flat");
        private.append(&connect);
        content.append(&private);
        let sender = Sender::default();
        let (dialog, note, buttons) =
            super::operation_bar::noted("Add project", &content, "dim-label");
        let (close, send) = (dialog.closer(), sender.clone());
        // The page shows what the host has and offers the form.
        connect.connect_clicked(move |_| {
            close();
            send.send(Action::Open(Section::Environments));
        });
        let send = sender.clone();
        note.again.connect_clicked(move |_| send.send(Action::Read));
        let review = gtk::Button::with_mnemonic("_Review plan");
        review.add_css_class("suggested-action");
        buttons.append(&review);
        let view = Rc::new(Self {
            dialog,
            origin,
            address,
            name,
            note,
            review,
            private,
            yard: RefCell::default(),
            scope: RefCell::default(),
            projects: RefCell::default(),
            proposed: RefCell::default(),
            refused: Cell::new(false),
            usable: Cell::new(false),
            reason: RefCell::default(),
            sender,
        });
        let act = |act: fn(&Self)| {
            let weak = Rc::downgrade(&view);
            move || {
                if let Some(view) = weak.upgrade() {
                    act(&view);
                }
            }
        };
        for field in [&view.address, &view.name] {
            let changed = act(if *field == view.address {
                Self::address_changed
            } else {
                Self::check
            });
            field.connect_changed(move |_| changed());
            let ask = act(|view| {
                if view.review.is_sensitive() {
                    view.ask();
                }
            });
            field.connect_entry_activated(move |_| ask());
        }
        // An unfinished entry can hold the beginning of a password.
        let closed = act(|view| {
            if GitAddress::parse(&view.address.text()).is_err() {
                view.address.set_text("");
            }
        });
        view.dialog.connect_closed(move |_| closed());
        let ask = act(Self::ask);
        view.review.connect_clicked(move |_| ask());
        view
    }
    fn planned(&self) -> Result<Planned, &'static str> {
        let action = Planned::add_project(&self.address.text(), &self.name.text())
            .map_err(|error| error.text())?;
        let request = action.request("");
        let name = request
            .arguments()
            .get(1)
            .map(|name| ProjectName::parse(name));
        if name.is_some_and(|name| name.is_ok_and(|name| name.taken(&self.projects.borrow()))) {
            return Err("This yard has a project with that name already. Enter another name.");
        }
        Ok(action)
    }
    /// A password does not stay in the window, whatever is done next.
    fn address_changed(&self) {
        let address = self.address.text();
        if GitAddress::exposes(&address) {
            self.refused.set(true);
            self.address.set_text("");
            return;
        }
        // Said until there is a whole address, also while the rest of the refused one is typed.
        if GitAddress::parse(&address).is_ok() {
            self.refused.set(false);
        }
        self.propose();
        self.check();
    }
    /// Writes a free name where the one of the address is taken. What the user wrote stays.
    fn propose(&self) {
        let written = self.name.text();
        let proposed = self.proposed.borrow().clone();
        if !written.is_empty() && proposed.as_deref() != Some(&*written) {
            return;
        }
        let address = GitAddress::parse(&self.address.text()).ok();
        let suggested = address.and_then(|address| address.suggested_name());
        let projects = self.projects.borrow();
        let taken = suggested.filter(|name| name.taken(&projects));
        let free = taken.map(|name| name.free(&projects).as_str().to_owned());
        drop(projects);
        let text = free.clone().unwrap_or_default();
        *self.proposed.borrow_mut() = free;
        if written != text {
            self.name.set_text(&text);
        }
    }
    fn ask(&self) {
        let scope = self.scope.borrow().clone();
        if let (Ok(action), Some(scope)) = (self.planned(), scope) {
            self.sender
                .send(Action::of(scope.connection, &action, scope.yard));
        }
    }
    /// Whether the plan can be asked for, and what is in the way.
    fn check(&self) {
        let planned = self.planned();
        self.review
            .set_sensitive(self.usable.get() && planned.is_ok());
        if self.reason.borrow().is_some() || !self.usable.get() {
            return;
        }
        let empty = self.address.text().trim().is_empty();
        let refused = self.refused.get();
        let name = self.name.text();
        let proposed = self.proposed.borrow().as_deref() == Some(&*name);
        self.note.say(match planned {
            Err(_) if refused => InputError::AddressHasPassword.text(),
            Err(reason) if !empty => reason,
            Ok(_) if proposed => {
                "This yard has a project with the name of this address already. You can change the name above."
            }
            _ => "The plan shows what is copied before anything happens.",
        });
    }
    pub fn render(
        &self,
        object: &Object<'_>,
        gate: &Gate,
        yard: Option<&LocalYard>,
        github: bool,
        callback: Callback,
    ) {
        self.sender.set(callback);
        self.private.set_visible(github);
        let same = self.yard.borrow().as_ref() == object.key;
        *self.scope.borrow_mut() = Some(object.scope.clone());
        let projects = yard.map_or(&[][..], |yard| &yard.projects);
        *self.projects.borrow_mut() = projects.to_vec();
        if !same {
            *self.yard.borrow_mut() = object.key.cloned();
            self.clear();
        }
        let name = object.scope.yard.as_deref().unwrap_or_default();
        set_text(
            &self.origin,
            &format!("It is copied to yard {name} {}.", on(object.host)),
        );
        self.usable.set(gate.open);
        *self.reason.borrow_mut() = gate.reason.clone();
        if let Some(reason) = &gate.reason {
            self.note.say(reason);
        } else if !gate.open && object.writable {
            self.note.old(object.reading);
        } else {
            // The banner of the window says why nothing can be changed.
            self.note.say("");
        }
        self.propose();
        self.check();
    }
    /// What was entered is in the yard now.
    pub fn clear(&self) {
        self.refused.set(false);
        self.address.set_text("");
        self.name.set_text("");
    }
    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.set_focus(Some(&self.address));
        self.dialog.present(parent);
        self.address.grab_focus();
    }
}
