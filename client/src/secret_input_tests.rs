use super::*;
use crate::transport::transport_tests::OwnerFixture;

/// Not written out in the source, where a secret scanner would find it.
fn invented() -> Vec<u8> {
    b"INVENTED-".repeat(4)
}
fn code<T>(result: Result<T, NativeError>) -> String {
    result.err().map_or("accepted".into(), |error| error.code)
}

#[test]
fn a_value_keeps_its_bytes_and_has_a_size() {
    let fixture = OwnerFixture::new();
    let path = fixture.store_root().with_file_name("value");
    let mut bytes = invented();
    for line_break in [&b""[..], b"\n", b"\r\n"] {
        bytes.truncate(invented().len());
        bytes.extend(line_break);
        std::fs::write(&path, &bytes).unwrap();
        let (read, _) = from_file(&path, bytes.len()).unwrap();
        assert!(read.expose() == bytes, "a file is not changed");
        assert_eq!(ends_with_line_break(&read), !line_break.is_empty());
        assert_eq!(code(from_file(&path, bytes.len() - 1)), "secret_too_long");
    }
    std::fs::write(&path, b"").unwrap();
    assert_eq!(code(from_file(&path, 10)), "secret_empty");
    // The contract's own maximum holds for every host.
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(MAX_BYTES as u64 + 1).unwrap();
    assert_eq!(code(from_file(&path, usize::MAX)), "secret_too_long");
}

#[test]
fn only_an_ordinary_file_is_read_and_no_error_names_it() {
    let fixture = OwnerFixture::new();
    let root = fixture.store_root().parent().unwrap().to_owned();
    let mut refused = vec![root.join("INVENTED-missing"), root.clone()];
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let pipe = root.join("INVENTED-pipe");
        let name = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
        // SAFETY: a valid path that ends with a zero byte.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        // Without a writer an ordinary open would never return.
        refused.extend([pipe, "/dev/zero".into()]);
    }
    #[cfg(windows)]
    refused.push("NUL".into());
    for path in refused {
        let error = from_file(&path, 100).err().unwrap();
        assert!(
            ["secret_unreadable", "secret_not_a_file"].contains(&error.code.as_str()),
            "{error:?}"
        );
        assert!(!format!("{error:?}").contains("INVENTED"));
    }
    #[cfg(unix)]
    {
        let (file, link) = (root.join("value"), root.join("link"));
        std::fs::write(&file, invented()).unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert_eq!(from_file(&link, 100).unwrap().0.expose(), invented());
    }
}

/// A file of the user that was never sent must not be lost.
#[cfg(unix)]
#[test]
fn only_the_file_that_was_read_is_deleted() {
    use std::os::unix::fs::MetadataExt;
    let fixture = OwnerFixture::new();
    let root = fixture.store_root().parent().unwrap().to_owned();
    let (path, moved) = (root.join("value"), root.join("moved"));
    let read = || {
        std::fs::write(&path, invented()).unwrap();
        from_file(&path, 100).unwrap().1
    };

    let original = read();
    assert!(original.deletable());
    assert_eq!(original.delete(), Deletion::Done);
    assert_eq!(original.delete(), Deletion::Missing);

    // Another file of the same size took its name.
    let original = read();
    std::fs::rename(&path, &moved).unwrap();
    std::fs::write(&path, vec![b'x'; invented().len()]).unwrap();
    assert_eq!(original.delete(), Deletion::Changed);
    assert!(path.exists() && moved.exists());

    // The same file with other content of the same size, and its time set back.
    std::fs::remove_file(&path).unwrap();
    let original = read();
    let before = std::fs::metadata(&path).unwrap();
    // Longer than the clock of the file system stands still.
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::write(&path, vec![b'x'; invented().len()]).unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(before.modified().unwrap()).unwrap();
    let after = std::fs::metadata(&path).unwrap();
    let same = |file: &Metadata| (file.ino(), file.size(), file.mtime(), file.mtime_nsec());
    assert_eq!(same(&before), same(&after));
    assert_eq!(original.delete(), Deletion::Changed);
    assert!(path.exists());

    // It gets a second name after it was read, or has one already.
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&moved).unwrap();
    let original = read();
    std::fs::hard_link(&path, &moved).unwrap();
    assert_eq!(original.delete(), Deletion::Changed);
    let twice = from_file(&path, 100).unwrap().1;
    assert!(!twice.deletable());
    assert_eq!(twice.delete(), Deletion::Changed);
    assert!(path.exists() && moved.exists());

    // A link took its name, which leads to the file itself.
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&moved).unwrap();
    let original = read();
    std::fs::rename(&path, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    assert_eq!(original.delete(), Deletion::Changed);
    assert!(path.is_symlink() && moved.exists());

    // It was a link already when it was read.
    let linked = from_file(&path, 100).unwrap().1;
    assert!(!linked.deletable());
    assert_eq!(linked.delete(), Deletion::Changed);
    assert!(path.is_symlink() && moved.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn a_file_that_is_longer_than_it_says_is_refused() {
    // Files of the kernel say that they are empty.
    let changed = from_file(Path::new("/proc/self/status"), 1 << 16);
    assert_eq!(code(changed), "secret_file_changed");
}

/// Also a value that is refused, such as one that is too long, is cleared.
#[cfg(target_os = "linux")]
#[test]
fn no_copy_of_a_read_value_stays_in_memory() {
    use crate::protected::protected_tests::copies_in_memory;
    let fixture = OwnerFixture::new();
    let path = fixture.store_root().with_file_name("value");
    let mut masked = [0; 32];
    getrandom::fill(&mut masked).unwrap();
    // A zero byte would match unused memory.
    let shown = |byte: &u8| (byte % 26 + b'a') ^ 0xa5;
    let masked: [u8; 32] = std::array::from_fn(|at| shown(&masked[at]));
    let marked = || {
        let bytes = masked.iter().cycle().take(4096).map(|mask| mask ^ 0xa5);
        // Its final size from the start, so that this test leaves no copy either.
        let mut value = Vec::with_capacity(4096);
        value.extend(bytes);
        Secret::new(value)
    };
    std::fs::write(&path, marked().expose()).unwrap();
    let (held, _) = from_file(&path, 4096).unwrap();
    assert!(copies_in_memory(&masked) > 0, "the search finds it");
    drop(held);
    assert_eq!(copies_in_memory(&masked), 0, "after a use");
    assert_eq!(code(from_file(&path, 4095)), "secret_too_long");
    assert_eq!(copies_in_memory(&masked), 0, "after a refusal");
}
