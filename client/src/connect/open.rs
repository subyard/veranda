//! Opens an app on this computer. Nothing is told to it, and it outlives Veranda.
use super::tool;
use crate::local_fleet::NativeError;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The desktop app Herdr. The command `hc` alone has no window.
pub fn herdr() -> Result<(), NativeError> {
    let home = std::env::home_dir().filter(|home| home.is_absolute());
    let places: Vec<_> = home
        .map(|home| home.join(".local/bin/herdr-app"))
        .into_iter()
        .collect();
    start("herdr-app", &places, &[])
}
/// The command of Orca opens its window.
pub fn orca() -> Result<(), NativeError> {
    let place = PathBuf::from("/opt/Orca/resources/bin/orca-ide");
    start("orca-ide", &[place], &["open"])
}

fn start(program: &str, places: &[PathBuf], arguments: &[&str]) -> Result<(), NativeError> {
    let missing = || {
        NativeError::new(
            "app_not_started",
            "The app did not start. Open it from the list of apps of this computer.",
        )
    };
    let file = tool::find(program, places)?.ok_or_else(missing)?;
    let mut command = Command::new(file);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|_| missing())?;
    std::thread::spawn(move || child.wait());
    Ok(())
}
