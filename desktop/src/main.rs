mod icons;
mod placeholder;
mod proxy;
mod window;
use adw::prelude::*;
use adw::Application;
use gtk::{gio, glib};
use std::path::PathBuf;
use subyard_veranda::probe::Probe;
use veranda_lib::client::product_version;
use window::build_ui;

/// Icons and colours, found below this path by libadwaita.
const RESOURCES: &str = "/org/subyard/Veranda";

fn register_resources() {
    gio::resources_register_include!("veranda.gresource").expect("the resources are compiled in");
}

fn store_root() -> Result<PathBuf, &'static str> {
    let root = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or("A user data directory is required.")?;
    if !root.is_absolute() {
        return Err("The user data directory must be absolute.");
    }
    Ok(root.join("subyard/veranda"))
}

/// With any other argument the application starts as usual.
fn asks_for(what: &str, mut arguments: impl Iterator<Item = std::ffi::OsString>) -> bool {
    arguments.next().is_some_and(|first| first == what) && arguments.next().is_none()
}

fn main() -> glib::ExitCode {
    // Package verification must not initialize GTK, owner I/O or app-local state.
    if asks_for("--version", std::env::args_os().skip(1)) {
        println!("Subyard Veranda {}", product_version());
        return glib::ExitCode::SUCCESS;
    }
    if asks_for("--check-icons", std::env::args_os().skip(1)) {
        register_resources();
        return icons::check();
    }
    let probe = Probe::from_environment();
    let root = match store_root() {
        Ok(root) => root,
        Err(message) => {
            eprintln!("{message}");
            return glib::ExitCode::FAILURE;
        }
    };
    register_resources();
    let app = Application::builder()
        .flags(gio::ApplicationFlags::ALLOW_REPLACEMENT)
        .application_id("org.subyard.Veranda")
        .resource_base_path(RESOURCES)
        .build();
    app.connect_name_lost(|_| true);
    let run = probe.clone();
    app.connect_activate(move |app| build_ui(app, root.clone(), run.clone()));
    let code = app.run();
    probe.write(code == glib::ExitCode::SUCCESS);
    code
}

#[cfg(all(test, target_os = "linux"))]
mod window_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn only_version_alone_replaces_the_normal_start() {
        let version = |arguments: &[&str]| {
            super::asks_for("--version", arguments.iter().map(std::ffi::OsString::from))
        };
        assert!(version(&["--version"]));
        for arguments in [&[][..], &["--version", "other"], &["other", "--version"]] {
            assert!(!version(arguments), "{arguments:?}");
        }
    }
}
