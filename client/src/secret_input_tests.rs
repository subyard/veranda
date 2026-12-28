use super::*;
use crate::transport::transport_tests::OwnerFixture;

/// Not written out in the source, where a secret scanner would find it.
fn invented() -> Vec<u8> {
    b"INVENTED-".repeat(4)
}
fn code(result: Result<Secret, NativeError>) -> String {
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
        let read = from_file(&path, bytes.len()).unwrap();
        assert!(read.expose() == bytes, "a file is not changed");
        assert_eq!(ends_with_line_break(&read), !line_break.is_empty());
        assert_eq!(code(from_file(&path, bytes.len() - 1)), "secret_too_long");
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(typed(text.clone(), bytes.len()).unwrap().expose() == bytes);
        assert_eq!(code(typed(text, bytes.len() - 1)), "secret_too_long");
    }
    std::fs::write(&path, b"").unwrap();
    assert_eq!(code(from_file(&path, 10)), "secret_empty");
    assert_eq!(code(typed(String::new(), 10)), "secret_empty");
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
        assert_eq!(from_file(&link, 100).unwrap().expose(), invented());
    }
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
fn no_copy_of_a_read_or_typed_value_stays_in_memory() {
    use crate::protected::protected_tests::copies_in_memory;
    let fixture = OwnerFixture::new();
    let path = fixture.store_root().with_file_name("value");
    let mut masked = [0; 32];
    getrandom::fill(&mut masked).unwrap();
    // Typed text is ASCII, and a zero byte would match unused memory.
    let shown = |byte: &u8| (byte % 26 + b'a') ^ 0xa5;
    let masked: [u8; 32] = std::array::from_fn(|at| shown(&masked[at]));
    let marked = || {
        let bytes = masked.iter().cycle().take(4096).map(|mask| mask ^ 0xa5);
        // Its final size from the start, so that this test leaves no copy either.
        let mut text = String::with_capacity(4096);
        text.extend(bytes.map(char::from));
        text
    };
    std::fs::write(&path, Secret::new(marked().into_bytes()).expose()).unwrap();
    drop(typed(marked(), 4096).unwrap());
    let held = from_file(&path, 4096).unwrap();
    assert!(copies_in_memory(&masked) > 0, "the search finds it");
    drop(held);
    assert_eq!(copies_in_memory(&masked), 0, "after a use");
    assert_eq!(code(typed(marked(), 4095)), "secret_too_long");
    assert_eq!(copies_in_memory(&masked), 0, "after a refusal");
}
