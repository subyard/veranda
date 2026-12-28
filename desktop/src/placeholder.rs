//! What stands in place of a section or a block that is not available. The text comes from the
//! client's table of functions or from an answer that failed; nothing here decides.
use crate::window::rows::{boxed, image, row, set_icon, set_row};
use adw::prelude::*;
use subyard_veranda::checks::Missing;
use subyard_veranda::status::Icon;

/// The one block for what Subyard does not offer to Veranda. It has the reason and no command,
/// and no button: Veranda updates neither itself nor Subyard yet.
const NOT_YET: &str = "Veranda cannot do this yet";
const FAILED: &str = "This could not be read";

/// Shown only while something is missing.
pub struct Placeholder {
    pub root: gtk::ListBox,
    row: adw::ActionRow,
    icon: gtk::Image,
}
impl Placeholder {
    pub fn new() -> Self {
        let root = boxed();
        let row = row();
        row.set_subtitle_selectable(true);
        let icon = image(Icon::Info);
        row.add_prefix(&icon);
        root.append(&row);
        root.set_visible(false);
        Self { root, row, icon }
    }
    pub fn show(&self, missing: Option<&Missing>) {
        if let Some(missing) = missing {
            let (icon, title, text) = match missing {
                Missing::NotYet(text) => (Icon::Info, NOT_YET, text),
                Missing::Failed(text) => (Icon::Unknown, FAILED, text),
            };
            set_icon(&self.icon, icon);
            set_row(&self.row, title, text);
        }
        self.root.set_visible(missing.is_some());
    }
}
