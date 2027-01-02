//! The secret that a user has in a file, which is read once. Its only owner is a [`Secret`], which
//! goes to `confirm` and is cleared there. The bytes stay as they are: the owner stores exactly what
//! it receives, also a line break at the end.
use crate::local_fleet::NativeError;
use crate::protected::{Secret, MAX_BYTES};
use std::fs::{File, Metadata, OpenOptions};
use std::path::{Path, PathBuf};

/// Reads a file once. Whatever is no regular file, such as a pipe or a device, is refused before
/// anything is read. `limit` is `max_input` of the plan. The second part knows the file again.
pub fn from_file(path: &Path, limit: usize) -> Result<(Secret, Original), NativeError> {
    let file = open(path).map_err(|_| unreadable())?;
    if !regular(&file) {
        return Err(NativeError::new(
            "secret_not_a_file",
            "Choose an ordinary file.",
        ));
    }
    let metadata = file.metadata().map_err(|_| unreadable())?;
    // Before the content, so that a later change of it is noticed.
    let original = Original::new(path, &metadata);
    let size = metadata.len();
    let Some(size) = usize::try_from(size).ok().filter(|size| fits(*size, limit)) else {
        return Err(too_long(limit));
    };
    // One byte more shows that the file has grown.
    let secret = Secret::read(&file, size + 1).map_err(|_| unreadable())?;
    if secret.len() != size {
        return Err(NativeError::new(
            "secret_file_changed",
            "The file changed while it was read. Choose it again.",
        ));
    }
    Ok((accept(secret, limit)?, original))
}

/// The file that a value was read from, as it was then. Another one can stand at its path later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Original {
    path: PathBuf,
    /// None if the file cannot be told from another one, or if it has another name too: deleting a
    /// link of either kind would leave the value.
    seen: Option<Seen>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
    /// Nobody can set this one back.
    changed: (i64, i64),
}
/// What became of a file that should be deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deletion {
    Done,
    /// Nothing stands at the path. The file can have been moved.
    Missing,
    /// Something else stands at the path, or the file was changed. Nothing was deleted.
    Changed,
    Failed,
}
impl Original {
    fn new(path: &Path, metadata: &Metadata) -> Self {
        let seen = Seen::of(metadata);
        let there = std::fs::symlink_metadata(path).ok();
        Self {
            path: path.into(),
            // A link is another file than the one that was opened.
            seen: seen.filter(|_| there.as_ref().and_then(Seen::of) == seen),
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Whether `delete` can know the file again.
    pub fn deletable(&self) -> bool {
        self.seen.is_some()
    }
    /// Deletes the file only if it is still the one that was read, unchanged. Blocks.
    pub fn delete(&self) -> Deletion {
        let gone = |error: &std::io::Error| match error.kind() {
            std::io::ErrorKind::NotFound => Deletion::Missing,
            _ => Deletion::Failed,
        };
        let now = match std::fs::symlink_metadata(&self.path) {
            Ok(metadata) => Seen::of(&metadata),
            Err(error) => return gone(&error),
        };
        if self.seen.is_none() || now != self.seen {
            return Deletion::Changed;
        }
        std::fs::remove_file(&self.path).map_or_else(|error| gone(&error), |()| Deletion::Done)
    }
}
impl Seen {
    /// None if the file has a second name.
    #[cfg(unix)]
    fn of(metadata: &Metadata) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        (metadata.nlink() == 1).then(|| Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.size(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }
    /// The standard library has no stable identity of a file here.
    #[cfg(not(unix))]
    fn of(_: &Metadata) -> Option<Self> {
        None
    }
}

/// Whether the value ends with a line break, which is stored too. Many programs write one at the
/// end of a file, but a token does not have it.
pub fn ends_with_line_break(secret: &Secret) -> bool {
    secret.expose().ends_with(b"\n")
}

fn fits(size: usize, limit: usize) -> bool {
    size <= limit.min(MAX_BYTES)
}
fn accept(secret: Secret, limit: usize) -> Result<Secret, NativeError> {
    if secret.is_empty() {
        return Err(NativeError::new("secret_empty", "The value is empty."));
    }
    if !fits(secret.len(), limit) {
        return Err(too_long(limit));
    }
    Ok(secret)
}
fn too_long(limit: usize) -> NativeError {
    let limit = limit.min(MAX_BYTES);
    NativeError::new(
        "secret_too_long",
        format!("The value is too long. This server accepts at most {limit} bytes."),
    )
}
/// Without the reason of the system or the path.
fn unreadable() -> NativeError {
    NativeError::new(
        "secret_unreadable",
        "Veranda cannot read this file. Check that you may open it.",
    )
}

/// Opening a pipe must not wait for its other end.
#[cfg(unix)]
fn open(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
}
#[cfg(unix)]
fn regular(file: &File) -> bool {
    file.metadata().is_ok_and(|metadata| metadata.is_file())
}
#[cfg(windows)]
fn open(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().read(true).open(path)
}
/// For the standard library everything but a directory or a link is a file here.
#[cfg(windows)]
fn regular(file: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_DISK};
    // SAFETY: the handle is open.
    unsafe { GetFileType(file.as_raw_handle()) == FILE_TYPE_DISK }
}

#[cfg(test)]
#[path = "secret_input_tests.rs"]
mod tests;
