//! The line of a dialog that says what is in the way of its button.
use super::rows::*;
use adw::prelude::*;
use gtk::Orientation;

pub struct Note {
    pub root: gtk::Box,
    text: gtk::Label,
    /// Reads the host once more.
    pub again: gtk::Button,
}
impl Note {
    pub fn new(class: &str) -> Self {
        let text = text(class);
        text.set_accessible_role(gtk::AccessibleRole::Status);
        text.set_hexpand(true);
        let button = gtk::Button::with_mnemonic("_Try again");
        button.set_valign(gtk::Align::Center);
        let root = gtk::Box::new(Orientation::Horizontal, 12);
        root.append(&text);
        root.append(&button);
        let note = Self {
            root,
            text,
            again: button,
        };
        note.say("");
        note
    }
    pub fn say(&self, text: &str) {
        self.set(text, false);
    }
    /// The dialog has an answer that is not the one of now. `reading` tells that the next one is
    /// on its way; otherwise only the user can ask for it.
    pub fn old(&self, reading: bool) {
        if reading {
            self.say("The host is being read again. One moment.");
        } else {
            self.set("This is what was last seen.", true);
        }
    }
    pub fn set(&self, text: &str, again: bool) {
        set_text(&self.text, text);
        // A button that leaves takes the keyboard out of the dialog with it.
        if !again && self.again.is_focus() {
            if let Some(dialog) = self.again.ancestor(adw::Dialog::static_type()) {
                dialog.child_focus(gtk::DirectionType::TabBackward);
            }
        }
        self.again.set_visible(again);
        self.root.set_visible(!text.is_empty());
    }
}
