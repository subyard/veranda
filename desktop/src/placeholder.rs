//! What stands in place of a section, a block or a host that is not available. The text comes
//! from the client's table of functions; nothing here decides.
use gtk::prelude::*;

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
