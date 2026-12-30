use gtk::{gio, prelude::*};
pub fn proxy(address: &str) -> Option<String> {
    gio::ProxyResolver::default()
        .lookup(address, gio::Cancellable::NONE)
        .ok()?
        .first()
        .map(ToString::to_string)
}
