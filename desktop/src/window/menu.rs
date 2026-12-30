//! The main menu and the small dialogs that it opens.
use super::popup::Popup;
use super::rows::*;
use adw::prelude::*;
use gtk::gio;
use subyard_veranda::state::Appearance;
use veranda_lib::client::product_version;

pub fn main_menu(checked: i64) -> gio::Menu {
    let menu = gio::Menu::new();
    let colours = gio::Menu::new();
    for (title, choice) in [
        ("_Follow the system", None),
        ("_Light", Some(Appearance::Light)),
        ("_Dark", Some(Appearance::Dark)),
    ] {
        let action = format!("window.appearance::{}", Appearance::name(choice));
        colours.append(Some(title), Some(&action));
    }
    menu.append_section(Some("Appearance"), &colours);
    let details = gio::Menu::new();
    details.append(Some("Show _advanced details"), Some("window.advanced"));
    menu.append_section(None, &details);
    let updates = gio::Menu::new();
    updates.append(Some("Check for updates"), Some("window.check"));
    updates.append(Some("Check automatically"), Some("window.automatic"));
    let heading = if checked == 0 {
        "Veranda".into()
    } else {
        format!("Checked {}", unix_moment(checked))
    };
    menu.append_section(Some(&heading), &updates);
    let more = gio::Menu::new();
    more.append(Some("_Keyboard shortcuts"), Some("window.shortcuts"));
    more.append(Some("_About Veranda"), Some("window.about"));
    menu.append_section(None, &more);
    menu
}

pub fn wear(choice: Option<Appearance>) {
    adw::StyleManager::default().set_color_scheme(match choice {
        None => adw::ColorScheme::Default,
        Some(Appearance::Light) => adw::ColorScheme::ForceLight,
        Some(Appearance::Dark) => adw::ColorScheme::ForceDark,
    });
}

pub fn about(window: &adw::ApplicationWindow) {
    let about = adw::AboutDialog::builder()
        .application_name("Subyard Veranda")
        .application_icon("org.subyard.Veranda")
        .version(product_version())
        .website("https://github.com/subyard/veranda")
        .license_type(gtk::License::MitX11)
        .build();
    Popup::new(about).present(window);
}

/// libadwaita 1.5 has no dialog for this, and that of GTK is deprecated.
pub fn shortcuts(window: &adw::ApplicationWindow) {
    let list = boxed();
    for (keys, what) in [
        ("Ctrl+K", "Search hosts, yards and settings"),
        ("Alt+1 … Alt+5", "Open a section of the host or yard"),
        ("F5 or Ctrl+R", "Refresh"),
        ("F6", "Move between the list and the page"),
        ("F10", "Main menu"),
        ("Esc", "Close a dialog"),
    ] {
        let line = row();
        line.set_title(what);
        line.set_activatable(false);
        let keys = gtk::Label::new(Some(keys));
        keys.add_css_class("dim-label");
        line.add_suffix(&keys);
        list.append(&line);
    }
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&super::clamped(&list)));
    let dialog = adw::Dialog::builder()
        .title("Keyboard shortcuts")
        .content_width(460)
        .content_height(420)
        .child(&view)
        .build();
    Popup::new(dialog).present(window);
}
