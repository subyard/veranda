//! Where the engine of an owner is: the one lookup for local starts and the one for SSH.
use crate::local_fleet::NativeError;
use std::path::PathBuf;

/// The last line of a remote start that found no engine. An exit code alone does not tell it
/// from an engine whose own start failed.
pub(crate) const REMOTE_ABSENT: &str = "veranda: yard not found";

/// Turns the words `yard ...` into a remote command that also finds `~/.local/bin/yard`.
/// The login shell of the account only has to start `sh`; the words become its arguments.
/// The text is fixed: quotes inside it, `!` and `\` would not mean the same in every login shell.
pub(crate) fn remote(words: &str) -> String {
    format!(
        "exec sh -c 'for yard in \"$(command -v yard)\" \"$HOME/.local/bin/yard\"; do \
         [ -f \"$yard\" ] && [ -x \"$yard\" ] && exec \"$yard\" \"$@\"; done; \
         echo \"{REMOTE_ABSENT}\" >&2; exit 127' {words}"
    )
}

/// The engine of this computer. It is looked up for every start, so that an installation is
/// found without a restart. `PATH` comes first: it is the user's own choice and what a terminal
/// starts. A desktop session often lacks the directory that the installer uses.
#[cfg(target_os = "linux")]
pub(crate) fn local() -> Result<PathBuf, NativeError> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(std::env::home_dir().map(|home| home.join(".local/bin")))
        // What a relative entry names depends on the current directory.
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("yard"))
        .find(|file| executable(file))
        .ok_or_else(absent)
}
/// Only Linux has a local engine.
#[cfg(not(target_os = "linux"))]
pub(crate) fn local() -> Result<PathBuf, NativeError> {
    Ok("yard".into())
}

/// A regular file, or a link to one, that this user may execute.
#[cfg(target_os = "linux")]
fn executable(file: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    file.is_file()
        && std::ffi::CString::new(file.as_os_str().as_bytes())
            .is_ok_and(|file| unsafe { libc::access(file.as_ptr(), libc::X_OK) } == 0)
}

/// No engine on this computer, unlike one that does not start.
pub(crate) fn absent() -> NativeError {
    NativeError::new(
        "yard_not_found",
        "Veranda could not find the yard command on this computer. Install Subyard, then choose Refresh.",
    )
}

#[cfg(all(test, target_os = "linux"))]
#[path = "engine_tests.rs"]
mod engine_tests;
