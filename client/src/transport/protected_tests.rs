//! Scripted owners for every order, error class and loss of a protected stream. All secrets
//! are invented.
use super::*;
use crate::transport::transport_tests::OwnerFixture;
use std::fs;
use std::path::PathBuf;

const OPERATION: &str = "operation-test";
impl Plan {
    /// Confirms it and returns only how it ended.
    pub(crate) fn outcome(self, value: Option<Secret>) -> Outcome {
        let mut ended = None;
        self.confirm(value, |end| ended = Some(end.outcome));
        ended.expect("the end is always told")
    }
}
fn unheard() -> (VerandaEvent, After) {
    let event = VerandaEvent {
        connection_id: None,
        yard: None,
        operation_id: None,
        state: "unknown".into(),
        message: None,
        error: None,
        follow_ups: vec![],
        answer: None,
        snapshot: None,
    };
    (event, Box::new(|| {}))
}
const VALUE: &str = "INVENTED-value-7f3a";
/// What the scripted owner returns as a link.
const LINK: &str = "invented://pair?code=INVENTED-link-91";

/// Plays the steps after `operation.execute` in order. It writes what it received to files.
const OWNER: &str = r#"
import datetime, json, os, struct, sys, time
root, script = sys.argv[1], json.loads(sys.argv[2])
source, sink = sys.stdin.buffer, sys.stdout.buffer
def note(name, data, mode='ab'):
    with open(os.path.join(root, name), mode) as output:
        output.write(data)
# Only whether the invented secret is there: an environment can hold real ones.
seen = any('INVENTED' in part for part in [*sys.argv, *os.environ, *os.environ.values()])
note('process', b'secret' if seen else b'clean')
note('child.pid', str(os.getpid()).encode(), 'wb')
def read():
    header = source.read(4)
    if len(header) < 4:
        time.sleep(script.get('lingers', 0))
        sys.exit(0)
    body = source.read(struct.unpack('>I', header)[0])
    note('frames', body + b'\n')
    return json.loads(body)
def send(**value):
    body = json.dumps(dict(version=1, **value)).encode()
    sink.write(struct.pack('>I', len(body)) + body)
    sink.flush()
def answer(request, **value):
    send(type='response', id=request['id'], operationId=request['operationId'], **value)
def event(name, sequence, operation, **data):
    send(type='event', event=name, sequence=sequence, revision=sequence, operationId=operation, data=data)
def until_end():
    note('rest', source.read())
def play(steps, request):
    size = request['params'].get('inputBytes', 0)
    for number, step in enumerate(steps, 1):
        step, _, detail = step.partition(':')
        operation = request['operationId']
        if step == 'progress':
            event('operation.started', number, operation)
        elif step == 'ready':
            event('input.ready', number, detail or operation)
        elif step == 'take':
            note('received', source.read(size))
        elif step == 'take-half':
            note('received', source.read(size // 2))
        elif step == 'link':
            link = bytes(byte ^ 0xa5 for byte in script.get('masked', [])) * 8 or 'LINK'.encode()
            event('output.ready', number, operation, outputBytes=int(detail or len(link)))
            sink.write(link)
            sink.flush()
        elif step == 'pause':
            note('paused', b'')
            while not os.path.exists(os.path.join(root, 'go')):
                time.sleep(0.01)
        elif step == 'half-link':
            event('output.ready', number, operation, outputBytes=20)
            sink.write(b'invented')
            sink.flush()
        elif step == 'ok':
            plan = dict(request['plan'], confirmed=True)
            answer(request, result={'plan': plan, 'result': {'schema': 1, 'operationId': operation,
                'status': detail or 'ok', 'output': {'followUps': script.get('followUps', [])}}})
        elif step == 'error':
            answer(request, error={'code': detail, 'message': 'private owner text'})
        elif step == 'refusal':
            codes = [{'source': 'host', 'code': code, 'text': 'root was not granted'} for code in detail.split(',')]
            answer(request, error={'code': 'operation_failed', 'message': 'private owner text',
                                   'data': {'schemaVersion': 1, 'refusals': codes}})
        elif step == 'foreign':
            send(type='response', id='other', operationId=operation, result={})
        elif step == 'garbage':
            sink.write(b'not a frame')
            sink.flush()
        elif step == 'end':
            until_end()
        elif step == 'hang':
            time.sleep(60)
        elif step == 'exit':
            os._exit(3)
request = read()
if script.get('beforePlan'):
    play(script['beforePlan'], request)
with open(os.path.join(script['fixtures'], 'operation-exact.json'), encoding='utf8') as golden:
    exact = json.load(golden)['result']
now = datetime.datetime.now(datetime.timezone.utc)
exact['plan'].update(operationId=request['operationId'], command=request['params']['command'])
exact['plan'].update(script.get('planned', {}))
exact['expiresAt'] = (now + datetime.timedelta(milliseconds=script.get('expiresIn', 300000))).isoformat().replace('+00:00', 'Z')
exact.update(script['terms'])
answer(request, result=exact)
play(script.get('beforeExecute', []), request)
execute = read()
execute['plan'] = exact['plan']
play(script['then'], execute)
until_end()
"#;

const QUICK: Limits = Limits {
    plan: Duration::from_secs(10),
    ready: Duration::from_secs(10),
    bytes: Duration::from_secs(10),
    result: Duration::from_secs(10),
    root_result: Duration::from_secs(10),
    grace: Grace {
        idle: Duration::from_millis(300),
        operation: Duration::from_secs(3),
        terminate: Duration::from_secs(1),
    },
};

pub(crate) struct StreamOwner {
    fixture: OwnerFixture,
    processes: Processes,
    script: Value,
    limits: Limits,
    /// What the client was told at the end of an execution.
    finished: Arc<Mutex<Vec<Vec<FollowUp>>>>,
}

impl StreamOwner {
    pub(crate) fn new(kind: Kind, then: &[&str]) -> Self {
        let terms = match kind {
            Kind::Credential | Kind::ProfileSetup => json!({"input":{"maxBytes":65536}}),
            Kind::PairingLink => json!({"output":{"maxBytes":4096}}),
            Kind::RootPassword => json!({"input":{"kind":"root-password","maxBytes":1024}}),
        };
        Self {
            fixture: OwnerFixture::new(),
            processes: Processes::default(),
            script: json!({
                "terms": terms,
                "planned": {"privilege":{"root":"conditional","steps":[]}},
                "then": then,
                "fixtures": concat!(env!("CARGO_MANIFEST_DIR"), "/../contract/yard-rpc/v1/fixtures"),
            }),
            limits: QUICK,
            finished: Arc::default(),
        }
    }
    pub(crate) fn with(mut self, name: &str, value: Value) -> Self {
        self.script[name] = value;
        self
    }
    fn limited(mut self, change: impl FnOnce(&mut Limits)) -> Self {
        change(&mut self.limits);
        self
    }
    pub(crate) fn root(&self) -> PathBuf {
        self.fixture.store_root().parent().unwrap().into()
    }
    pub(crate) fn command(&self) -> Command {
        let python = std::env::var_os("VERANDA_TEST_PYTHON").unwrap_or_else(|| "python3".into());
        let mut command = Command::new(python);
        // Nothing else of this environment: what the tests run in is not theirs to pass on.
        let kept = ["PATH", "LD_LIBRARY_PATH", "SystemRoot", "TMPDIR", "TEMP"]
            .into_iter()
            .filter_map(|name| Some((name, std::env::var_os(name)?)));
        command
            .env_clear()
            .envs(kept)
            .args(["-I", "-u", "-c", &OWNER.replace("LINK", LINK)])
            .arg(self.root())
            .arg(self.script.to_string());
        command
    }
    fn plan_with(
        &self,
        kind: Kind,
        cancel: &Cancel,
        admit: Result<(), NativeError>,
    ) -> Result<Plan, NativeError> {
        self.plan_admitted(kind, cancel, Box::new(move || admit.clone()))
    }
    fn plan_admitted(
        &self,
        kind: Kind,
        cancel: &Cancel,
        admit: Admit,
    ) -> Result<Plan, NativeError> {
        let finished = self.finished.clone();
        Opening {
            command: self.command(),
            kind,
            parameters: json!({"command":"keys","arguments":["add","invented"],"exact":true,"stepSchema":1}),
            operation_id: OPERATION.into(),
            processes: &self.processes,
            diagnostics: Some(DiagnosticLog::new(self.fixture.store_root())),
            limits: self.limits,
            admit,
            finished: Box::new(move |follow_ups, _| {
                finished.lock().unwrap().push(follow_ups);
                unheard()
            }),
        }
        .plan(cancel, |raw, ended| {
            crate::client::review_plan(raw, OPERATION, "keys", ended)
        })
    }
    /// Only the exchange with the process, without a reader.
    fn exchange(&self) -> (std::process::Child, Exchange) {
        let mut command = self.command();
        command.stdin(Stdio::piped()).stdout(Stdio::null());
        let mut child = command.spawn().unwrap();
        let input = Input::new(child.stdin.take().unwrap()).unwrap();
        (child, Exchange::new(input))
    }
    fn plan(&self, kind: Kind) -> Plan {
        self.plan_with(kind, &Cancel::default(), Ok(())).unwrap()
    }
    pub(crate) fn file(&self, name: &str) -> Vec<u8> {
        fs::read(self.root().join(name)).unwrap_or_default()
    }
    /// The requests in the order the owner received them.
    pub(crate) fn frames(&self) -> Vec<Value> {
        self.file("frames")
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect()
    }
    fn methods(&self) -> Vec<String> {
        self.frames()
            .iter()
            .map(|frame| frame["method"].as_str().unwrap_or("cancel").into())
            .collect()
    }
    /// The background end of the stream left no process.
    pub(crate) fn assert_ends(&self) {
        #[cfg(unix)]
        {
            let pid: i32 = String::from_utf8(self.file("child.pid"))
                .unwrap()
                .parse()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while unsafe { libc::kill(pid, 0) } == 0 {
                assert!(Instant::now() < deadline, "the stream left its process");
                thread::sleep(POLL);
            }
        }
    }
    fn wait_for(&self, name: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.root().join(name).exists() {
            assert!(Instant::now() < deadline, "no {name}");
            thread::sleep(POLL);
        }
    }
}

fn secret(value: &str) -> Option<Secret> {
    Some(Secret::new(value.as_bytes().to_vec()))
}
/// The outcome in words, without its secret.
pub(crate) fn told(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Done(link) => format!("done{}", if link.is_some() { " link" } else { "" }),
        Outcome::Unchanged(error) => format!("unchanged {}", error.code),
        Outcome::Unknown(error) => format!("unknown {}", error.code),
    }
}
pub(crate) fn contains(bytes: &[u8], part: &str) -> bool {
    bytes
        .windows(part.len())
        .any(|window| window == part.as_bytes())
}
/// Every file below a directory.
pub(crate) fn files(root: &std::path::Path) -> Vec<PathBuf> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flat_map(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

#[test]
fn a_value_follows_its_plan_confirmation_and_ready_event_and_only_as_raw_bytes() {
    for kind in [Kind::Credential, Kind::ProfileSetup, Kind::RootPassword] {
        let owner = StreamOwner::new(kind, &["progress", "ready", "take", "ok"]);
        let plan = owner.plan(kind);
        assert_eq!(
            owner.methods(),
            ["operation.plan"],
            "nothing before the review"
        );
        let digest = plan.review().digest.clone();
        assert_eq!(told(&plan.outcome(secret(VALUE))), "done");
        owner.assert_ends();
        let frames = owner.frames();
        assert_eq!(frames.len(), 2, "one plan and one execution: {frames:?}");
        assert_eq!(
            frames[1]["params"],
            json!({"confirmed":true,"digest":digest,"inputBytes":VALUE.len()})
        );
        assert_eq!(frames[1]["operationId"], frames[0]["operationId"]);
        assert_eq!(owner.file("received"), VALUE.as_bytes());
        assert_eq!(owner.file("rest"), b"", "nothing follows the bytes");
        assert_eq!(*owner.finished.lock().unwrap(), [vec![]]);
    }
}

#[test]
fn a_link_is_delivered_only_after_the_successful_final_response() {
    let kind = Kind::PairingLink;
    let owner = StreamOwner::new(kind, &["progress", "link", "ok"]);
    let plan = owner.plan(kind);
    assert_eq!(
        (plan.max_input(), plan.password()),
        (None, Password::NotNeeded)
    );
    let Outcome::Done(Some(link)) = plan.outcome(None) else {
        panic!("no link");
    };
    assert_eq!(link.expose(), LINK.as_bytes());
    assert!(owner.frames()[1]["params"].get("inputBytes").is_none());
    owner.assert_ends();
}

#[test]
fn the_bytes_reach_no_frame_argument_variable_log_or_error() {
    let mut logs = 0;
    for (kind, value, then) in [
        (
            Kind::Credential,
            true,
            ["ready", "take", "error:plan_stale"],
        ),
        (Kind::Credential, true, ["ready", "take", "garbage"]),
        (Kind::RootPassword, true, ["ready", "take", "exit"]),
        (Kind::PairingLink, false, ["link", "error:internal", "end"]),
        (Kind::PairingLink, false, ["link:9", "ok", "end"]),
    ] {
        let owner = StreamOwner::new(kind, &then);
        let outcome = owner
            .plan(kind)
            .outcome(value.then(|| secret(VALUE)).flatten());
        let Outcome::Unknown(error) = outcome else {
            panic!("{then:?}: {}", told(&outcome));
        };
        owner.assert_ends();
        let shown = format!("{error:?} {}", error.summary());
        // The owner's own record of the received value is the only file that may have it.
        let mut texts = vec![("error".to_string(), shown.into_bytes())];
        for path in files(&owner.root()) {
            if !path.ends_with("received") {
                texts.push((path.display().to_string(), fs::read(&path).unwrap()));
            }
        }
        logs += texts
            .iter()
            .filter(|(name, _)| name.ends_with(crate::diagnostics::FILE))
            .count();
        for (name, bytes) in texts {
            assert!(!contains(&bytes, VALUE), "{then:?}: value in {name}");
            assert!(
                !contains(&bytes, "INVENTED-link"),
                "{then:?}: link in {name}"
            );
        }
        assert_eq!(owner.file("process"), b"clean", "{then:?}");
    }
    assert!(logs >= 4, "failures are logged without the bytes");
}

/// `Secret` must not gain a way to be printed, copied or stored. If it implements one of the
/// traits, the inferred parameter is ambiguous and this does not compile.
#[test]
fn a_secret_cannot_be_printed_copied_or_serialized() {
    trait Lacks<Marker> {
        fn holds() {}
    }
    struct Debugs;
    struct Displays;
    struct Clones;
    struct Serializes;
    impl<T> Lacks<()> for T {}
    impl<T: std::fmt::Debug> Lacks<Debugs> for T {}
    impl<T: std::fmt::Display> Lacks<Displays> for T {}
    impl<T: Clone> Lacks<Clones> for T {}
    impl<T: Serialize> Lacks<Serializes> for T {}
    <Secret as Lacks<_>>::holds();
    <Outcome as Lacks<_>>::holds();
}

/// Looks for a marker in the writable memory of this process. The marker is given masked, so
/// the search does not find itself.
#[cfg(target_os = "linux")]
pub(crate) fn copies_in_memory(masked: &[u8; 32]) -> usize {
    use std::os::unix::fs::FileExt;
    let memory = fs::File::open("/proc/self/mem").unwrap();
    let maps = fs::read_to_string("/proc/self/maps").unwrap();
    let mut buffer = Secret::new(vec![0; 1 << 20]);
    let mut found = 0;
    for line in maps.lines() {
        let mut fields = line.split_whitespace();
        let (range, mode) = (fields.next().unwrap(), fields.next().unwrap());
        if !mode.starts_with("rw") {
            continue;
        }
        let (start, end) = range.split_once('-').unwrap();
        let mut at = u64::from_str_radix(start, 16).unwrap();
        let end = u64::from_str_radix(end, 16).unwrap();
        let own = buffer.0.as_ptr() as u64;
        while at < end {
            let want = (end - at).min(buffer.0.len() as u64) as usize;
            let Ok(count @ 1..) = memory.read_at(&mut buffer.0[..want], at) else {
                break;
            };
            for (offset, window) in buffer.0[..count].windows(masked.len()).enumerate() {
                let address = at + offset as u64;
                if window[0] == masked[0] ^ 0xa5
                    && !(own..own + buffer.0.len() as u64).contains(&address)
                    && window
                        .iter()
                        .zip(masked)
                        .all(|(byte, mask)| byte ^ 0xa5 == *mask)
                {
                    found += 1;
                }
            }
            if count < want || at + count as u64 >= end {
                break;
            }
            at += (count - masked.len()) as u64;
        }
    }
    found
}

#[cfg(target_os = "linux")]
#[test]
fn no_copy_of_a_sent_value_stays_in_the_memory_of_this_process() {
    let mut masked = [0; 32];
    getrandom::fill(&mut masked).unwrap();
    let marked = || {
        let mut value = Secret::new(vec![0; 4096]);
        for (byte, mask) in value.0.iter_mut().zip(masked.iter().cycle()) {
            *byte = mask ^ 0xa5;
        }
        value
    };
    let held = marked();
    assert!(
        copies_in_memory(&masked) > 0,
        "the search finds a held value"
    );
    drop(held);
    for then in [["ready", "take", "ok"], ["ready", "take", "exit"]] {
        let owner = StreamOwner::new(Kind::Credential, &then);
        let plan = owner.plan(Kind::Credential);
        let outcome = plan.outcome(Some(marked()));
        assert_eq!(told(&outcome).starts_with("done"), then[2] == "ok");
        assert_eq!(copies_in_memory(&masked), 0, "{then:?}");
    }
}

/// A received link, one that is shorter than announced and one that is too long.
#[cfg(target_os = "linux")]
#[test]
fn no_copy_of_a_received_link_stays_in_the_memory_of_this_process() {
    for (then, terms, expected) in [
        (&["link", "ok"][..], 4096, "done link"),
        (&["link", "exit"], 4096, "unknown disconnected"),
        (&["link:300", "exit"], 4096, "unknown disconnected"),
        (&["link:100", "ok"], 4096, "unknown invalid_response"),
        (&["link", "ok"], 64, "unknown invalid_response"),
    ] {
        let mut masked = [0; 32];
        getrandom::fill(&mut masked).unwrap();
        // The rest of a link is no length of a frame.
        masked.iter_mut().for_each(|byte| *byte &= 0x7f);
        let owner = StreamOwner::new(Kind::PairingLink, then)
            .with("masked", json!(masked))
            .with("terms", json!({"output":{"maxBytes":terms}}));
        let outcome = owner.plan(Kind::PairingLink).outcome(None);
        assert_eq!(told(&outcome), expected, "{then:?}");
        if let Outcome::Done(Some(link)) = &outcome {
            assert_eq!(link.len(), 256);
            assert!(
                copies_in_memory(&masked) > 0,
                "the search finds a held link"
            );
        }
        drop(outcome);
        // The reader drops what it read of a broken link after the end of the output.
        let deadline = Instant::now() + Duration::from_secs(5);
        while copies_in_memory(&masked) > 0 {
            assert!(Instant::now() < deadline, "{then:?}: a copy is left");
            thread::sleep(POLL);
        }
    }
}

#[test]
fn every_error_and_loss_has_the_outcome_that_the_contract_states() {
    use Kind::{Credential, PairingLink, ProfileSetup, RootPassword};
    // The kinds, whether a value is sent, what the owner does and the outcome.
    type Case<'a> = (&'a [Kind], bool, &'a [&'a str], &'a str);
    let stored: &[Kind] = &[Credential, ProfileSetup];
    let sent: &[Kind] = &[Credential, ProfileSetup, RootPassword];
    let cases: &[Case] = &[
        // Before the bytes.
        (stored, true, &["exit"], "unchanged disconnected"),
        (&[RootPassword], true, &["exit"], "unknown disconnected"),
        (sent, true, &["error:plan_stale"], "unchanged plan_stale"),
        (
            sent,
            true,
            &["error:plan_binding_invalid"],
            "unchanged plan_stale",
        ),
        (
            sent,
            true,
            &["error:internal"],
            "unchanged owner_request_failed",
        ),
        (
            sent,
            true,
            &["error:invalid_params"],
            "unchanged owner_request_failed",
        ),
        (sent, true, &["ok"], "unknown invalid_response"),
        (sent, true, &["garbage"], "unknown invalid_response"),
        (sent, true, &["foreign"], "unknown invalid_response"),
        (
            sent,
            true,
            &["ready:operation-other"],
            "unknown invalid_response",
        ),
        (sent, true, &["link"], "unknown invalid_response"),
        // While they are written, and after them.
        (
            sent,
            true,
            &["ready", "take-half", "exit"],
            "unknown disconnected",
        ),
        (
            sent,
            true,
            &["ready", "take", "exit"],
            "unknown disconnected",
        ),
        (
            sent,
            true,
            &["ready", "take", "error:plan_stale"],
            "unknown plan_stale",
        ),
        (
            sent,
            true,
            &["ready", "take", "error:internal"],
            "unknown owner_request_failed",
        ),
        (
            sent,
            true,
            &["ready", "take", "error:future_code"],
            "unknown owner_request_failed",
        ),
        (
            sent,
            true,
            &["ready", "take", "error:owner_context_changed"],
            "unknown owner_context_changed",
        ),
        (
            sent,
            true,
            &["ready", "take", "error:plan_binding_invalid"],
            "unchanged plan_stale",
        ),
        (
            sent,
            true,
            &["ready", "take", "error:invalid_params"],
            "unchanged protected_value_refused",
        ),
        (
            sent,
            true,
            &["ready", "take", "error:invalid_request"],
            "unchanged owner_request_failed",
        ),
        (
            sent,
            true,
            &["ready", "take", "error:confirmation_required"],
            "unchanged confirmation_required",
        ),
        (
            stored,
            true,
            &["ready", "take", "error:cancelled"],
            "unchanged cancelled",
        ),
        (
            stored,
            true,
            &["ready", "take", "error:deadline_exceeded"],
            "unchanged owner_request_failed",
        ),
        (
            &[RootPassword],
            true,
            &["ready", "take", "error:cancelled"],
            "unknown cancelled",
        ),
        (
            &[RootPassword],
            true,
            &["ready", "take", "error:deadline_exceeded"],
            "unknown owner_request_failed",
        ),
        (
            sent,
            true,
            &["ready", "take", "ready"],
            "unknown invalid_response",
        ),
        (
            sent,
            true,
            &["ready", "take", "garbage"],
            "unknown invalid_response",
        ),
        (
            sent,
            true,
            &["ready", "take", "ok:failed"],
            "unknown invalid_response",
        ),
        // The password was refused, or a step of the running operation was.
        (
            &[RootPassword],
            true,
            &["ready", "take", "refusal:root-authorization-failed"],
            "unchanged owner_request_failed",
        ),
        (
            &[RootPassword],
            true,
            &["ready", "take", "refusal:root-authorization-timed-out"],
            "unchanged owner_request_failed",
        ),
        (
            &[RootPassword],
            true,
            &[
                "ready",
                "take",
                "refusal:root-authorization-not-session-wide",
            ],
            "unchanged owner_request_failed",
        ),
        (
            &[RootPassword],
            true,
            &["ready", "take", "refusal:root-authorization-unavailable"],
            "unknown owner_request_failed",
        ),
        (
            &[RootPassword],
            true,
            &[
                "ready",
                "take",
                "refusal:root-authorization-failed,yard-ssh-active",
            ],
            "unknown owner_request_failed",
        ),
        (
            stored,
            true,
            &["ready", "take", "refusal:root-authorization-failed"],
            "unknown owner_request_failed",
        ),
        // Without a value the operation runs at once.
        (&[RootPassword], false, &["ok"], "done"),
        (&[RootPassword], false, &["exit"], "unknown disconnected"),
        (
            &[RootPassword],
            false,
            &["error:plan_stale"],
            "unknown plan_stale",
        ),
        (
            &[RootPassword],
            false,
            &["error:cancelled"],
            "unknown cancelled",
        ),
        (
            &[RootPassword],
            false,
            &["error:invalid_params"],
            "unchanged owner_request_failed",
        ),
        (
            &[RootPassword],
            false,
            &["refusal:root-authorization-unavailable"],
            "unknown owner_request_failed",
        ),
        (
            &[RootPassword],
            false,
            &["refusal:root-authorization-failed"],
            "unknown owner_request_failed",
        ),
        (
            &[RootPassword],
            false,
            &["ready"],
            "unknown invalid_response",
        ),
        // A link counts only with its final response.
        (&[PairingLink], false, &["exit"], "unknown disconnected"),
        (
            &[PairingLink],
            false,
            &["error:plan_binding_invalid"],
            "unchanged plan_stale",
        ),
        (
            &[PairingLink],
            false,
            &["error:invalid_params"],
            "unchanged owner_request_failed",
        ),
        (
            &[PairingLink],
            false,
            &["error:invalid_request"],
            "unchanged owner_request_failed",
        ),
        (
            &[PairingLink],
            false,
            &["error:confirmation_required"],
            "unchanged confirmation_required",
        ),
        (
            &[PairingLink],
            false,
            &["error:cancelled"],
            "unknown cancelled",
        ),
        (
            &[PairingLink],
            false,
            &["error:deadline_exceeded"],
            "unknown owner_request_failed",
        ),
        (
            &[PairingLink],
            false,
            &["error:plan_stale"],
            "unknown plan_stale",
        ),
        (&[PairingLink], false, &["ok"], "unknown invalid_response"),
        (
            &[PairingLink],
            false,
            &["half-link", "exit"],
            "unknown disconnected",
        ),
        (
            &[PairingLink],
            false,
            &["link", "exit"],
            "unknown disconnected",
        ),
        (
            &[PairingLink],
            false,
            &["link", "error:internal"],
            "unknown owner_request_failed",
        ),
        (
            &[PairingLink],
            false,
            &["link", "ok:failed"],
            "unknown invalid_response",
        ),
        (
            &[PairingLink],
            false,
            &["link", "link", "ok"],
            "unknown invalid_response",
        ),
        (
            &[PairingLink],
            false,
            &["link:0"],
            "unknown invalid_response",
        ),
        (
            &[PairingLink],
            false,
            &["link:4097"],
            "unknown invalid_response",
        ),
        (
            &[PairingLink],
            false,
            &["ready"],
            "unknown invalid_response",
        ),
    ];
    // Many interpreters start here, so a few at a time.
    let next = AtomicU64::new(0);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((kinds, value, then, expected)) =
                    cases.get(next.fetch_add(1, Ordering::Relaxed) as usize)
                {
                    for kind in *kinds {
                        let owner = StreamOwner::new(*kind, then);
                        // Larger than a pipe, so that a loss can hit the bytes themselves.
                        let value = value.then(|| match kind {
                            RootPassword => Secret::new(vec![b'v'; 1024]),
                            _ => Secret::new(vec![b'v'; 65536]),
                        });
                        let outcome = owner.plan(*kind).outcome(value);
                        assert_eq!(told(&outcome), *expected, "{kind:?} {then:?}");
                        if let Outcome::Unknown(error) = &outcome {
                            assert!(error.message.contains("does not know"), "{then:?}");
                        }
                        owner.assert_ends();
                        assert_eq!(owner.methods(), ["operation.plan", "operation.execute"]);
                        assert_eq!(owner.file("rest"), b"", "{kind:?} {then:?}: sent again");
                    }
                }
            });
        }
    });
}

#[test]
fn a_plan_whose_input_or_output_is_not_the_one_of_the_stream_is_refused() {
    for (kind, terms) in [
        (Kind::Credential, json!({})),
        (Kind::Credential, json!({"input":{"maxBytes":0}})),
        (Kind::Credential, json!({"input":{"maxBytes":-1}})),
        (
            Kind::Credential,
            json!({"input":{"kind":"root-password","maxBytes":64}}),
        ),
        (
            Kind::ProfileSetup,
            json!({"input":{"maxBytes":64},"output":{"maxBytes":64}}),
        ),
        (Kind::PairingLink, json!({"input":{"maxBytes":64}})),
        (
            Kind::PairingLink,
            json!({"output":{"maxBytes":MAX_BYTES + 1}}),
        ),
        (Kind::RootPassword, json!({"input":{"maxBytes":64}})),
        (
            Kind::RootPassword,
            json!({"input":{"kind":"one-time-code","maxBytes":64}}),
        ),
    ] {
        let owner = StreamOwner::new(kind, &["ok"]).with("terms", terms.clone());
        let refused = owner.plan_with(kind, &Cancel::default(), Ok(()));
        assert_eq!(
            refused.err().unwrap().code,
            "invalid_response",
            "{kind:?} {terms}"
        );
        owner.assert_ends();
        assert_eq!(owner.methods(), ["operation.plan"]);
    }
}

#[test]
fn a_stream_may_plan_as_long_as_a_session() {
    assert_eq!(LIMITS.plan, PLAN_LIMIT);
}

#[test]
fn errors_before_a_plan_say_why_and_leave_no_process() {
    for (before, code) in [
        ("error:plan_failed", "plan_failed"),
        ("error:internal", "owner_request_failed"),
        (
            "error:interactive_or_payload_command",
            "protected_operation",
        ),
        ("exit", "disconnected"),
        ("garbage", "invalid_response"),
        ("ready", "invalid_response"),
        ("link", "invalid_response"),
    ] {
        let owner = StreamOwner::new(Kind::Credential, &[]).with("beforePlan", json!([before]));
        let refused = owner.plan_with(Kind::Credential, &Cancel::default(), Ok(()));
        assert_eq!(refused.err().unwrap().code, code, "{before}");
        owner.assert_ends();
    }
}

#[test]
fn the_password_question_follows_the_plan() {
    let asks = json!({"input":{"kind":"root-password","maxBytes":1024}});
    for (terms, privilege, expected) in [
        (
            &asks,
            json!({"root":"required","steps":["a"]}),
            Password::Needed,
        ),
        (
            &asks,
            json!({"root":"conditional","steps":["a"]}),
            Password::Optional,
        ),
        (&asks, Value::Null, Password::Optional),
        (
            &asks,
            json!({"root":"none","steps":[]}),
            Password::NotNeeded,
        ),
        (
            &json!({}),
            json!({"root":"required","steps":["a"]}),
            Password::NotNeeded,
        ),
    ] {
        let owner = StreamOwner::new(Kind::RootPassword, &["ok"])
            .with("terms", terms.clone())
            .with("planned", json!({"privilege":privilege}));
        let plan = owner.plan(Kind::RootPassword);
        assert_eq!(plan.password(), expected, "{privilege}");
        if expected == Password::NotNeeded {
            let refused = plan.outcome(secret(VALUE));
            assert_eq!(told(&refused), "unchanged protected_value_invalid");
            assert_eq!(owner.methods(), ["operation.plan"]);
        }
    }
}

#[test]
fn a_value_that_does_not_fit_or_a_changed_registration_sends_nothing() {
    let changed = || Err(NativeError::new("connection_changed", "changed"));
    for (kind, value, admit, code) in [
        (Kind::Credential, None, Ok(()), "protected_value_invalid"),
        (
            Kind::Credential,
            secret(""),
            Ok(()),
            "protected_value_invalid",
        ),
        (
            Kind::Credential,
            Some(Secret::new(vec![b'v'; 65537])),
            Ok(()),
            "protected_value_invalid",
        ),
        (
            Kind::PairingLink,
            secret(VALUE),
            Ok(()),
            "protected_value_invalid",
        ),
        (
            Kind::Credential,
            secret(VALUE),
            changed(),
            "connection_changed",
        ),
    ] {
        let owner = StreamOwner::new(kind, &["ready", "take", "ok"]);
        let plan = owner.plan_with(kind, &Cancel::default(), admit).unwrap();
        assert_eq!(told(&plan.outcome(value)), format!("unchanged {code}"));
        owner.assert_ends();
        assert_eq!(owner.methods(), ["operation.plan"]);
        assert!(owner.finished.lock().unwrap().is_empty());
    }
}

#[test]
fn every_wait_has_a_limit_and_a_late_answer_to_the_closed_input_counts() {
    let short = Duration::from_millis(300);
    let kind = Kind::Credential;

    let owner = StreamOwner::new(kind, &[])
        .with("beforePlan", json!(["hang"]))
        .limited(|limits| limits.plan = Duration::from_secs(1));
    let refused = owner.plan_with(kind, &Cancel::default(), Ok(()));
    assert_eq!(refused.err().unwrap().code, "rpc_timeout");
    owner.assert_ends();

    for (then, expected) in [
        (&["hang"][..], "unchanged rpc_timeout"),
        // The owner stops reading, so the bytes fill the pipe.
        (&["ready", "hang"], "unknown rpc_timeout"),
        (&["ready", "take", "hang"], "unknown rpc_timeout"),
        (
            &["ready", "take", "end", "error:cancelled"],
            "unchanged cancelled",
        ),
        (&["ready", "take", "end", "ok"], "done"),
    ] {
        let owner = StreamOwner::new(kind, then)
            .with("terms", json!({"input":{"maxBytes":MAX_BYTES}}))
            .limited(|limits| {
                limits.ready = short;
                limits.bytes = short;
                limits.result = short;
                limits.grace.operation = Duration::from_secs(1);
            });
        let plan = owner.plan(kind);
        let started = Instant::now();
        let outcome = plan.outcome(Some(Secret::new(vec![b'v'; MAX_BYTES])));
        assert_eq!(told(&outcome), expected, "{then:?}");
        assert!(started.elapsed() < Duration::from_secs(8), "{then:?}");
        owner.assert_ends();
        assert_eq!(owner.file("rest"), b"", "{then:?}: only the input closes");
    }
}

#[test]
fn cancel_closes_the_input_at_every_point_and_sends_nothing_more() {
    let kind = Kind::Credential;
    let early = Cancel::default();
    early.cancel();
    let owner = StreamOwner::new(kind, &[]).with("beforePlan", json!(["hang"]));
    let refused = owner.plan_with(kind, &early, Ok(()));
    assert_eq!(refused.err().unwrap().code, "cancelled");
    assert!(owner.frames().is_empty());
    assert!(
        owner.processes.children.lock().unwrap().is_empty(),
        "no process was started"
    );

    let planning = Cancel::default();
    let owner = StreamOwner::new(kind, &[]).with("beforePlan", json!(["hang"]));
    thread::scope(|scope| {
        let refused = scope.spawn(|| owner.plan_with(kind, &planning, Ok(())));
        owner.wait_for("frames");
        planning.cancel();
        assert_eq!(refused.join().unwrap().err().unwrap().code, "cancelled");
    });
    owner.assert_ends();

    let reviewed = Cancel::default();
    let owner = StreamOwner::new(kind, &["ready", "take", "ok"]);
    let plan = owner.plan_with(kind, &reviewed, Ok(())).unwrap();
    reviewed.cancel();
    assert_eq!(told(&plan.outcome(secret(VALUE))), "unchanged cancelled");
    owner.assert_ends();
    assert_eq!(owner.methods(), ["operation.plan"]);

    // While the operation runs, before and after the bytes. The step before the wait
    // leaves a file that tells how far the owner is.
    for (kind, value, then, reached, expected) in [
        (
            Kind::Credential,
            true,
            &["end", "ready", "exit"][..],
            "",
            "unchanged cancelled",
        ),
        (
            Kind::Credential,
            true,
            &["ready", "take", "end", "error:cancelled"],
            "received",
            "unchanged cancelled",
        ),
        (
            Kind::Credential,
            true,
            &["ready", "take", "end", "exit"],
            "received",
            "unknown cancelled",
        ),
        (
            Kind::RootPassword,
            true,
            &["ready", "take", "end", "error:cancelled"],
            "received",
            "unknown cancelled",
        ),
        // Without an answer a root operation is unknown, also before the password.
        (
            Kind::RootPassword,
            true,
            &["end", "ready", "exit"],
            "",
            "unknown cancelled",
        ),
        (
            Kind::RootPassword,
            true,
            &["end", "error:cancelled"],
            "",
            "unchanged cancelled",
        ),
        (
            Kind::RootPassword,
            false,
            &["end", "exit"],
            "",
            "unknown cancelled",
        ),
        (
            Kind::PairingLink,
            false,
            &["end", "error:cancelled"],
            "",
            "unknown cancelled",
        ),
        (
            Kind::PairingLink,
            false,
            &["end", "link", "ok"],
            "",
            "done link",
        ),
    ] {
        let running = Cancel::default();
        let owner = StreamOwner::new(kind, then);
        let plan = owner.plan_with(kind, &running, Ok(())).unwrap();
        thread::scope(|scope| {
            let outcome = scope.spawn(|| plan.outcome(value.then(|| secret(VALUE)).flatten()));
            if reached.is_empty() {
                let deadline = Instant::now() + Duration::from_secs(5);
                while owner
                    .file("frames")
                    .iter()
                    .filter(|byte| **byte == b'\n')
                    .count()
                    < 2
                {
                    assert!(Instant::now() < deadline);
                    thread::sleep(POLL);
                }
            } else {
                owner.wait_for(reached);
            }
            running.cancel();
            assert_eq!(
                told(&outcome.join().unwrap()),
                expected,
                "{kind:?} {then:?}"
            );
        });
        owner.assert_ends();
        assert_eq!(
            owner.file("rest"),
            b"",
            "{then:?}: a cancel frame or the bytes"
        );
        assert_eq!(owner.methods(), ["operation.plan", "operation.execute"]);
    }
}

#[test]
fn an_unused_plan_ends_its_process_when_it_is_dropped_or_expires() {
    let owner = StreamOwner::new(Kind::Credential, &[])
        .with("lingers", json!(60))
        .limited(|limits| limits.grace.idle = Duration::from_secs(2));
    let plan = owner.plan(Kind::Credential);
    let started = Instant::now();
    drop(plan);
    assert!(
        started.elapsed() < Duration::from_millis(200),
        "drop waited"
    );
    owner.assert_ends();

    let owner =
        StreamOwner::new(Kind::Credential, &["ready", "take", "ok"]).with("expiresIn", json!(3000));
    let plan = owner.plan(Kind::Credential);
    owner.assert_ends();
    // The process is gone before the reader has seen the end of its output.
    let deadline = Instant::now() + Duration::from_secs(5);
    while !plan.review().session_ended() {
        assert!(Instant::now() < deadline, "the review does not end");
        thread::sleep(POLL);
    }
    assert_eq!(told(&plan.outcome(secret(VALUE))), "unchanged plan_stale");
    assert_eq!(owner.methods(), ["operation.plan"]);
}

#[test]
fn a_ready_event_before_the_execution_ends_the_stream() {
    for (kind, early) in [
        (Kind::Credential, "ready"),
        (Kind::RootPassword, "ready"),
        (Kind::PairingLink, "link"),
        (Kind::Credential, "error:internal"),
    ] {
        let owner = StreamOwner::new(kind, &["take", "ok"]).with("beforeExecute", json!([early]));
        // The event can overtake the end of the planning.
        let error = match owner.plan_with(kind, &Cancel::default(), Ok(())) {
            Err(error) => error,
            Ok(plan) => {
                let deadline = Instant::now() + Duration::from_secs(5);
                while !plan.review().session_ended() {
                    assert!(Instant::now() < deadline, "the stream does not end");
                    thread::sleep(POLL);
                }
                let value = (kind != Kind::PairingLink).then(|| secret(VALUE)).flatten();
                let Outcome::Unchanged(error) = plan.outcome(value) else {
                    panic!("{kind:?} {early}");
                };
                error
            }
        };
        assert_eq!(error.code, "invalid_response", "{kind:?} {early}");
        owner.assert_ends();
        assert_eq!(owner.methods(), ["operation.plan"], "{kind:?} {early}");
        assert_eq!(owner.file("received"), b"");
    }
}

/// Whoever finds the violation ends the exchange, so no execution fits in between.
#[test]
fn a_rejected_event_leaves_no_moment_for_an_execution() {
    let owner = StreamOwner::new(Kind::Credential, &[]);
    let rejected: [fn(&Exchange) -> bool; 3] = [
        |exchange| exchange.ready(),
        |exchange| exchange.link(1),
        |exchange| exchange.answered(),
    ];
    for reject in rejected {
        let (mut child, exchange) = owner.exchange();
        assert!(exchange.answered(), "the plan");
        assert!(!reject(&exchange));
        let later = Instant::now() + Duration::from_secs(60);
        assert!(!exchange.execute(later, true, 64));
        assert_eq!(exchange.ended(), Some(End::Broken));
        child.wait().unwrap();
    }
}

/// The pipe is full, and its reader neither reads nor ends.
#[test]
fn a_write_to_an_owner_that_does_not_read_returns_in_time() {
    let kind = Kind::Credential;
    let bytes = vec![b'v'; MAX_BYTES];
    for cancels in [false, true] {
        // The write alone, while the process stays alive.
        let mut command = StreamOwner::new(kind, &[]).command();
        let program = command.get_program().to_owned();
        command = Command::new(program);
        command.args(["-I", "-c", "import time; time.sleep(60)"]);
        let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
        let exchange = Exchange::new(Input::new(child.stdin.take().unwrap()).unwrap());
        let limit = Duration::from_millis(if cancels { 60_000 } else { 500 });
        let started = Instant::now();
        thread::scope(|scope| {
            let progress = scope.spawn(|| exchange.send(&bytes, limit));
            if cancels {
                thread::sleep(Duration::from_millis(500));
                exchange.end(End::Cancelled);
            }
            assert_eq!(progress.join().unwrap(), Progress::Part);
        });
        assert!(started.elapsed() < Duration::from_secs(5));
        let cause = if cancels {
            End::Cancelled
        } else {
            End::TimedOut
        };
        assert_eq!(exchange.ended(), Some(cause));
        assert!(child.try_wait().unwrap().is_none(), "the process ended");
        child.kill().unwrap();
        child.wait().unwrap();

        // The whole stream, which also ends the process.
        let owner = StreamOwner::new(kind, &["ready", "pause"])
            .with("terms", json!({"input":{"maxBytes":MAX_BYTES}}))
            .limited(|limits| {
                limits.bytes = limit;
                limits.grace.operation = Duration::from_secs(1);
            });
        let cancel = Cancel::default();
        let plan = owner.plan_with(kind, &cancel, Ok(())).unwrap();
        let started = Instant::now();
        thread::scope(|scope| {
            let outcome = scope.spawn(|| plan.outcome(Some(Secret::new(bytes.clone()))));
            if cancels {
                owner.wait_for("paused");
                thread::sleep(Duration::from_millis(300));
                cancel.cancel();
            }
            let expected = if cancels {
                "unknown cancelled"
            } else {
                "unknown rpc_timeout"
            };
            assert_eq!(told(&outcome.join().unwrap()), expected);
        });
        assert!(started.elapsed() < Duration::from_secs(10));
        owner.assert_ends();
    }
}

/// The owner asks for the bytes, stops reading when the pipe is full and reads on after the
/// client has ended the stream.
#[test]
fn no_byte_is_handed_over_after_a_cancel_a_limit_or_a_shutdown() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Ending {
        Cancel,
        Limit,
        Shutdown,
    }
    let kind = Kind::Credential;
    for (ending, expected) in [
        (Ending::Cancel, "unknown cancelled"),
        (Ending::Limit, "unknown rpc_timeout"),
        (Ending::Shutdown, "unknown disconnected"),
    ] {
        let owner = StreamOwner::new(kind, &["ready", "pause", "end", "exit"])
            .with("terms", json!({"input":{"maxBytes":MAX_BYTES}}))
            .limited(|limits| {
                if ending == Ending::Limit {
                    limits.bytes = Duration::from_millis(400);
                }
            });
        let cancel = Cancel::default();
        let plan = owner.plan_with(kind, &cancel, Ok(())).unwrap();
        thread::scope(|scope| {
            let outcome = scope.spawn(|| plan.outcome(Some(Secret::new(vec![b'v'; MAX_BYTES]))));
            owner.wait_for("paused");
            // Time to fill the pipe, and for the limit to pass.
            thread::sleep(Duration::from_millis(300));
            match ending {
                Ending::Cancel => cancel.cancel(),
                Ending::Limit => thread::sleep(Duration::from_millis(500)),
                Ending::Shutdown => {
                    scope.spawn(|| owner.processes.shutdown());
                    thread::sleep(Duration::from_millis(200));
                }
            }
            fs::write(owner.root().join("go"), "").unwrap();
            assert_eq!(told(&outcome.join().unwrap()), expected, "{ending:?}");
        });
        owner.assert_ends();
        let taken = owner.file("rest").len();
        assert!(taken > 0, "{ending:?}: the write was not in progress");
        assert!(taken <= MAX_BYTES / 4, "{ending:?}: {taken} bytes came");
    }
}

#[test]
fn an_owner_that_answers_without_the_rest_of_the_bytes_is_heard_at_once() {
    let kind = Kind::Credential;
    let owner = StreamOwner::new(kind, &["ready", "error:invalid_params", "hang"])
        .with("terms", json!({"input":{"maxBytes":MAX_BYTES}}));
    let plan = owner.plan(kind);
    let started = Instant::now();
    let outcome = plan.outcome(Some(Secret::new(vec![b'v'; MAX_BYTES])));
    assert!(
        told(&outcome).starts_with("unchanged "),
        "{}",
        told(&outcome)
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    owner.assert_ends();
}

#[test]
fn a_cancel_serves_one_plan_and_that_plan_never_executes_after_it() {
    let kind = Kind::Credential;
    let owner = StreamOwner::new(kind, &["ready", "take", "ok"]);
    let other = StreamOwner::new(kind, &["ready", "take", "ok"]);
    let cancel = Cancel::default();
    let plan = owner.plan_with(kind, &cancel, Ok(())).unwrap();
    let refused = other.plan_with(kind, &cancel, Ok(()));
    assert_eq!(refused.err().unwrap().code, "cancel_already_used");
    assert!(other.file("child.pid").is_empty(), "no process was started");
    cancel.cancel();
    assert_eq!(told(&plan.outcome(secret(VALUE))), "unchanged cancelled");
    owner.assert_ends();
    assert_eq!(owner.methods(), ["operation.plan"]);
    let refused = other.plan_with(kind, &cancel, Ok(()));
    assert_eq!(refused.err().unwrap().code, "cancelled");
}

#[test]
fn a_plan_that_expires_during_its_last_check_is_not_executed() {
    let kind = Kind::Credential;
    let owner = StreamOwner::new(kind, &["ready", "take", "ok"]).with("expiresIn", json!(1500));
    let slow: Admit = Box::new(|| {
        thread::sleep(Duration::from_secs(2));
        Ok(())
    });
    let plan = owner.plan_admitted(kind, &Cancel::default(), slow).unwrap();
    assert_eq!(told(&plan.outcome(secret(VALUE))), "unchanged plan_stale");
    owner.assert_ends();
    assert_eq!(owner.methods(), ["operation.plan"]);

    // The admission itself refuses too, whether or not the watch was in time.
    let (mut child, exchange) = owner.exchange();
    assert!(exchange.answered());
    assert!(!exchange.execute(Instant::now(), true, 0));
    assert_eq!(exchange.ended(), Some(End::Expired));
    child.wait().unwrap();
}

#[test]
fn shutdown_counts_a_running_stream_and_gives_it_time_to_answer() {
    let owner = StreamOwner::new(
        Kind::RootPassword,
        &["ready", "take", "end", "error:cancelled"],
    );
    let plan = owner.plan(Kind::RootPassword);
    assert!(!owner.processes.executing(), "a review is no operation");
    thread::scope(|scope| {
        let outcome = scope.spawn(|| plan.outcome(secret(VALUE)));
        owner.wait_for("received");
        assert!(owner.processes.executing());
        owner.processes.shutdown();
        assert!(!owner.processes.executing());
        assert_eq!(told(&outcome.join().unwrap()), "unknown cancelled");
    });
    owner.assert_ends();
    let refused = owner.plan_with(Kind::RootPassword, &Cancel::default(), Ok(()));
    assert!(refused.is_err(), "a stopped client starts no stream");
}

#[test]
fn a_follow_up_that_asks_for_a_new_session_is_reported() {
    let owner = StreamOwner::new(Kind::RootPassword, &["ok"]).with(
        "followUps",
        json!([{"code":"reconnect-required","text":"another release is active"}]),
    );
    assert_eq!(told(&owner.plan(Kind::RootPassword).outcome(None)), "done");
    assert_eq!(*owner.finished.lock().unwrap(), [vec![FollowUp::Reconnect]]);

    let owner = StreamOwner::new(Kind::RootPassword, &["ok:failed"]).with(
        "followUps",
        json!([{"code":"reconnect-required","text":"another release is active"}]),
    );
    let outcome = told(&owner.plan(Kind::RootPassword).outcome(None));
    assert!(outcome.starts_with("unknown"), "{outcome}");
    assert_eq!(*owner.finished.lock().unwrap(), [vec![]]);
}

/// The released engine that offers the streams, in a home of its own. Neither operation needs
/// a yard, root or a real credential.
#[cfg(target_os = "linux")]
#[test]
fn a_released_engine_speaks_the_same_order() {
    let engines = std::env::var("VERANDA_TEST_ENGINES").expect(
        "VERANDA_TEST_ENGINES lists VERSION=PATH engines; run python3 dev/check-veranda.py",
    );
    let mut streams = 0;
    for engine in engines.split(',').filter_map(|pair| pair.split_once('=')) {
        let fixture = OwnerFixture::new();
        let root: PathBuf = fixture.store_root().parent().unwrap().into();
        fs::create_dir(root.join("home")).unwrap();
        let command = |mode: &str| {
            let mut command = Command::new(engine.1);
            command
                .args(["rpc", mode])
                .env("HOME", root.join("home"))
                .env("SUBYARD_OPERATOR_HOME", root.join("home"))
                .env("SUBYARD_CONFIG_HOME", root.join("config"))
                .env("SUBYARD_HOME", root.join("data"))
                .env("SUBYARD_NO_AUDIT", "1")
                .env_remove("SUBYARD_REPOSITORY_ROOT")
                .env_remove("YARD_ENGINE_PATH");
            command
        };
        let session = RpcClient::open(command("--stdio"), "0.1.0-dev", Arc::new(|_| {})).unwrap();
        let offered = session.require(Kind::RootPassword.function());
        session.close();
        if let Err(error) = offered {
            assert_eq!(error.code, "capability_missing", "{}", engine.0);
            continue;
        }
        streams += 1;
        let processes = Processes::default();
        let plan = |kind: Kind, name: &str, arguments: Value| {
            Opening {
                command: command(kind.mode().flag()),
                kind,
                parameters: json!({"command":name,"arguments":arguments,"exact":true,"stepSchema":1}),
                operation_id: OPERATION.into(),
                processes: &processes,
                diagnostics: None,
                limits: LIMITS,
                admit: Box::new(|| Ok(())),
                finished: Box::new(|_, _| unheard()),
            }
            .plan(&Cancel::default(), |raw, ended| {
                crate::client::review_plan(raw, OPERATION, name, ended)
            })
        };
        let setting = json!([
            "set",
            "ENVIRONMENT_PROFILES",
            "",
            "--scope",
            "yard",
            "--local"
        ]);
        let saved = root.join("config/yards/default/config.env");
        let unused = plan(Kind::RootPassword, "config", setting.clone()).unwrap();
        assert_eq!(
            (unused.max_input(), unused.password()),
            (None, Password::NotNeeded)
        );
        drop(unused);
        assert!(!saved.exists(), "{}: a plan changes nothing", engine.0);
        let outcome = plan(Kind::RootPassword, "config", setting)
            .unwrap()
            .outcome(None);
        assert_eq!(told(&outcome), "done", "{}", engine.0);
        assert!(saved.exists(), "{}", engine.0);
        // This home has no credential ledger, and a session form is not admitted.
        let refused = plan(Kind::Credential, "keys", json!(["add", "invented"]));
        assert_eq!(refused.err().unwrap().code, "plan_failed");
        let refused = plan(Kind::Credential, "keys", json!(["list"]));
        assert_eq!(refused.err().unwrap().code, "protected_operation");
    }
    assert!(streams > 0, "no locked engine offers a protected stream");
}
