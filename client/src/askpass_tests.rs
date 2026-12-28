//! The question, the answer and the helper against a window played by the test. All passwords
//! are invented.
use super::*;
use std::sync::mpsc;

const VALUE: &str = "INVENTED-password-52c1";

fn secret(value: &str) -> Secret {
    Secret::new(value.as_bytes().to_vec())
}

#[test]
fn only_the_question_of_the_tool_itself_is_for_the_password() {
    assert_eq!(
        Asks::from_prompt("[sudo] password for tester: "),
        Asks::Password
    );
    for (prompt, shown) in [
        (
            "One-time password (OATH) for `tester': ",
            "One-time password (OATH) for `tester':",
        ),
        ("Password: ", "Password:"),
        (" [sudo] password for x", "[sudo] password for x"),
        (
            "Code \u{202e}\u{200b}now\u{7}",
            "Code \u{202e}\u{200b}now\u{7}",
        ),
        ("", ""),
    ] {
        assert_eq!(Asks::from_prompt(prompt), Asks::Other(shown.into()));
    }
}

#[test]
fn a_reply_takes_one_fit_value_or_says_that_nobody_answered() {
    let (sender, answers) = mpsc::channel();
    let reply = |limit| {
        let sender = sender.clone();
        Reply::new(limit, move |value: Option<Secret>| {
            let bytes = value.map(|value| value.expose().to_vec());
            sender.send(bytes).unwrap();
        })
    };
    assert!(reply(VALUE.len()).send(secret(VALUE)).is_ok());
    assert_eq!(answers.try_recv().unwrap().unwrap(), VALUE.as_bytes());
    assert!(answers.try_recv().is_err(), "answered once");
    let mut open = reply(4);
    for (value, why) in [
        ("", Unfit::Empty),
        ("12345", Unfit::TooLong),
        ("a\nb", Unfit::LineEnd),
        ("a\rb", Unfit::LineEnd),
        ("a\0b", Unfit::LineEnd),
    ] {
        let Err((back, unfit)) = open.send(secret(value)) else {
            panic!("{value:?} was sent");
        };
        assert_eq!(unfit, why, "{value:?}");
        assert!(answers.try_recv().is_err(), "{value:?} was sent");
        open = back;
    }
    drop(open);
    assert_eq!(answers.try_recv().unwrap(), None);
    assert!(answers.try_recv().is_err());
}

#[cfg(target_os = "linux")]
pub(super) mod linux {
    use super::super::wire::{self, Question};
    use super::*;
    use std::ffi::OsStr;
    use std::fs;
    use std::io::{Read, Write};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::{Duration, Instant};

    pub(in super::super) const TOKEN: &str = "0123456789abcdef0123456789abcdef";
    pub(in super::super) const PROMPT: &str = "[sudo] password for tester: ";

    /// A short private directory: the path of a socket has at most 107 bytes.
    pub(in super::super) struct Place(pub PathBuf);
    impl Place {
        pub(in super::super) fn new() -> Self {
            let mut random = [0; 6];
            getrandom::fill(&mut random).unwrap();
            let name: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            let root = fs::canonicalize(std::env::temp_dir())
                .unwrap()
                .join(format!("vap-{name}"));
            fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn question(prompt: &str) -> Question {
        Question {
            token: TOKEN.into(),
            prompt: prompt.into(),
        }
    }

    #[test]
    fn a_question_has_one_form_and_cuts_a_long_prompt_between_characters() {
        let bytes = question(PROMPT).encode().unwrap();
        let mut expected = b"VAP\x01".to_vec();
        expected.extend(TOKEN.as_bytes());
        expected.push(PROMPT.len() as u8);
        expected.extend(PROMPT.as_bytes());
        assert_eq!(bytes, expected);
        let long = question(&format!("{}é", "a".repeat(254))).encode().unwrap();
        assert_eq!(long[36], 254);
        assert_eq!(long.len(), 37 + 254);
        for token in [
            "",
            "0123",
            &TOKEN.to_uppercase(),
            &format!("{TOKEN}0"),
            &"\n".repeat(32),
        ] {
            let foreign = Question {
                token: token.into(),
                prompt: String::new(),
            };
            assert_eq!(foreign.encode(), None, "{token:?}");
        }
    }

    /// Runs the helper against a window that answers with these bytes, and returns what the
    /// helper got and what the window received.
    fn helped(answer: &[u8], user: u32) -> (Option<Vec<u8>>, Vec<u8>) {
        let place = Place::new();
        let socket = place.0.join("s");
        let listener = UnixListener::bind(&socket).unwrap();
        thread::scope(|scope| {
            let window = scope.spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut received = vec![0; 37 + PROMPT.len()];
                if stream.read_exact(&mut received).is_err() {
                    return vec![];
                }
                let _ = stream.write_all(answer);
                received
            });
            let line = helper::ask(
                &socket,
                OsStr::new(TOKEN),
                OsStr::new(PROMPT),
                Duration::from_secs(10),
                user,
            );
            // A helper that refuses before it connects would leave the window waiting.
            drop(UnixStream::connect(&socket));
            (
                line.map(|line| line.expose().to_vec()),
                window.join().unwrap(),
            )
        })
    }
    fn answered(value: &[u8]) -> Vec<u8> {
        let mut bytes = vec![1];
        bytes.extend((value.len() as u16).to_be_bytes());
        bytes.extend(value);
        bytes
    }

    #[test]
    fn the_helper_passes_only_a_whole_answer_on() {
        let user = wire::user();
        let (line, received) = helped(&answered(VALUE.as_bytes()), user);
        assert_eq!(line.unwrap(), format!("{VALUE}\n").as_bytes());
        assert_eq!(received, question(PROMPT).encode().unwrap());
        let longest = vec![b'p'; MAX_ANSWER];
        assert_eq!(helped(&answered(&longest), user).0.unwrap().len(), 512);

        let half = answered(VALUE.as_bytes());
        for answer in [
            &[0][..],
            &[],
            &[2, 0, 1, b'x'],
            &[1],
            &[1, 0],
            &answered(&[]),
            &answered(&vec![b'p'; MAX_ANSWER + 1]),
            &half[..half.len() - 1],
        ] {
            let (line, received) = helped(answer, user);
            assert!(line.is_none(), "{answer:?}");
            assert!(!received.is_empty(), "{answer:?}: the window was asked");
        }
        // The socket belongs to this user, so for any other user it is a foreign one.
        let (line, received) = helped(&answered(VALUE.as_bytes()), user + 1);
        assert!(line.is_none() && received.is_empty());
    }

    #[test]
    fn the_helper_trusts_only_a_private_directory() {
        let place = Place::new();
        let directory = place.0.join("d");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
        let user = wire::user();
        assert!(wire::private(&directory, user));
        assert!(!wire::private(&directory, user + 1));
        assert!(!wire::private(Path::new("relative"), user));
        assert!(!wire::private(&place.0.join("missing"), user));
        let link = place.0.join("link");
        std::os::unix::fs::symlink(&directory, &link).unwrap();
        assert!(!wire::private(&link, user));
        for mode in [0o710, 0o701, 0o750, 0o770, 0o777] {
            fs::set_permissions(&directory, fs::Permissions::from_mode(mode)).unwrap();
            assert!(!wire::private(&directory, user), "{mode:o}");
        }

        // The helper itself connects to nothing there.
        let socket = directory.join("s");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let ask = |socket: &Path| {
            helper::ask(
                socket,
                OsStr::new(TOKEN),
                OsStr::new(PROMPT),
                Duration::from_millis(200),
                user,
            )
        };
        assert!(ask(&socket).is_none());
        assert!(ask(Path::new("s")).is_none());
        assert!(listener.accept().is_err(), "the helper connected");
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(ask(&socket).is_none(), "nobody answers");
        assert!(listener.accept().is_ok(), "the helper did not connect");
    }

    #[test]
    fn the_helper_stops_waiting_at_its_limit() {
        let place = Place::new();
        let socket = place.0.join("s");
        let _listener = UnixListener::bind(&socket).unwrap();
        let started = Instant::now();
        let line = helper::ask(
            &socket,
            OsStr::new(TOKEN),
            OsStr::new(PROMPT),
            Duration::from_millis(300),
            wire::user(),
        );
        assert!(line.is_none());
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(300) && waited < Duration::from_secs(5));
    }
}
