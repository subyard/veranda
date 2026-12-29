//! Finds the helper program and proves that no other account can change it.
use super::{wire, Problem};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// The helper of this program. Look once, at the start: an upgrade replaces the program under it.
pub fn find() -> Result<PathBuf, Problem> {
    let program = std::env::current_exe().map_err(|_| Problem::Missing)?;
    find_beside(&program, wire::user())
}

/// The place in the package, then the one of a development build. The first that exists counts.
pub(super) fn find_beside(program: &Path, user: u32) -> Result<PathBuf, Problem> {
    let directory = program.parent().ok_or(Problem::Missing)?;
    let packaged = directory
        .parent()
        .map(|prefix| prefix.join("libexec/subyard-veranda/askpass"));
    for candidate in packaged
        .into_iter()
        .chain([directory.join("veranda-askpass")])
    {
        match candidate.canonicalize() {
            Ok(helper) if safe(&helper, user) => return Ok(helper),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            _ => return Err(Problem::Unsafe),
        }
    }
    Err(Problem::Missing)
}

/// The rule of the engine for the file, and the same for every directory above it, which the
/// engine leaves to the client. Where only owners can rename entries, writing is harmless.
fn safe(helper: &Path, user: u32) -> bool {
    let trusted = |path: &Path| {
        let found = path.symlink_metadata().ok()?;
        (found.uid() == user || found.uid() == 0).then_some(found)
    };
    trusted(helper).is_some_and(|found| {
        found.is_file() && found.mode() & 0o022 == 0 && found.mode() & 0o111 != 0
    }) && helper.ancestors().skip(1).all(|directory| {
        trusted(directory)
            .is_some_and(|found| found.mode() & 0o022 == 0 || found.mode() & 0o1000 != 0)
    })
}
