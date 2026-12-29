//! The whole way of a password on this computer: the client, a synthetic engine that asks as
//! `sudo` does, and the real helper program. The real tool is never started and every password
//! is invented.
#![cfg(target_os = "linux")]
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use veranda_lib::askpass::{Asks, Event, Problem, Question};
use veranda_lib::client::{Client, VerandaEvent};
use veranda_lib::protected::Secret;

const HELPER: &str = env!("CARGO_BIN_EXE_veranda-askpass");
const PASSWORD: &str = "[sudo] password for tester: ";
const CODE: &str = "One-time password (OATH) for `tester': ";
const SOON: Duration = Duration::from_secs(20);

/// The environment belongs to the whole process, so the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

struct Desk {
    root: PathBuf,
    client: Arc<Client>,
    outcomes: mpsc::Receiver<VerandaEvent>,
    questions: mpsc::Receiver<Event>,
    _turn: MutexGuard<'static, ()>,
}

/// An invented password that no other text contains.
fn canary() -> String {
    let random = fs::read("/proc/sys/kernel/random/uuid").unwrap();
    format!("INVENTED {}", String::from_utf8(random).unwrap().trim())
}
fn secret(value: &str) -> Secret {
    Secret::new(value.as_bytes().to_vec())
}
fn digest(value: &str) -> String {
    use std::io::Write;
    let mut tool = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = tool.stdin.take().unwrap();
    input.write_all(value.as_bytes()).unwrap();
    drop(input);
    let output = tool.wait_with_output().unwrap().stdout;
    String::from_utf8(output).unwrap()[..64].into()
}

impl Desk {
    fn new(questions: &[(&str, &str)], limit: u64) -> Self {
        Self::with_helper(questions, limit, Ok(HELPER.into()))
    }
    fn with_helper(
        questions: &[(&str, &str)],
        limit: u64,
        helper: Result<PathBuf, Problem>,
    ) -> Self {
        let turn = TURN.lock().unwrap_or_else(|failed| failed.into_inner());
        let name = canary().replace("INVENTED ", "")[..8].to_owned();
        let root = std::env::temp_dir().join(format!("vap-{name}"));
        for directory in ["", "bin", "run"] {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(root.join(directory))
                .unwrap();
        }
        let source = Path::new(env!("CARGO_MANIFEST_DIR"));
        let python = std::env::var("VERANDA_TEST_PYTHON").unwrap_or_else(|_| "python3".into());
        let yard = root.join("bin/yard");
        let script = source.join("tests/fake-yard.py");
        let start = format!(
            "#!/bin/sh\nexec '{python}' -I '{}' \"$@\"\n",
            script.display()
        );
        fs::write(&yard, start).unwrap();
        fs::set_permissions(&yard, fs::Permissions::from_mode(0o700)).unwrap();
        let questions: Vec<_> = questions
            .iter()
            .map(|(prompt, right)| serde_json::json!({"prompt":prompt,"sha256":digest(right)}))
            .collect();
        let script = serde_json::json!({"questions":questions,"limit":limit});
        fs::write(root.join("script.json"), script.to_string()).unwrap();
        let mut path = root.join("bin").into_os_string();
        path.push(":/usr/bin:/bin");
        std::env::set_var("PATH", path);
        std::env::set_var("XDG_RUNTIME_DIR", root.join("run"));
        std::env::set_var("VERANDA_FAKE_ROOT", &root);
        std::env::set_var(
            "VERANDA_FAKE_FIXTURES",
            source.join("../contract/yard-rpc/v1/fixtures"),
        );
        // What an outer program set for itself never reaches a session.
        std::env::set_var("SUDO_ASKPASS", "/invented/outer-helper");

        let (sender, outcomes) = mpsc::channel();
        let client = Client::new(
            root.join("store"),
            Arc::new(move |event: VerandaEvent| {
                if event.operation_id.is_some() && event.state != "running" {
                    let _ = sender.send(event);
                }
            }),
        );
        let (sender, questions) = mpsc::channel();
        client.ask_passwords(
            helper,
            Arc::new(move |event| {
                let _ = sender.send(event);
            }),
        );
        Self {
            root,
            client,
            outcomes,
            questions,
            _turn: turn,
        }
    }
    fn start(&self, yard: Option<&str>) -> String {
        let plan = self
            .client
            .plan(None, yard.map(str::to_owned), "init".into(), vec![])
            .unwrap();
        self.client
            .execute(&plan.plan_id, &plan.digest, true)
            .unwrap()
            .operation_id()
            .into()
    }
    fn asked(&self) -> Question {
        match self.questions.recv_timeout(SOON).unwrap() {
            Event::Asked(question) => question,
            Event::Closed(id) => panic!("{id} was closed"),
        }
    }
    fn closed(&self) -> u64 {
        match self.questions.recv_timeout(SOON).unwrap() {
            Event::Closed(id) => id,
            Event::Asked(_) => panic!("a new question"),
        }
    }
    fn outcome(&self, operation: &str) -> (String, String) {
        let event = self.outcomes.recv_timeout(SOON).unwrap();
        assert_eq!(event.operation_id.as_deref(), Some(operation));
        (event.state, event.message.unwrap_or_default())
    }
    fn lines(&self, name: &str) -> Vec<serde_json::Value> {
        fs::read_to_string(self.root.join(name))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
    fn cancels(&self) -> usize {
        let frames = self.lines("frames");
        frames
            .iter()
            .filter(|frame| frame["type"] == "cancel")
            .count()
    }
    fn executes(&self) -> usize {
        let frames = self.lines("frames");
        frames
            .iter()
            .filter(|frame| frame["method"] == "operation.execute")
            .count()
    }
    /// No helper outlives its operation.
    fn helpers_end(&self) {
        for helper in self.lines("helpers") {
            let process = PathBuf::from(format!("/proc/{}", helper["pid"]));
            let deadline = Instant::now() + SOON;
            while process.exists() {
                assert!(Instant::now() < deadline, "a helper is left");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert_eq!(fs::read(self.root.join("helper-stderr")).unwrap(), b"");
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        self.client.shutdown();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn files(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, found);
        } else if path.is_file() {
            found.push(path);
        }
    }
}
fn encodings(value: &str) -> [Vec<u8>; 4] {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let hex: String = value.bytes().map(|byte| format!("{byte:02x}")).collect();
    // Whole groups only; the end depends on what follows.
    let base64 = value
        .as_bytes()
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|group| {
            let bits = u32::from_be_bytes([0, group[0], group[1], group[2]]);
            [18, 12, 6, 0].map(|shift| LETTERS[(bits >> shift) as usize & 63])
        })
        .collect();
    [value.into(), hex.to_uppercase().into(), hex.into(), base64]
}
fn found(bytes: &[u8], value: &str) -> bool {
    encodings(value)
        .iter()
        .any(|form| bytes.windows(form.len()).any(|window| window == form))
}

#[test]
fn a_password_reaches_only_the_tool_that_asked() {
    let (right, wrong) = (canary(), canary());
    let desk = Desk::new(&[(PASSWORD, &right)], 60);
    let operation = desk.start(None);
    let asked = desk.asked();
    assert_eq!((&asked.asks, asked.repeated), (&Asks::Password, false));
    // Another program of this user cannot read the memory of the helper that waits.
    let owner = |process: &str| fs::metadata(format!("/proc/{process}/mem")).unwrap().uid();
    let waiting = desk.lines("helpers")[0]["pid"].to_string();
    if owner("self") != 0 {
        assert_ne!(owner(&waiting), owner("self"));
    }
    assert_eq!(asked.operations, std::slice::from_ref(&operation));
    assert!(asked.reply.send(secret(&wrong)).is_ok());
    let again = desk.asked();
    assert!(again.repeated);
    assert!(again.reply.send(secret(&right)).is_ok());
    let (state, message) = desk.outcome(&operation);
    assert_eq!(state, "completed", "{message}");
    desk.helpers_end();
    // The engine got both answers whole; the second one fits its digest.
    let answers = desk.lines("answers");
    let expected = |value: &str| serde_json::json!({"code":0,"size":value.len() + 1,"line":true});
    assert_eq!(answers, [expected(&wrong), expected(&right)]);

    // The session names the helper and nothing of an outer program.
    let process = desk.lines("process").remove(0);
    let variables = &process["environment"];
    assert_eq!(variables["SUDO_ASKPASS"], HELPER);
    let socket = variables["SUBYARD_VERANDA_ASKPASS_SOCKET"]
        .as_str()
        .unwrap();
    assert!(Path::new(socket).starts_with(desk.root.join("run/subyard-veranda")));

    // A failed operation also writes the log of this client.
    let failed = desk.start(None);
    for _ in 0..3 {
        assert!(desk.asked().reply.send(secret(&wrong)).is_ok());
    }
    let (state, message) = desk.outcome(&failed);
    assert_eq!(state, "failed");
    desk.client.shutdown();
    assert!(!Path::new(socket).exists());

    let mut paths = vec![];
    files(&desk.root, &mut paths);
    for name in ["frames", "process", "rpc-errors.log"] {
        assert!(paths.iter().any(|path| path.ends_with(name)), "{name}");
    }
    for value in [&right, &wrong] {
        assert!(!found(message.as_bytes(), value));
        for path in &paths {
            assert!(!found(&fs::read(path).unwrap(), value), "{path:?}");
        }
        // The search itself works.
        for form in encodings(value) {
            assert!(found(&[b"before ", &form[..], b" after"].concat(), value));
        }
    }
}

#[test]
fn a_one_time_code_is_another_question_and_repeats_with_the_password() {
    let (password, code) = (canary(), "214365".to_owned());
    let desk = Desk::new(&[(PASSWORD, &password), (CODE, &code)], 60);
    let operation = desk.start(None);
    for (answer, asks, repeated) in [
        (&password[..], Asks::Password, false),
        ("000000", Asks::from_prompt(CODE), false),
        (&password[..], Asks::Password, true),
        (&code[..], Asks::from_prompt(CODE), true),
    ] {
        let asked = desk.asked();
        assert_eq!((&asked.asks, asked.repeated), (&asks, repeated));
        assert!(asked.reply.send(secret(answer)).is_ok());
    }
    assert_eq!(desk.outcome(&operation).0, "completed");
    desk.helpers_end();
}

#[test]
fn closing_the_dialog_cancels_the_operation_and_repeats_nothing() {
    let desk = Desk::new(&[(PASSWORD, &canary())], 60);
    let operation = desk.start(None);
    drop(desk.asked());
    assert_eq!(desk.outcome(&operation).0, "cancelled");
    desk.helpers_end();
    assert_eq!(desk.lines("outcomes"), ["cancelled"]);
    // Killed, so it gave no answer that the computer would count as a failed try.
    let killed = serde_json::json!({"code":-9,"size":0,"line":false});
    assert_eq!(desk.lines("answers"), [killed]);
    assert_eq!((desk.cancels(), desk.executes()), (1, 1));
    assert!(desk.questions.try_recv().is_err());
}

#[test]
fn a_dialog_ends_with_its_limit_its_operation_or_its_engine() {
    let password = canary();
    let desk = Desk::new(&[(PASSWORD, &password)], 3);
    let operation = desk.start(None);
    let asked = desk.asked();
    assert_eq!(desk.closed(), asked.id);
    assert_eq!(desk.outcome(&operation).0, "failed");
    assert_eq!(desk.lines("outcomes"), ["root-authorization-timed-out"]);
    drop(asked);
    drop(desk);

    let desk = Desk::new(&[(PASSWORD, &password)], 60);
    let operation = desk.start(None);
    let asked = desk.asked();
    desk.client.cancel(&operation).unwrap();
    assert_eq!(desk.closed(), asked.id);
    assert_eq!(desk.outcome(&operation).0, "cancelled");
    drop(asked);
    assert_eq!(desk.cancels(), 1, "a late reply cancels nothing");

    // The engine is killed; its helper is told that nobody answers.
    let operation = desk.start(None);
    let asked = desk.asked();
    // The cancelled initialization can have written settings. Its session has ended.
    let engines = desk.lines("process");
    assert_eq!(engines.len(), 2);
    let engine = engines[1]["pid"].as_i64().unwrap();
    assert_ne!(engines[0]["pid"], engine);
    // SAFETY: the process is the synthetic engine of this test.
    unsafe { libc::kill(engine as i32, libc::SIGKILL) };
    assert_eq!(desk.closed(), asked.id);
    assert_eq!(desk.outcome(&operation).0, "unknown");
    desk.helpers_end();
}

#[test]
fn two_sessions_ask_each_for_itself() {
    let password = canary();
    let desk = Desk::new(&[(PASSWORD, &password)], 60);
    let first = desk.start(None);
    let owner = desk.asked();
    let second = desk.start(Some("work"));
    let work = desk.asked();
    assert_eq!(
        (owner.yard.as_deref(), owner.operations.clone()),
        (None, vec![first.clone()])
    );
    assert_eq!(work.yard.as_deref(), Some("work"));
    assert_eq!(work.operations, std::slice::from_ref(&second));
    // Cancelling one leaves the other open.
    drop(owner);
    assert_eq!(desk.outcome(&first).0, "cancelled");
    assert!(work.reply.send(secret(&password)).is_ok());
    assert_eq!(desk.outcome(&second).0, "completed");
    let tokens: Vec<_> = desk
        .lines("process")
        .iter()
        .map(|process| process["environment"]["SUBYARD_VERANDA_ASKPASS_SESSION"].clone())
        .collect();
    assert_ne!(tokens[0], tokens[1]);
    desk.helpers_end();
}

#[test]
fn a_closing_window_cancels_what_waits_for_a_password() {
    let desk = Desk::new(&[(PASSWORD, &canary())], 60);
    let operation = desk.start(None);
    let asked = desk.asked();
    desk.client.shutdown();
    assert_eq!(desk.closed(), asked.id);
    assert_eq!(desk.outcome(&operation).0, "cancelled");
    assert_eq!(desk.lines("outcomes"), ["cancelled"]);
    let killed = serde_json::json!({"code":-9,"size":0,"line":false});
    assert_eq!(desk.lines("answers"), [killed]);
    desk.helpers_end();
    let sockets = fs::read_dir(desk.root.join("run/subyard-veranda")).unwrap();
    assert_eq!(sockets.count(), 0);
}

#[test]
fn without_a_usable_helper_the_session_cannot_ask() {
    let desk = Desk::with_helper(&[(PASSWORD, "")], 60, Err(Problem::Unsafe));
    let operation = desk.start(None);
    assert_eq!(desk.outcome(&operation).0, "failed");
    assert_eq!(desk.lines("outcomes"), ["root-authorization-unavailable"]);
    assert_eq!(desk.client.password_problem(), Some(Problem::Unsafe));
    let process = desk.lines("process").remove(0);
    let names = process["environment"].as_object().unwrap();
    assert!(!names.keys().any(|name| name.contains("ASKPASS")));
    assert!(names.contains_key("VERANDA_FAKE_ROOT"));
}

#[test]
fn the_helper_says_nothing_without_a_window() {
    let _turn = TURN.lock().unwrap_or_else(|failed| failed.into_inner());
    let token = "0a".repeat(16);
    let variables = [
        ("SUBYARD_VERANDA_ASKPASS_SOCKET", "/invented/missing.sock"),
        ("SUBYARD_VERANDA_ASKPASS_SESSION", &token),
    ];
    for given in [&variables[..], &variables[..1], &variables[1..], &[]] {
        let output = Command::new(HELPER)
            .arg(PASSWORD)
            .env_clear()
            .envs(given.iter().copied())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{given:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }
}
