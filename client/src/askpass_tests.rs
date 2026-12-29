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
        ("Code\r\n\tnow\n", "Code   now"),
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
            // A socket path has a limit, and the temporary directory of a test run can be long.
            let root = Path::new("/tmp").join(format!("vap-{name}"));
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
        // The window runs as this user, so for a helper of the next one it is a foreign one.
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

    #[test]
    fn a_question_is_read_only_in_its_own_form() {
        let bytes = question(PROMPT).encode().unwrap();
        for end in 0..bytes.len() {
            assert_eq!(Question::decode(&bytes[..end]), Ok(None), "{end}");
        }
        assert_eq!(Question::decode(&bytes), Ok(Some(question(PROMPT))));
        let changed = |place: usize, byte: u8| {
            let mut bytes = bytes.clone();
            bytes[place] = byte;
            bytes
        };
        for (name, bytes) in [
            ("name", changed(0, b'X')),
            ("version", changed(3, 2)),
            ("token", changed(4, b'G')),
            ("prompt", changed(40, 0xff)),
            ("more", [&bytes[..], b"x"].concat()),
        ] {
            let why = if name == "version" {
                wire::Unread::OtherVersion
            } else {
                wire::Unread::Foreign
            };
            assert_eq!(Question::decode(&bytes), Err(why), "{name}");
        }
    }

    /// A session of a scripted owner and the broker that serves it.
    struct Window {
        place: Place,
        owner: crate::transport::transport_tests::OwnerFixture,
        rpc: crate::transport::RpcClient,
        broker: std::sync::Arc<broker::Broker>,
        thread: Option<thread::JoinHandle<()>>,
        events: mpsc::Receiver<Event>,
        /// Whoever holds it stops the thread of the broker after its next event.
        gate: std::sync::Arc<std::sync::Mutex<()>>,
    }
    impl Window {
        fn new(mode: &str) -> Self {
            Self::with(mode, Duration::from_secs(20), wire::user())
        }
        fn with(mode: &str, wait: Duration, user: u32) -> Self {
            let place = Place::new();
            let owner = crate::transport::transport_tests::OwnerFixture::new();
            let rpc = crate::transport::RpcClient::open(
                owner.command(mode),
                "0.1.0-dev",
                std::sync::Arc::new(|_| {}),
            )
            .unwrap();
            let (sender, events) = mpsc::channel();
            let gate = std::sync::Arc::new(std::sync::Mutex::new(()));
            let passed = gate.clone();
            let ask: Ask = std::sync::Arc::new(move |event| {
                let _ = sender.send(event);
                drop(passed.lock());
            });
            let (broker, thread) =
                broker::Broker::start(None, &std::env::temp_dir(), user, wait, ask).unwrap();
            broker.admit(TOKEN.into(), Some("work".into()), rpc.operations());
            let ended = broker.clone();
            rpc.on_end(move || ended.forget(TOKEN));
            Self {
                place,
                owner,
                rpc,
                broker,
                thread: Some(thread),
                events,
                gate,
            }
        }
        fn execute(&self, operation: &str) -> crate::transport::Call {
            let parameters = serde_json::json!({});
            self.rpc
                .begin("operation.execute", operation, parameters)
                .unwrap()
        }
        fn helper(&self, prompt: &str) -> Helper {
            Helper::new(self.broker.socket(), &question(prompt).encode().unwrap())
        }
        fn asked(&self) -> super::super::Question {
            match self.events.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::Asked(question) => question,
                Event::Closed(id) => panic!("{id} was closed"),
            }
        }
        fn closed(&self) -> u64 {
            match self.events.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::Closed(id) => id,
                Event::Asked(_) => panic!("a new question"),
            }
        }
        /// Everything that was said before this helper's end is known by then.
        fn silent(&self) {
            let mut foreign = Helper::new(self.broker.socket(), b"");
            foreign.stream.write_all(b"X").unwrap();
            assert_eq!(foreign.rest(), b"");
            assert!(self.events.try_recv().is_err());
        }
    }
    impl Window {
        /// Holds the thread of the broker in the middle of an event.
        fn halt(
            &self,
        ) -> (
            std::sync::MutexGuard<'_, ()>,
            Helper,
            super::super::Question,
        ) {
            // It has left the event before.
            self.silent();
            let gate = self.gate.lock().unwrap();
            let other = self.helper("Another question: ");
            (gate, other, self.asked())
        }
    }
    impl Drop for Window {
        fn drop(&mut self) {
            self.broker.stop();
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// The other end of the socket, without the checks of the real helper.
    struct Helper {
        stream: UnixStream,
    }
    impl Helper {
        fn new(socket: &Path, question: &[u8]) -> Self {
            let mut stream = UnixStream::connect(socket).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            // A window that refuses it at once has closed the connection.
            let _ = stream.write_all(question);
            Self { stream }
        }
        /// Everything that the window sends until it closes the connection.
        fn rest(&mut self) -> Vec<u8> {
            let mut bytes = vec![];
            if let Err(error) = self.stream.read_to_end(&mut bytes) {
                assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset);
            }
            bytes
        }
        fn waits(&mut self) {
            self.stream
                .set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            let error = loop {
                match self.stream.read(&mut [0]).unwrap_err() {
                    error if error.kind() == std::io::ErrorKind::Interrupted => {}
                    error => break error,
                }
            };
            assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
        }
    }

    #[test]
    fn only_a_helper_of_a_session_that_runs_an_operation_is_served() {
        let window = Window::new("manager-cancel");
        assert_eq!(window.helper(PROMPT).rest(), [0], "nothing runs");
        let _call = window.execute("operation-1");
        let foreign = Question {
            token: TOKEN.replace('0', "f"),
            prompt: PROMPT.into(),
        };
        let mut foreign = Helper::new(window.broker.socket(), &foreign.encode().unwrap());
        assert_eq!(foreign.rest(), [0], "another session");
        let mut newer = question(PROMPT).encode().unwrap();
        newer[3] = 2;
        let mut newer = Helper::new(window.broker.socket(), &newer);
        assert_eq!(newer.rest(), b"", "another version");
        window.silent();

        // The question may arrive in parts.
        let bytes = question(PROMPT).encode().unwrap();
        let mut helper = Helper::new(window.broker.socket(), &bytes[..20]);
        thread::sleep(Duration::from_millis(50));
        helper.stream.write_all(&bytes[20..]).unwrap();
        let asked = window.asked();
        assert_eq!(asked.yard.as_deref(), Some("work"));
        assert_eq!(asked.operations, ["operation-1"]);
        assert_eq!((asked.asks, asked.repeated), (Asks::Password, false));
        assert!(asked.reply.send(secret(VALUE)).is_ok());
        assert_eq!(helper.rest(), answered(VALUE.as_bytes()));
        window.silent();
    }

    #[test]
    fn a_helper_of_another_user_gets_no_answer_and_no_dialog() {
        // This process is the other user for a broker that serves only the next one.
        let window = Window::with("manager-cancel", WAIT, wire::user() + 1);
        let _call = window.execute("operation-1");
        assert_eq!(window.helper(PROMPT).rest(), b"");
        assert!(window.events.try_recv().is_err());
    }
    const WAIT: Duration = Duration::from_secs(20);

    #[test]
    fn a_question_is_asked_three_times_in_each_run_and_a_repeated_one_says_so() {
        const CODE: &str = "One-time password (OATH) for `tester': ";
        let window = Window::new("manager-cancel");
        let call = window.execute("operation-1");
        for time in 0..3 {
            for prompt in [PROMPT, CODE] {
                let mut helper = window.helper(prompt);
                let asked = window.asked();
                assert_eq!(asked.asks, Asks::from_prompt(prompt));
                assert_eq!(asked.repeated, time > 0, "{prompt} {time}");
                assert!(asked.reply.send(secret(VALUE)).is_ok());
                assert_eq!(helper.rest()[0], 1);
            }
        }
        assert_eq!(window.helper(PROMPT).rest(), [0]);
        assert_eq!(window.helper(CODE).rest(), [0]);
        window.silent();

        window.rpc.cancel("operation-1").unwrap();
        let _ = window.rpc.wait(call, Duration::from_secs(5));
        let _next = window.execute("operation-2");
        let mut helper = window.helper(PROMPT);
        let asked = window.asked();
        assert_eq!(asked.operations, ["operation-2"]);
        assert!(!asked.repeated, "a new run");
        // Nobody answered the first one, so the second is no repetition.
        drop(helper.stream.shutdown(std::net::Shutdown::Both));
        assert_eq!(window.closed(), asked.id);
        let _helper = window.helper(PROMPT);
        assert!(!window.asked().repeated);
        drop(asked);
        let _ = helper.rest();
    }

    #[test]
    fn a_closed_dialog_cancels_every_operation_that_shares_it_and_answers_nothing() {
        let window = Window::new("manager-cancel");
        let calls = ["operation-1", "operation-2"].map(|operation| window.execute(operation));
        let mut helper = window.helper(PROMPT);
        let asked = window.asked();
        assert_eq!(asked.operations, ["operation-1", "operation-2"]);
        drop(asked);
        for call in calls {
            let answer = window.rpc.wait(call, Duration::from_secs(5));
            assert_eq!(answer.unwrap_err().code, "cancelled");
        }
        // The engine ends a helper before its operation; this one is left over.
        assert_eq!(helper.rest(), [0]);
        window.silent();
    }

    #[test]
    fn without_a_way_to_cancel_the_helper_is_told_that_nobody_answers() {
        let mode = format!(
            "manager-revision-{}-cancellation-slow-unwind",
            crate::vocabulary::CONTRACT_REVISION
        );
        let window = Window::new(&mode);
        let _call = window.execute("operation-1");
        let mut helper = window.helper(PROMPT);
        drop(window.asked());
        assert_eq!(helper.rest(), [0]);
        window.silent();
        assert_eq!(window.owner.unwound(), "", "no cancel frame");
    }

    #[test]
    fn every_end_of_a_helper_or_its_session_closes_the_dialog() {
        // The helper is killed: two minutes, the deadline or a cancelled operation.
        let window = Window::new("manager-cancel");
        let _call = window.execute("operation-1");
        let helper = window.helper(PROMPT);
        let asked = window.asked();
        drop(helper);
        assert_eq!(window.closed(), asked.id);
        assert!(
            asked.reply.send(secret(VALUE)).is_ok(),
            "a late answer is dropped"
        );
        window.silent();

        // The engine is lost.
        let mut helper = window.helper(PROMPT);
        let asked = window.asked();
        window.rpc.kill_owned_child_for_test().unwrap();
        assert_eq!(window.closed(), asked.id);
        assert_eq!(helper.rest(), [0]);
        assert_eq!(window.helper(PROMPT).rest(), [0], "its token is dropped");
        drop(asked);
        window.silent();

        // Nobody ends the helper.
        let short = Duration::from_millis(400);
        let window = Window::with("manager-cancel", short, wire::user());
        let _call = window.execute("operation-1");
        let started = Instant::now();
        let mut helper = window.helper(PROMPT);
        let asked = window.asked();
        assert_eq!(window.closed(), asked.id);
        assert!(started.elapsed() >= short);
        assert_eq!(helper.rest(), [0]);
    }

    #[test]
    fn a_closing_window_shows_nothing_more_and_leaves_no_socket() {
        let window = Window::new("manager-cancel");
        let _call = window.execute("operation-1");
        let socket = window.broker.socket().to_owned();
        assert!(socket.exists());
        let mut open = window.helper(PROMPT);
        let asked = window.asked();
        window.broker.quiet();
        assert_eq!(window.closed(), asked.id);
        let mut late = window.helper(PROMPT);
        // The sessions cancel what they run, so nobody answers yet.
        open.waits();
        late.waits();
        window.broker.stop();
        assert_eq!((open.rest(), late.rest()), (vec![0], vec![0]));
        assert!(!socket.exists() && !socket.parent().unwrap().exists());
        assert!(window.events.try_recv().is_err());
        assert!(window.place.0.exists());
    }

    #[test]
    fn the_socket_lives_in_the_private_runtime_directory_or_in_a_new_one() {
        let place = Place::new();
        let ask: Ask = std::sync::Arc::new(|_| {});
        let shared = place.0.join("subyard-veranda");
        let start = || {
            let (broker, thread) =
                broker::Broker::start(Some(&place.0), &place.0, wire::user(), WAIT, ask.clone())
                    .unwrap();
            let socket = broker.socket().to_owned();
            (
                move || {
                    broker.stop();
                    thread.join().unwrap();
                },
                socket,
            )
        };
        let (stop, socket) = start();
        assert_eq!(socket.parent().unwrap(), shared);
        assert_eq!(
            fs::metadata(&shared).unwrap().permissions().mode() & 0o777,
            0o700
        );
        // Of a killed window, of this one and of nobody that is known.
        let mut ended = std::process::Command::new("true").spawn().unwrap();
        ended.wait().unwrap();
        let stale = shared.join(format!("askpass-{}-00.sock", ended.id()));
        let foreign = shared.join("askpass-other.sock");
        for path in [&stale, &foreign] {
            drop(UnixListener::bind(path).unwrap());
        }
        let (stop_second, second) = start();
        assert!(!stale.exists() && foreign.exists() && socket.exists());
        assert_ne!(socket, second);
        stop_second();
        assert!(socket.exists() && !second.exists());
        stop();
        assert!(!socket.exists() && shared.exists());

        // A directory that others can enter is not used.
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o750)).unwrap();
        let (stop, socket) = start();
        assert_ne!(socket.parent().unwrap(), shared);
        assert!(wire::private(socket.parent().unwrap(), wire::user()));
        stop();
        assert!(!socket.parent().unwrap().exists());
    }

    #[test]
    fn the_helper_program_is_used_only_if_nobody_else_can_change_it() {
        use super::super::lookup::find_beside;
        let place = Place::new();
        let make = |path: &Path| {
            let directory = path.parent().unwrap();
            fs::DirBuilder::new()
                .mode(0o755)
                .recursive(true)
                .create(directory)
                .unwrap();
            fs::write(path, "").unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let program = place.0.join("usr/bin/subyard-veranda");
        make(&program);
        let user = wire::user();
        let find = || find_beside(&program, user);
        assert_eq!(find(), Err(Problem::Missing));
        let beside = place.0.join("usr/bin/veranda-askpass");
        make(&beside);
        assert_eq!(find(), Ok(beside.clone()));
        let packaged = place.0.join("usr/libexec/subyard-veranda/askpass");
        make(&packaged);
        assert_eq!(find(), Ok(packaged.clone()));
        // Neither root nor the user of the window.
        assert_eq!(find_beside(&program, user + 1), Err(Problem::Unsafe));
        // An unusable one is reported, not replaced by the next.
        for (path, mode, safe) in [
            (&packaged, 0o775, false),
            (&packaged, 0o757, false),
            (&packaged, 0o644, false),
            (&packaged, 0o500, true),
            (&packaged.parent().unwrap().to_owned(), 0o775, false),
            (&packaged.parent().unwrap().to_owned(), 0o1777, true),
            (&place.0.join("usr"), 0o757, false),
        ] {
            let before = fs::metadata(path).unwrap().permissions();
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
            let expected = if safe {
                Ok(packaged.clone())
            } else {
                Err(Problem::Unsafe)
            };
            assert_eq!(find(), expected, "{} {mode:o}", path.display());
            fs::set_permissions(path, before).unwrap();
        }
        fs::remove_file(&packaged).unwrap();
        fs::create_dir(&packaged).unwrap();
        assert_eq!(find(), Err(Problem::Unsafe));
        fs::remove_dir(&packaged).unwrap();
        std::os::unix::fs::symlink(&beside, &packaged).unwrap();
        assert_eq!(find(), Ok(beside));
    }

    #[test]
    fn a_new_operation_never_inherits_a_used_up_count() {
        let window = Window::new("manager-cancel");
        let _long = window.execute("operation-long");
        let failed = window.execute("operation-1");
        for _ in 0..3 {
            let mut helper = window.helper(PROMPT);
            window.asked().reply.send(secret(VALUE)).ok().unwrap();
            assert_eq!(helper.rest()[0], 1);
        }
        assert_eq!(window.helper(PROMPT).rest(), [0], "used up");
        window.rpc.cancel("operation-1").unwrap();
        let _ = window.rpc.wait(failed, Duration::from_secs(5));
        let _again = window.execute("operation-2");
        let _helper = window.helper(PROMPT);
        let asked = window.asked();
        assert_eq!(asked.operations, ["operation-2", "operation-long"]);
        assert!(
            asked.repeated,
            "the long one still waits for a right answer"
        );
    }

    #[test]
    fn a_wrong_answer_is_told_although_another_operation_started() {
        let window = Window::new("manager-cancel");
        let first = window.execute("operation-1");
        let mut helper = window.helper(PROMPT);
        window.asked().reply.send(secret(VALUE)).ok().unwrap();
        assert_eq!(helper.rest()[0], 1);
        let other = window.execute("operation-2");
        let mut retry = window.helper(PROMPT);
        let asked = window.asked();
        assert!(asked.repeated);
        asked.reply.send(secret(VALUE)).ok().unwrap();
        assert_eq!(retry.rest()[0], 1);
        // Only for as long as one of the operations runs that got the answer.
        window.rpc.cancel("operation-1").unwrap();
        let _ = window.rpc.wait(first, Duration::from_secs(5));
        window.rpc.cancel("operation-2").unwrap();
        let _ = window.rpc.wait(other, Duration::from_secs(5));
        let _new = window.execute("operation-3");
        let _helper = window.helper(PROMPT);
        assert!(!window.asked().repeated, "nobody answered for it yet");
    }

    #[test]
    fn an_answer_is_decided_by_one_look_at_the_operations() {
        // The first operation ends and the next one starts before the look, or right after it.
        for (before, sent) in [(true, vec![0]), (false, answered(VALUE.as_bytes()))] {
            let window = Window::new("manager-cancel");
            let first = window.execute("operation-1");
            let mut helper = window.helper(PROMPT);
            let asked = window.asked();
            let (reached, looks) = mpsc::channel();
            let (go_on, waits) = mpsc::channel::<()>();
            *window.broker.looks.lock().unwrap() = Some(Box::new(move || {
                let _ = reached.send(());
                let _ = waits.recv_timeout(Duration::from_secs(5));
            }));
            let answers = thread::spawn(move || asked.reply.send(secret(VALUE)).is_ok());
            let look = || looks.recv_timeout(Duration::from_secs(5)).unwrap();
            look();
            if !before {
                go_on.send(()).unwrap();
                look();
            }
            window.rpc.cancel("operation-1").unwrap();
            let _ = window.rpc.wait(first, Duration::from_secs(5));
            let _next = window.execute("operation-2");
            // Without the other end it stops no more.
            drop(go_on);
            assert!(answers.join().unwrap());
            window.broker.looks.lock().unwrap().take();
            assert_eq!(helper.rest(), sent, "{before}");
            for _ in 0..3 {
                let mut own = window.helper(PROMPT);
                let asked = window.asked();
                assert_eq!(asked.operations, ["operation-2"]);
                assert!(asked.reply.send(secret(VALUE)).is_ok());
                assert_eq!(own.rest(), answered(VALUE.as_bytes()), "{before}");
            }
            assert_eq!(window.helper(PROMPT).rest(), [0], "the count works");
        }
    }

    #[test]
    fn a_closed_dialog_ends_only_the_operations_that_it_named() {
        let window = Window::new("manager-cancel");
        let named = window.execute("operation-1");
        let mut helper = window.helper(PROMPT);
        let asked = window.asked();
        assert_eq!(asked.operations, ["operation-1"]);
        let later = window.execute("operation-later");
        let first = asked.id;
        drop(asked);
        let ended = window.rpc.wait(named, Duration::from_secs(5));
        assert_eq!(ended.unwrap_err().code, "cancelled");
        // Its helper is left over. The other operation asks with one of its own.
        assert_eq!(helper.rest(), [0]);
        window.silent();
        assert_eq!(
            window.rpc.operations().running().operations,
            ["operation-later"]
        );
        let mut own = window.helper(PROMPT);
        let again = window.asked();
        assert_ne!(again.id, first);
        assert_eq!(again.operations, ["operation-later"]);
        assert!(!again.repeated);
        assert!(again.reply.send(secret(VALUE)).is_ok());
        assert_eq!(own.rest(), answered(VALUE.as_bytes()));
        window.rpc.cancel("operation-later").unwrap();
        let _ = window.rpc.wait(later, Duration::from_secs(5));
    }

    #[test]
    fn a_dialog_whose_operations_ended_cancels_no_other() {
        let window = Window::new("manager-cancel");
        let named = window.execute("operation-1");
        let mut helper = window.helper(PROMPT);
        let asked = window.asked();
        let _later = window.execute("operation-later");
        window.rpc.cancel("operation-1").unwrap();
        let _ = window.rpc.wait(named, Duration::from_secs(5));
        assert_eq!(window.closed(), asked.id);
        drop(asked);
        assert_eq!(helper.rest(), [0]);
        window.silent();
        assert_eq!(
            window.rpc.operations().running().operations,
            ["operation-later"]
        );
    }

    #[test]
    fn a_helper_of_another_version_is_a_problem_that_a_restart_solves() {
        let place = Place::new();
        let owner = crate::transport::transport_tests::OwnerFixture::new();
        let ask: Ask = std::sync::Arc::new(|_| panic!("no dialog"));
        let passwords = broker::Passwords::new(Ok("/invented/helper".into()), ask);
        let mut command = owner.command("manager-cancel");
        let _ticket = passwords.prepare(&mut command).unwrap();
        let socket = command
            .get_envs()
            .find(|(name, _)| *name == wire::SOCKET)
            .and_then(|(_, value)| value)
            .map(std::path::PathBuf::from)
            .unwrap();
        assert_eq!(Helper::new(&socket, b"other program").rest(), b"");
        assert_eq!(passwords.problem(), None);
        assert_eq!(Helper::new(&socket, b"VAP\x02later form").rest(), b"");
        assert_eq!(passwords.problem(), Some(Problem::OtherVersion));
        passwords.stop();
        drop(place);
    }

    #[test]
    fn the_directory_of_a_killed_window_is_removed_at_the_next_start() {
        let place = Place::new();
        let ask: Ask = std::sync::Arc::new(|_| {});
        let start =
            || broker::Broker::start(None, &place.0, wire::user(), WAIT, ask.clone()).unwrap();
        let mut ended = std::process::Command::new("true").spawn().unwrap();
        ended.wait().unwrap();
        let make = |name: String| {
            let directory = place.0.join(name);
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&directory)
                .unwrap();
            directory
        };
        let killed = make(format!("subyard-veranda-{}-00", ended.id()));
        let socket = format!("askpass-{}-00.sock", ended.id());
        drop(UnixListener::bind(killed.join(&socket)).unwrap());
        let empty = make(format!("subyard-veranda-{}-01", ended.id()));
        let used = make(format!("subyard-veranda-{}-02", ended.id()));
        let _living = UnixListener::bind(used.join(&socket)).unwrap();
        let foreign = make("subyard-veranda-other".into());
        let (first, first_thread) = start();
        assert!(!killed.exists() && !empty.exists());
        assert!(used.join(&socket).exists() && foreign.exists());
        let (second, second_thread) = start();
        assert!(first.socket().exists(), "of a window that runs");
        for (broker, thread) in [(first, first_thread), (second, second_thread)] {
            broker.stop();
            thread.join().unwrap();
        }
    }

    /// Runs alone in a process of its own, because it takes every descriptor away.
    #[test]
    #[ignore = "started by the test of the full descriptor table"]
    fn full_descriptor_table() {
        let window = Window::new("manager-cancel");
        let _call = window.execute("operation-1");
        // SAFETY: a new socket without an owner, closed with the stream below.
        let raw = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
        assert!(raw >= 0);
        let mut stream: UnixStream = unsafe { std::os::fd::FromRawFd::from_raw_fd(raw) };
        let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
        address.sun_family = libc::AF_UNIX as libc::sa_family_t;
        let path = std::os::unix::ffi::OsStrExt::as_bytes(window.broker.socket().as_os_str());
        for (to, from) in address.sun_path.iter_mut().zip(path) {
            *to = *from as libc::c_char;
        }
        let mut limit: libc::rlimit = unsafe { std::mem::zeroed() };
        // SAFETY: valid pointers. Three descriptors are always open, so no other can be.
        unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
        let none = libc::rlimit {
            rlim_cur: 3,
            ..limit
        };
        unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &none) };
        let size = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
        // SAFETY: the address is valid for its size.
        let connected = unsafe { libc::connect(raw, (&raw const address).cast(), size) };
        assert_eq!(connected, 0);
        let used = || {
            let mut time: libc::timespec = unsafe { std::mem::zeroed() };
            unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) };
            Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
        };
        let before = used();
        thread::sleep(Duration::from_millis(600));
        let spent = used() - before;
        unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) };
        // It takes 0.2 ms, and a loop without a pause takes 20 ms and more on the busiest machine.
        assert!(spent < Duration::from_millis(5), "{spent:?}");
        // The helper that could not be accepted is served now.
        stream
            .write_all(&question(PROMPT).encode().unwrap())
            .unwrap();
        let asked = window.asked();
        assert!(asked.reply.send(secret(VALUE)).is_ok());
        let mut line = vec![];
        stream.read_to_end(&mut line).unwrap();
        assert_eq!(line, answered(VALUE.as_bytes()));
    }
    #[test]
    fn a_full_descriptor_table_costs_no_time_and_passes() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "--nocapture"])
            .arg("askpass::tests::linux::full_descriptor_table")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}{errors}");
        assert!(text.contains("1 passed"), "{text}");
    }

    #[test]
    fn a_helper_that_outlives_its_operation_takes_no_answer_of_another() {
        let window = Window::new("manager-cancel");
        let first = window.execute("operation-1");
        let mut old = window.helper(PROMPT);
        let dialog = window.asked();
        // Both ask at the same time, before anybody has noticed the end of the first one.
        let _second = window.execute("operation-2");
        window.rpc.cancel("operation-1").unwrap();
        let _ = window.rpc.wait(first, Duration::from_secs(5));
        let mut own = window.helper(PROMPT);
        assert_eq!(old.rest(), [0]);
        let mut events = vec![window.events.recv().unwrap(), window.events.recv().unwrap()];
        events.sort_by_key(|event| matches!(event, Event::Asked(_)));
        assert!(matches!(events[0], Event::Closed(id) if id == dialog.id));
        let Event::Asked(next) = events.remove(1) else {
            panic!("no question of its own");
        };
        assert_eq!(next.operations, ["operation-2"]);
        assert!(!next.repeated);
        assert!(next.reply.send(secret(VALUE)).is_ok());
        assert_eq!(own.rest(), answered(VALUE.as_bytes()));
        window.silent();
    }

    #[test]
    fn a_closed_dialog_uses_no_try_of_another_operation() {
        let window = Window::new("manager-cancel");
        let cancelled = window.execute("operation-1");
        let _second = window.execute("operation-2");
        let helper = window.helper(PROMPT);
        let dialog = window.asked();
        window.rpc.cancel("operation-1").unwrap();
        let _ = window.rpc.wait(cancelled, Duration::from_secs(5));
        drop(helper);
        assert_eq!(window.closed(), dialog.id);
        drop(dialog);
        for _ in 0..3 {
            let mut helper = window.helper(PROMPT);
            assert!(window.asked().reply.send(secret(VALUE)).is_ok());
            assert_eq!(helper.rest()[0], 1);
        }
        assert_eq!(window.helper(PROMPT).rest(), [0], "used up");
    }

    #[test]
    fn two_open_questions_share_the_last_try() {
        let window = Window::new("manager-cancel");
        let _call = window.execute("operation-1");
        let ask = |window: &Window| (window.helper(PROMPT), window.asked());
        for _ in 0..2 {
            let (mut helper, asked) = ask(&window);
            assert!(asked.reply.send(secret(VALUE)).is_ok());
            assert_eq!(helper.rest()[0], 1);
        }
        let ((mut third, last), (mut fourth, more)) = (ask(&window), ask(&window));
        // The thread stands still, so only the answer itself can keep the limit.
        let (gate, _other, _shown) = window.halt();
        assert!(last.reply.send(secret(VALUE)).is_ok());
        assert!(more.reply.send(secret(VALUE)).is_ok());
        assert_eq!(third.rest(), answered(VALUE.as_bytes()));
        assert_eq!(fourth.rest(), [0], "nobody answers");
        drop(gate);
        assert_eq!(window.helper(PROMPT).rest(), [0]);
        window.silent();
    }

    #[test]
    fn the_last_try_closes_the_same_question_of_another_helper() {
        let window = Window::new("manager-cancel");
        let _call = window.execute("operation-1");
        let mut open: Vec<_> = (0..4)
            .map(|_| (window.helper(PROMPT), window.asked()))
            .collect();
        let (mut left, last) = open.pop().unwrap();
        for (mut helper, asked) in open {
            assert!(asked.reply.send(secret(VALUE)).is_ok());
            assert_eq!(helper.rest()[0], 1);
        }
        assert_eq!(window.closed(), last.id);
        assert_eq!(left.rest(), [0]);
    }

    #[test]
    fn a_dialog_closes_when_its_operation_ends_although_its_helper_stays() {
        for cancelled_first in [false, true] {
            let window = Window::new("manager-cancel-twice");
            let call = window.execute("operation-1");
            if cancelled_first {
                window.rpc.cancel("operation-1").unwrap();
            }
            let mut helper = window.helper(PROMPT);
            let dialog = window.asked();
            if !cancelled_first {
                window.rpc.cancel("operation-1").unwrap();
            }
            window.silent();
            window.rpc.cancel("operation-1").unwrap();
            let _ = window.rpc.wait(call, Duration::from_secs(5));
            let ended = Instant::now();
            // Nobody connects, answers or closes anything.
            assert_eq!(window.closed(), dialog.id);
            assert_eq!(helper.rest(), [0]);
            assert!(ended.elapsed() < Duration::from_secs(1));
        }
    }

    #[test]
    fn an_answer_after_the_end_of_its_operation_is_discarded_and_no_try() {
        let window = Window::new("manager-cancel");
        let first = window.execute("operation-1");
        let mut helper = window.helper(PROMPT);
        let dialog = window.asked();
        let _second = window.execute("operation-2");
        // The thread stands still and closes nothing.
        let (gate, _other, _shown) = window.halt();
        window.rpc.cancel("operation-1").unwrap();
        let _ = window.rpc.wait(first, Duration::from_secs(5));
        assert!(dialog.reply.send(secret(VALUE)).is_ok());
        assert_eq!(helper.rest(), [0]);
        drop(gate);
        for time in 0..3 {
            let mut helper = window.helper(PROMPT);
            let asked = window.asked();
            assert_eq!(asked.repeated, time > 0);
            assert!(asked.reply.send(secret(VALUE)).is_ok());
            assert_eq!(helper.rest()[0], 1);
        }
    }
}
