//! Naming a new yard and what it starts from. The plan of the host shows the rest.
use super::action::{Action, Callback, Sender};
use super::note::Note;
use super::popup::Popup;
use super::rows::*;
use super::settings::Object;
use adw::prelude::*;
use gtk::Orientation;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use subyard_veranda::checks::{Known, Missing};
use subyard_veranda::sections::Gate;
use subyard_veranda::state::{Scope, CREATE_NAME, CREATE_PRESET};
use veranda_lib::client::Profile;

const CHOOSE: &str = "Choose…";

pub struct CreateDialog {
    pub dialog: Popup,
    origin: gtk::Label,
    fields: gtk::ListBox,
    name: adw::EntryRow,
    preset: adw::ComboRow,
    note: Note,
    review: gtk::Button,
    /// The items of the choice; without a name nothing is chosen yet.
    presets: RefCell<Vec<Option<String>>>,
    /// The names that the host has already.
    taken: RefCell<Vec<String>>,
    connection: RefCell<Option<String>>,
    /// The host answered and takes new yards now.
    usable: Cell<bool>,
    writing: Cell<bool>,
    sender: Sender,
}
impl CreateDialog {
    pub fn new() -> Rc<Self> {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        title.set_text("Create yard");
        let origin = quiet_text("");
        let fields = boxed();
        let name = entry_row();
        name.set_title("Yard name");
        let preset = combo_row();
        preset.set_title("Start from");
        fields.append(&name);
        fields.append(&preset);
        let sender = Sender::default();
        content.append(&title);
        content.append(&origin);
        content.append(&fields);
        let (dialog, note, buttons) =
            super::operation_bar::noted("Create yard", &content, "dim-label");
        let send = sender.clone();
        note.again.connect_clicked(move |_| send.send(Action::Read));
        let review = gtk::Button::with_mnemonic("_Review plan");
        review.add_css_class("suggested-action");
        buttons.append(&review);
        let view = Rc::new(Self {
            dialog,
            origin,
            fields,
            name,
            preset,
            note,
            review,
            presets: RefCell::default(),
            taken: RefCell::default(),
            connection: RefCell::default(),
            usable: Cell::new(false),
            writing: Cell::new(false),
            sender,
        });
        let act = |act: fn(&Self)| {
            let weak = Rc::downgrade(&view);
            move || {
                if let Some(view) = weak.upgrade().filter(|view| !view.writing.get()) {
                    act(&view);
                }
            }
        };
        let named = act(|view| {
            view.sender
                .send(Action::Draft(CREATE_NAME.into(), view.name.text().into()));
            view.check();
        });
        view.name.connect_changed(move |_| named());
        let weak = Rc::downgrade(&view);
        on_choice(&view.preset, &view.sender, move || {
            let view = weak.upgrade().filter(|view| !view.writing.get())?;
            view.check();
            Some(Action::Draft(CREATE_PRESET.into(), view.chosen()?))
        });
        let ask = act(Self::ask);
        view.review.connect_clicked(move |_| ask());
        let ask = act(|view| {
            if view.review.is_sensitive() {
                view.ask();
            }
        });
        view.name.connect_entry_activated(move |_| ask());
        view
    }
    fn chosen(&self) -> Option<String> {
        let presets = self.presets.borrow();
        presets
            .get(self.preset.selected() as usize)
            .cloned()
            .flatten()
    }
    fn ask(&self) {
        let yard = self.name.text().trim().to_owned();
        if let Some(preset) = self.chosen() {
            let scope = Scope {
                connection: self.connection.borrow().clone(),
                yard: Some(yard),
            };
            let arguments = vec!["--profile".into(), preset];
            self.sender
                .send(Action::Plan(scope, "init".into(), arguments));
        }
    }
    /// Whether the plan can be asked for, and what is in the way.
    fn check(&self) {
        let name = self.name.text();
        let name = name.trim();
        let taken = self.taken.borrow().iter().any(|yard| yard == name);
        if taken {
            self.note
                .say("This host has a yard with that name already.");
        } else if self.usable.get() {
            self.note
                .say("The plan shows what is created before anything happens.");
        }
        let ready = self.usable.get() && !taken && !name.is_empty() && self.chosen().is_some();
        self.review.set_sensitive(ready);
    }

    /// `yards` are those that the host has.
    pub fn render(
        &self,
        object: &Object<'_>,
        gate: &Gate,
        known: Known<'_, Vec<Profile>>,
        yards: Vec<String>,
        callback: Callback,
    ) {
        self.sender.set(callback);
        *self.connection.borrow_mut() = object.scope.connection.clone();
        *self.taken.borrow_mut() = yards;
        let origin = subyard_veranda::wording::on(object.host);
        set_text(&self.origin, &format!("It is made {origin}."));
        let draft = |field| object.key.and_then(|key| object.state.value(key, field));
        self.writing.set(true);
        let name = draft(CREATE_NAME).unwrap_or_default();
        if self.name.text() != name {
            self.name.set_text(name);
        }
        let (profiles, missing) = known.split(object.state.advanced);
        // Nothing of another host is offered while the list of this one is still to come.
        let offered = profiles.into_iter().flatten();
        let mut presets: Vec<_> = offered
            .filter(|profile| profile.has_yard_preset())
            .map(|profile| Some(profile.name().to_owned()))
            .collect();
        // The dialog serves every host, so the choice is the one saved for this host and never
        // what the row happens to show.
        let before = draft(CREATE_PRESET).map(str::to_owned);
        let gone = before.is_some() && !presets.contains(&before);
        // A choice that the host does not offer any more is not replaced in silence, and a row
        // always has one of its items selected.
        if gone && !presets.is_empty() {
            presets.insert(0, None);
        }
        let index = presets.iter().position(|name| *name == before);
        let index = index.unwrap_or(0) as u32;
        if *self.presets.borrow() != presets {
            let names = presets.iter().map(|name| name.as_deref().unwrap_or(CHOOSE));
            let names: Vec<_> = names.collect();
            self.preset.set_model(Some(&gtk::StringList::new(&names)));
            *self.presets.borrow_mut() = presets;
        }
        if self.preset.selected() != index {
            self.preset.set_selected(index);
        }
        self.writing.set(false);
        self.fields.set_sensitive(object.writable);
        self.usable
            .set(gate.open && known.current && profiles.is_some());
        let empty = profiles.is_some() && self.presets.borrow().is_empty();
        if let Some(reason) = gate.reason.clone().or(missing.map(Missing::text)) {
            self.note.say(&reason);
        } else if !known.current || profiles.is_none() {
            self.note.old(object.reading);
        } else if empty {
            self.note
                .say("This host offers nothing that a yard can start from.");
        } else {
            // The banner of the window says why nothing can be created now.
            self.note.say("");
        }
        self.check();
    }
    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.set_focus(Some(&self.name));
        self.dialog.present(parent);
        self.name.grab_focus();
    }
}
