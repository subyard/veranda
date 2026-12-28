//! `sudo` starts this program to ask for a password in the open Veranda window. It has no GTK.
use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    veranda_lib::askpass::helper::run()
}

/// Only Linux has local owners.
#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    ExitCode::FAILURE
}
