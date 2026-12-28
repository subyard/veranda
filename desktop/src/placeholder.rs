//! What stands in place of a section, a block or a host that is not available. The text comes
//! from the client's table of functions; nothing here decides.
use gtk::prelude::*;
use gtk::Orientation;
use veranda_lib::client::Part;

/// The text, shown only while there is one. It has no button: Veranda updates neither itself nor
/// Subyard yet.
pub struct Placeholder {
    pub label: gtk::Label,
}
impl Placeholder {
    pub fn new() -> Self {
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_wrap(true);
        label.set_selectable(true);
        label.set_visible(false);
        Self { label }
    }
    pub fn show(&self, text: Option<&str>) {
        crate::window::rows::set_text(&self.label, text.unwrap_or_default());
        self.label.set_visible(text.is_some());
    }
}

/// A part of a page: its controls, or the placeholder at the same place.
pub struct Block {
    pub root: gtk::Box,
    pub content: gtk::Box,
    placeholder: Placeholder,
}
impl Block {
    pub fn new() -> Self {
        let root = gtk::Box::new(Orientation::Vertical, 12);
        let content = gtk::Box::new(Orientation::Vertical, 12);
        let placeholder = Placeholder::new();
        root.append(&placeholder.label);
        root.append(&content);
        Self {
            root,
            content,
            placeholder,
        }
    }
    pub fn available(&self) {
        self.placeholder.show(None);
        self.content.set_visible(true);
    }
    /// The host does not offer this. The forms and their drafts are kept out of sight.
    pub fn unavailable(&self, text: &str) {
        self.placeholder.show(Some(text));
        self.content.set_visible(false);
    }
    /// This read failed. Editors stay, so that a draft can be finished.
    fn failed(&self, text: &str) {
        self.placeholder.show(Some(text));
        self.content.set_visible(true);
    }
    /// The value of a part that was read; otherwise its text is shown.
    pub fn part<'a, T>(&self, part: &'a Part<T>) -> Option<&'a T> {
        match part {
            Part::Read(value) => {
                self.available();
                return Some(value);
            }
            Part::Unavailable(answer) => self.unavailable(&answer.text),
            Part::Failed(error) => self.failed(&error.summary()),
        }
        None
    }
}
