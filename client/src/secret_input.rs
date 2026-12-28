//! The secret that a user enters: typed, or read once from a file. Its only owner is a
//! [`Secret`], which goes to `confirm` and is cleared there. The bytes stay as they are: the
//! owner stores exactly what it receives, also a line break at the end.
use crate::local_fleet::NativeError;
use crate::protected::{Secret, MAX_BYTES};
use std::fs::{File, OpenOptions};
use std::path::Path;

/// Takes over what was typed. `limit` is `max_input` of the plan.
pub fn typed(text: String, limit: usize) -> Result<Secret, NativeError> {
    accept(Secret::new(text.into_bytes()), limit)
}

/// Reads a file once. Whatever is no regular file, such as a pipe or a device, is refused before
/// anything is read. `limit` is `max_input` of the plan.
pub fn from_file(path: &Path, limit: usize) -> Result<Secret, NativeError> {
    let file = open(path).map_err(|_| unreadable())?;
    if !regular(&file) {
        return Err(NativeError::new(
            "secret_not_a_file",
            "Choose an ordinary file.",
        ));
    }
    let size = file.metadata().map_err(|_| unreadable())?.len();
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
    accept(secret, limit)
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
