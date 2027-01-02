//! What another device needs to reach the yard, and the key of it that the yard lets in.
use super::note::Note;
use super::operation_bar::{fill, noted};
use super::rows::{self, boxed, entry_row, heading, set_text, text};
use super::*;
use veranda_lib::connect::{keys, OtherDevice};

pub(super) struct DeviceDialog {
    pub dialog: Popup,
    intro: gtk::Label,
    address: gtk::ListBox,
    name: adw::EntryRow,
    key: adw::EntryRow,
    note: Note,
    pub allow: gtk::Button,
}
impl DeviceDialog {
    pub fn new() -> Self {
        let content = gtk::Box::new(Orientation::Vertical, 18);
        let title = heading("title-2");
        title.set_text("Connect another computer or a phone");
        let intro = text("body");
        let address = boxed();
        let second = text("body");
        second.set_text(
            "The yard has to know the public SSH key of that device. Copy it from there. The private part stays on the device.",
        );
        let fields = boxed();
        let (name, key) = (entry_row(), entry_row());
        name.set_title("Name of the device");
        key.set_title("Public SSH key of the device");
        fields.append(&name);
        fields.append(&key);
        for part in [
            title.upcast_ref::<gtk::Widget>(),
            intro.upcast_ref(),
            address.upcast_ref(),
            second.upcast_ref(),
            fields.upcast_ref(),
        ] {
            content.append(part);
        }
        let (dialog, note, buttons) = noted("Connect another device", &content, "error");
        let cancel = gtk::Button::with_mnemonic("_Close");
        let allow = gtk::Button::with_mnemonic("_Allow device…");
        allow.add_css_class("suggested-action");
        buttons.append(&cancel);
        buttons.append(&allow);
        let close = dialog.closer();
        cancel.connect_clicked(move |_| close());
        Self {
            dialog,
            intro,
            address,
            name,
            key,
            note,
            allow,
        }
    }
    pub fn show(&self, parent: &impl IsA<gtk::Widget>, yard: &str, device: &OtherDevice) {
        set_text(
            &self.intro,
            &format!("Enter this in the SSH or Herdr app of the device to reach yard {yard}."),
        );
        let endpoint = &device.endpoint;
        let through = match &device.through {
            Some(server) => ("Connect through the server", server.clone()),
            None => (
                "Connect through this computer",
                "Log in to this computer from the device first.".into(),
            ),
        };
        let lines = [
            through,
            ("User", endpoint.user.clone()),
            (
                "Address after that",
                format!("127.0.0.1, port {}", endpoint.port),
            ),
            ("Fingerprint of the yard", endpoint.fingerprint.clone()),
        ];
        fill(
            &self.address,
            lines.into_iter().map(|(name, value)| (name.into(), value)),
        );
        rows::fill(&self.name, "");
        rows::fill(&self.key, "");
        self.say("");
        self.dialog.present_on(parent, &self.name);
    }
    pub fn say(&self, text: &str) {
        self.note.say(text);
    }
    /// The name in the form that the yard takes, if there is one.
    pub fn label(&self) -> Option<String> {
        let typed = self.name.text();
        let typed = typed.trim();
        (!typed.is_empty()).then(|| keys::label(typed))
    }
    pub fn key(&self) -> String {
        self.key.text().into()
    }
}
