//! Every program is a stub and every directory is invented. All secrets are invented.
use super::checks::{self, Answer, HerdrFacts, Id, OrcaFacts, Repair};
use super::herdr::{Connected, Failed, Herdr, Machine, MachineState};
use super::keys::{self, Access, Agent, ComputerKey, Holder, Keys, Listed};
use super::orca::{self, Orca, Paired, Reach};
use super::route::{Login, Route, Routes, Server};
use super::*;
use crate::protected::protected_tests::{copies_in_memory, StreamOwner};
use crate::protected::Kind;
use crate::protocol::YardKind;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFNjq/M43XXNjEd85hzUhKYHHWFifIjMPICWzp++Ciy4";
const PRINT: &str = "SHA256:TxZK+ksH4eweEfOgYqfGycNVLmMqGVADtutL+em5rYg";
const OTHER: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f";
const HOST_KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEB";

struct Place(PathBuf);
impl Place {
    fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let root = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "veranda-connect-test-{:016x}",
                u64::from_ne_bytes(random)
            ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        Self(root)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap_or_default()
    }
    fn program(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        // Another process writes it: a child that a parallel test forks could hold a file that is
        // open for writing here, and then it cannot be run.
        let write = r#"printf '%s' "$1" > "$2" && chmod 700 "$2""#;
        let status = Command::new("sh")
            .args(["-c", write, "sh", text])
            .arg(&path)
            .status();
        assert!(status.unwrap().success());
        path
    }
    fn routes(&self) -> Routes {
        Routes::new(self.path("apps"))
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn key(holder: Holder) -> ComputerKey {
    ComputerKey {
        public: KEY.into(),
        fingerprint: PRINT.into(),
        in_agent: holder == Holder::Agent,
        holder,
    }
}
fn endpoint(port: u16) -> Endpoint {
    Endpoint {
        user: "dev".into(),
        port,
        host_key: HOST_KEY.into(),
        fingerprint: PRINT.into(),
    }
}
/// The yard `name` of a host that has the yards `present`.
fn yard(name: &str, id: &str, present: &[&str]) -> YardRef {
    let yard = |id: &str, name: &str| LocalYard {
        id: Some(id.into()),
        name: name.into(),
        kind: YardKind::Container,
        role: None,
        state: "running".into(),
        projects: vec![],
        readiness: None,
    };
    let host = LocalOwnerHost {
        id: "example-owner".into(),
        yards: present.iter().map(|id| yard(id, "any")).collect(),
    };
    YardRef::new(&host, &yard(id, name))
}
fn route(place: &Place) -> Route {
    let own = yard("work", "one", &["one"]);
    let key = key(Holder::Agent);
    place
        .routes()
        .put(&own, &endpoint(2222), &key, None)
        .unwrap()
}
fn accepted(core: &str) -> Login {
    Login::Accepted {
        core: Some(core.into()),
    }
}

#[test]
fn the_offered_key_is_an_accepted_one_and_no_private_key_is_read() {
    let place = Place::new();
    let listing = |text: &str, code: i32| {
        let mut command = Command::new("sh");
        command.args(["-c", &format!("printf '%s' '{text}'; exit {code}")]);
        command
    };
    // Nobody can read this file, so a key found beside it proves that its content was not needed.
    let private = place.write("ssh/id_ed25519", "INVENTED PRIVATE KEY");
    fs::set_permissions(&private, fs::Permissions::from_mode(0o000)).unwrap();
    place.write("ssh/id_ed25519.pub", &format!("{OTHER} someone@private\n"));
    // Without a private half it is no key of this computer.
    place.write("ssh/id_rsa.pub", &format!("{KEY} x\n"));
    let agent = format!("ssh-dss AAAA old\nno key\n{KEY} comment\n");
    let own = place.path("apps");
    let ssh = place.path("ssh");
    let found = Keys::from(&own, Some(&ssh), listing(&agent, 0));
    assert_eq!(found.agent, Agent::Ready);
    let holders: Vec<_> = found
        .keys
        .iter()
        .map(|key| (key.public.as_str(), &key.holder, key.in_agent))
        .collect();
    let file = Holder::File(private.clone());
    assert_eq!(
        holders,
        [(KEY, &Holder::Agent, true), (OTHER, &file, false)]
    );
    assert_eq!(found.offered(None).unwrap().public, KEY);
    let mut listed = Listed {
        computers: vec![(found.keys[1].fingerprint.clone(), "active".into())],
        complete: true,
    };
    assert_eq!(found.offered(Some(&listed)).unwrap().public, OTHER);
    listed.computers[0].1 = "stale".into();
    assert_eq!(found.offered(Some(&listed)).unwrap().public, KEY);
    // In both places it is one key, which works without the agent too.
    let both = Keys::from(&own, Some(&ssh), listing(OTHER, 0));
    assert_eq!(both.keys.len(), 1);
    assert_eq!((&both.keys[0].holder, both.keys[0].in_agent), (&file, true));
    for (code, agent) in [(1, Agent::Empty), (2, Agent::Unavailable)] {
        assert_eq!(Keys::from(&own, None, listing("", code)).agent, agent);
    }
}

#[test]
fn a_key_is_made_once_and_only_in_the_directory_of_veranda() {
    let place = Place::new();
    let own = place.path("apps");
    let none = || Command::new("false");
    assert!(Keys::from(&own, None, none()).keys.is_empty());
    assert!(!own.exists(), "looking creates nothing");
    let made = keys::create(&own).unwrap();
    assert_eq!(made.holder, Holder::File(own.join("id_ed25519")));
    let mode = |name: &str| fs::metadata(own.join(name)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode("id_ed25519"), 0o600);
    assert_eq!(keys::create(&own).unwrap(), made);
    assert_eq!(Keys::from(&own, None, none()).keys, [made]);
}

#[test]
fn the_state_of_a_key_is_unknown_unless_the_list_can_tell() {
    let listed = |status: &str, complete| Listed {
        computers: vec![(PRINT.into(), status.into())],
        complete,
    };
    for (status, expected) in [
        ("active", Access::Active),
        ("stale", Access::Stale),
        ("changed", Access::Changed),
        ("later", Access::Unknown),
    ] {
        assert_eq!(listed(status, true).access(PRINT), expected);
    }
    assert_eq!(listed("active", true).access("other"), Access::NotListed);
    assert_eq!(listed("active", false).access("other"), Access::Unknown);
    assert_eq!(Listed::default().access(PRINT), Access::Unknown);
}

#[test]
fn a_pasted_key_and_a_label_fit_what_the_plan_takes() {
    assert_eq!(
        keys::pasted(&format!("\n {KEY} me@phone \n")).unwrap(),
        (KEY.to_owned(), PRINT.to_owned())
    );
    for bad in [
        "",
        "ssh-ed25519",
        &format!("command=\"x\" {KEY}"),
        &format!("{KEY}\n{OTHER}"),
    ] {
        assert_eq!(keys::pasted(bad).unwrap_err().code, "public_key_invalid");
    }
    assert_eq!(keys::label("my laptop.local"), "my-laptop.local");
    assert_eq!(keys::label(&"é".repeat(80)), "computer");
    assert_eq!(keys::label(&"a".repeat(80)).len(), 64);
}

#[test]
fn a_yard_has_one_private_entry_that_ssh_resolves_with_its_pinned_key() {
    let place = Place::new();
    let routes = place.routes();
    let one = yard("work", "one", &["one", "two"]);
    let two = yard("other", "two", &["one", "two"]);
    let proxy = Some("'ssh' '-W' '127.0.0.1:2222' '--' 'server'".to_owned());
    let agent = key(Holder::Agent);
    let first = routes
        .put(&one, &endpoint(2222), &agent, proxy.clone())
        .unwrap();
    let file = key(Holder::File(place.path("ssh/id_ed25519")));
    routes.put(&two, &endpoint(2223), &file, None).unwrap();
    // The same yard under a new name and port keeps what Herdr has saved.
    let renamed = yard("renamed", "one", &["one", "two"]);
    let again = routes
        .put(&renamed, &endpoint(2299), &agent, proxy)
        .unwrap();
    assert_eq!(again.via(), first.via());
    let config = place.read("apps/ssh_config");
    assert_eq!(config.matches("Match originalhost ").count(), 2);
    assert!(!config
        .lines()
        .any(|line| line.trim_start().starts_with("Host ")));
    for name in ["ssh_config", "known_hosts", "yards.json"] {
        let mode = fs::metadata(place.path("apps").join(name)).unwrap().mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
    // The program itself says what it makes of the file.
    let words: Vec<_> = again.via().split(' ').collect();
    let resolved = Command::new(words[0])
        .args(&words[1..words.len() - 1])
        .args(["-G", words[4]])
        .env("HOME", place.path("home"))
        .output()
        .unwrap();
    let resolved = String::from_utf8(resolved.stdout).unwrap();
    let alias = words[4];
    let apps = place.path("apps");
    for line in [
        "hostname 127.0.0.1".into(),
        "port 2299".into(),
        "user dev".into(),
        "stricthostkeychecking true".into(),
        "identitiesonly yes".into(),
        "batchmode yes".into(),
        "forwardagent no".into(),
        "globalknownhostsfile none".into(),
        format!("hostkeyalias {alias}-key"),
        format!("identityfile {}/{alias}.pub", apps.display()),
        format!("userknownhostsfile {}/known_hosts", apps.display()),
        "proxycommand 'ssh' '-W' '127.0.0.1:2222' '--' 'server'".into(),
    ] {
        assert!(resolved.lines().any(|found| found == line), "{line}");
    }
    let known = place.read("apps/known_hosts");
    assert!(known.contains(&format!("{alias}-key {HOST_KEY}\n")));
    assert_eq!(place.read(&format!("apps/{alias}.pub")), format!("{KEY}\n"));
    routes.forget_route(&renamed).unwrap();
    assert!(!place.path(&format!("apps/{alias}.pub")).exists());
    assert!(!place.read("apps/ssh_config").contains(alias));
    assert_eq!(routes.route(&renamed).unwrap(), None);
    assert!(routes.route(&two).unwrap().is_some());
}

use std::os::unix::fs::MetadataExt;

#[test]
fn only_a_yard_that_is_gone_is_an_earlier_one() {
    let place = Place::new();
    let routes = place.routes();
    let key = key(Holder::Agent);
    let old = yard("work", "one", &["one"]);
    let old_way = routes.put(&old, &endpoint(2222), &key, None).unwrap();
    let server = Server {
        id: "e1".into(),
        name: "work".into(),
    };
    routes.set_orca(&old, Some(server.clone())).unwrap();
    // The first yard was renamed, and another one has its name now.
    let beside = yard("work", "two", &["one", "two"]);
    let way = routes.put(&beside, &endpoint(2223), &key, None).unwrap();
    assert!(!way.is_earlier(old_way.via()));
    assert_eq!(routes.earlier_orca(&beside).unwrap(), []);
    // The first yard was deleted.
    let instead = yard("work", "two", &["two"]);
    let way = routes.route(&instead).unwrap().unwrap();
    assert!(way.is_earlier(old_way.via()) && !way.is_earlier(way.via()));
    assert_eq!(routes.earlier_orca(&instead).unwrap(), [server]);
    routes.forget_earlier(&instead).unwrap();
    assert_eq!(routes.earlier_orca(&instead).unwrap(), []);
    assert!(routes.route(&instead).unwrap().is_some());
}

#[test]
fn a_path_that_needs_quotes_and_a_damaged_list_change_nothing() {
    let place = Place::new();
    let own = yard("work", "one", &["one"]);
    let agent = key(Holder::Agent);
    let spaced = Routes::new(place.path("with space"));
    let error = spaced.put(&own, &endpoint(2222), &agent, None).unwrap_err();
    assert_eq!(error.code, "app_path_unsupported");
    assert!(!place.path("with space").exists());
    let route = route(&place);
    let config = place.read("apps/ssh_config");
    fs::write(place.path("apps/yards.json"), "{\"schemaVersion\":2}").unwrap();
    let routes = place.routes();
    for error in [
        routes.put(&own, &endpoint(1), &agent, None).unwrap_err(),
        routes.forget_route(&own).unwrap_err(),
    ] {
        assert_eq!(error.code, "app_entries_invalid");
    }
    assert_eq!(place.read("apps/ssh_config"), config);
    assert!(config.contains(route.via().rsplit(' ').next().unwrap()));
}

#[test]
fn a_login_tells_the_yard_from_the_server_before_it() {
    let place = Place::new();
    let route = route(&place);
    let host = format!("{}-key", route.via().rsplit(' ').next().unwrap());
    let answer = |out: &str, err: &str, code: i32| {
        let ssh = format!("#!/bin/sh\nprintf '%s' '{out}'\nprintf '%s' '{err}' >&2\nexit {code}\n");
        let ssh = place.program("ssh-stub", &ssh);
        route.login_by(Command::new(ssh), Duration::from_secs(5))
    };
    assert_eq!(answer(r#"{"core":{"id":"abc1"}}"#, "", 0), accepted("abc1"));
    let nameless = Login::Accepted { core: None };
    assert_eq!(answer("not json", "", 0), nameless);
    assert_eq!(answer("", "", 1), nameless);
    assert_eq!(answer("", "sh: not found", 127), Login::NoHerdr);
    let denied = "dev@127.0.0.1: Permission denied (publickey).";
    let ends = "Connection closed by UNKNOWN port 65535";
    for (text, expected) in [
        (denied.to_owned(), Login::KeyRefused),
        // The same words about the server.
        (format!("{denied}\n{ends}"), Login::ServerRefused),
        (
            format!("channel 0: open failed: connect failed: Connection refused\n{ends}"),
            Login::Unreachable,
        ),
        (
            "ssh: connect to host 127.0.0.1 port 2222: Connection refused".into(),
            Login::Unreachable,
        ),
        (
            format!("Host key for {host} has changed and you have requested strict checking.\nHost key verification failed."),
            Login::OtherHostKey,
        ),
        (
            format!("No ED25519 host key is known for {host} and you have requested strict checking."),
            Login::OtherHostKey,
        ),
        ("something new".into(), Login::Unknown),
    ] {
        assert_eq!(answer("", &text, 255), expected, "{text}");
    }
    let slow = place.program("ssh-slow", "#!/bin/sh\nexec sleep 20\n");
    let started = Instant::now();
    let login = route.login_by(Command::new(slow), Duration::from_millis(50));
    assert_eq!(login, Login::Unknown);
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// Keeps its machines in a file beside it and notes every call. `mode` changes one behavior.
const HC: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys, time
root = os.path.dirname(os.path.abspath(__file__))
def load(name, default):
    try: return json.load(open(os.path.join(root, name)))
    except FileNotFoundError: return default
machines, mode = load('machines', []), load('mode', '')
arguments = sys.argv[1:]
with open(os.path.join(root, 'calls'), 'a') as calls: calls.write(' '.join(arguments[:2]) + '\n')
def save():
    json.dump(machines, open(os.path.join(root, 'machines'), 'w'))
def fail(kind, code=1):
    print(json.dumps({'error': {'kind': kind, 'message': 'PRIVATE text', 'hint': 'PRIVATE'}})); sys.exit(code)
assert arguments[-1] == '--json' and arguments[0] == 'machine'
if arguments[1] == 'ls':
    if mode == 'core':
        # Like the Herdr that a query starts: it outlives the command and holds its output.
        core = subprocess.Popen(['sleep', '30'])
        open(os.path.join(root, 'core'), 'w').write(str(core.pid))
    if mode == 'stopped': fail('unavailable', 5)
    print(json.dumps({'machines': machines}))
elif arguments[1] == 'rm':
    machines[:] = [machine for machine in machines if machine['name'] != arguments[2]]
    save(); print(json.dumps({'removed': arguments[2]}))
else:
    name, via = arguments[arguments.index('--name') + 1], arguments[arguments.index('--via') + 1]
    if mode in ('hang', 'hang-added'):
        if mode == 'hang-added':
            machines.append({'name': name, 'id': 'new', 'target': via, 'state': 'connecting'}); save()
        time.sleep(30)
    if mode and mode != 'core': fail(mode)
    machines.append({'name': name, 'id': 'new', 'target': via, 'state': 'connecting'}); save()
    print(json.dumps(machines[-1]))
"#;

struct Stub {
    place: Place,
    route: Route,
    herdr: Herdr,
}
impl Stub {
    fn new(machines: Value, mode: &str) -> Self {
        let place = Place::new();
        let route = route(&place);
        let herdr = Herdr::at(place.program("hc", HC));
        let machines = machines.to_string().replace("OWN", route.via());
        place.write("machines", &machines);
        place.write("mode", &json!(mode).to_string());
        Self {
            place,
            route,
            herdr,
        }
    }
    fn connect(&self) -> Connected {
        self.herdr.connect_as(&self.route, "work", accepted("new"))
    }
    fn calls(&self) -> Vec<String> {
        self.place.read("calls").lines().map(Into::into).collect()
    }
}
fn machine(name: &str, id: &str, target: &str) -> Value {
    json!({"name":name,"id":id,"target":target,"state":"connected","why":null})
}

#[test]
fn a_yard_is_added_to_herdr_once_and_nothing_else_changes() {
    let stub = Stub::new(json!([machine("mine", "x", "box")]), "");
    let added = Connected::Added {
        name: "work".into(),
    };
    assert_eq!(stub.connect(), added);
    let already = Connected::Already {
        name: "work".into(),
    };
    assert_eq!(stub.connect(), already);
    let machines = stub.herdr.machines().unwrap();
    assert_eq!(machines.len(), 2);
    assert_eq!(machines[1].target, stub.route.via());
    assert_eq!(machines[1].state, MachineState::Connecting);
}

#[test]
fn herdr_is_left_alone_when_the_yard_or_its_name_is_there_already() {
    let old = |target: &str| Machine {
        name: "work".into(),
        id: "old".into(),
        target: target.into(),
        state: MachineState::Connected,
    };
    let own = Stub::new(json!([machine("work", "old", "OWN")]), "");
    let earlier = Connected::Earlier(old(own.route.via()));
    let elsewhere = Connected::Already {
        name: "elsewhere".into(),
    };
    for (stub, expected) in [
        (own, earlier),
        (
            Stub::new(json!([machine("elsewhere", "new", "box")]), ""),
            elsewhere,
        ),
        (
            Stub::new(json!([machine("work", "x", "box")]), ""),
            Connected::NameTaken,
        ),
        (Stub::new(json!([]), "name_taken"), Connected::NameTaken),
        (
            Stub::new(json!([]), "already_added"),
            Connected::Failed(Failed::Unclear),
        ),
        (
            Stub::new(json!([]), "needs_login"),
            Connected::Failed(Failed::NeedsLogin),
        ),
        (
            Stub::new(json!([]), "hc_missing"),
            Connected::Failed(Failed::NotInYard),
        ),
        (
            Stub::new(json!([]), "stopped"),
            Connected::Failed(Failed::NotRunning),
        ),
    ] {
        let before = stub.place.read("machines");
        assert_eq!(stub.connect(), expected);
        assert_eq!(stub.place.read("machines"), before, "{expected:?}");
        assert!(!stub.calls().contains(&"machine rm".into()));
    }
    let stub = Stub::new(json!([]), "");
    for name in ["", "Work", "a b", "-a", &"a".repeat(33)] {
        let answer = stub.herdr.connect_as(&stub.route, name, accepted("new"));
        assert_eq!(answer, Connected::NameInvalid);
    }
    let refused = stub
        .herdr
        .connect_as(&stub.route, "work", Login::KeyRefused);
    assert_eq!(refused, Connected::NoLogin(Login::KeyRefused));
    assert!(stub.calls().is_empty());
    let missing = Herdr::at(stub.place.path("absent"));
    assert_eq!(missing.machines(), Err(Failed::NotInstalled));
}

#[test]
fn after_a_call_without_an_answer_the_list_decides() {
    let stub = Stub::new(json!([]), "hang");
    assert_eq!(stub.connect(), Connected::Failed(Failed::TimedOut));
    let stub = Stub::new(json!([]), "hang-added");
    let added = Connected::Added {
        name: "work".into(),
    };
    assert_eq!(stub.connect(), added);
}

#[test]
fn a_herdr_that_a_query_started_is_neither_awaited_nor_ended() {
    let stub = Stub::new(json!([]), "core");
    let started = Instant::now();
    assert_eq!(stub.herdr.machines(), Ok(vec![]));
    assert!(started.elapsed() < Duration::from_secs(10));
    let core: i32 = stub.place.read("core").parse().unwrap();
    assert_eq!(unsafe { libc::kill(core, 0) }, 0, "the core was ended");
    unsafe { libc::kill(core, libc::SIGKILL) };
}

#[test]
fn a_machine_is_removed_only_while_it_is_the_one_that_was_shown() {
    let stub = Stub::new(json!([machine("work", "old", "OWN")]), "");
    let mut shown = stub.herdr.machines().unwrap().remove(0);
    shown.id = "another".into();
    assert_eq!(stub.herdr.remove(&shown), Ok(()));
    assert_eq!(stub.herdr.machines().unwrap().len(), 1);
    shown.id = "old".into();
    assert_eq!(stub.herdr.remove(&shown), Ok(()));
    assert_eq!(stub.herdr.machines().unwrap(), []);
}

/// Keeps its servers in a file beside it. It notes the link only as "seen".
const ORCA: &str = r#"#!/usr/bin/env python3
import json, os, sys, time
root = os.path.dirname(os.path.abspath(__file__))
def load(name, default):
    try: return json.load(open(os.path.join(root, name)))
    except FileNotFoundError: return default
servers, mode = load('servers', []), load('mode', '')
arguments = sys.argv[1:]
def answer(ok, **value):
    print(json.dumps(dict(ok=ok, id='local', **value))); sys.exit(0 if ok else 1)
assert arguments[-1] == '--json'
if arguments[0] == 'status':
    assert arguments[1:3] == ['--environment', servers[-1]['name']]
    if mode: answer(False, error={'code': mode, 'message': 'PRIVATE'})
    answer(True, result={'runtime': {'reachable': True, 'connectionState': 'connected'}})
if arguments[1] == 'list': answer(True, result={'environments': servers})
if arguments[1] == 'rm':
    servers = [server for server in servers if server['name'] != arguments[3]]
    json.dump(servers, open(os.path.join(root, 'servers'), 'w'))
    answer(True, result={'removed': {}})
name, link = arguments[3], arguments[5]
assert arguments[:3] == ['environment', 'add', '--name'] and arguments[4] == '--pairing-code'
with open(os.path.join(root, 'added'), 'a') as added: added.write(f'{len(link)} {sys.stdin.read()!r}\n')
if mode == 'hang': time.sleep(30)
if mode == 'refuse':
    print(link, file=sys.stderr); answer(False, error={'code': 'bad', 'message': link})
if mode == 'renew': answer(True, result={'environment': servers[0], 'updatedExisting': True, 'link': link})
servers.append({'id': 'e%d' % (len(servers) + 1), 'name': name, 'createdAt': 1})
json.dump(servers, open(os.path.join(root, 'servers'), 'w'))
answer(True, result={'environment': servers[-1], 'link': link})
"#;

/// A link of printable characters, given as what `StreamOwner` unmasks.
fn masked_link() -> [u8; 32] {
    let mut masked = [0; 32];
    getrandom::fill(&mut masked).unwrap();
    masked.map(|byte| (b'a' + byte % 26) ^ 0xa5)
}
fn pair(place: &Place, owner: &StreamOwner, name: &str) -> Paired {
    let plan = orca::Plan {
        plan: owner.plan(Kind::PairingLink),
        yard: yard("work", "one", &["one"]),
        routes: place.routes(),
    };
    plan.confirm(&Orca::at(place.path("orca-ide")), name)
}

#[test]
fn a_link_goes_from_the_yard_to_orca_and_leaves_no_copy() {
    for (mode, servers) in [
        ("", json!([])),
        ("remote_runtime_unavailable", json!([])),
        ("refuse", json!([])),
        ("hang", json!([])),
        // Orca keeps the name of a server that it has already.
        ("renew", json!([{"id":"e7","name":"mine"}])),
    ] {
        let place = Place::new();
        place.program("orca-ide", ORCA);
        place.write("mode", &json!(mode).to_string());
        place.write("servers", &servers.to_string());
        let masked = masked_link();
        let owner =
            StreamOwner::new(Kind::PairingLink, &["link", "ok"]).with("masked", json!(masked));
        let paired = pair(&place, &owner, "work");
        let left = Instant::now() + Duration::from_secs(5);
        while copies_in_memory(&masked) > 0 {
            assert!(Instant::now() < left, "{mode}: a copy is left");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(place.read("added"), "256 ''\n", "{mode}: given once");
        let own = yard("work", "one", &["one"]);
        let noted = place.routes().orca(&own).unwrap();
        let orca = Orca::at(place.path("orca-ide"));
        let server = |id: &str, name: &str| Server {
            id: id.into(),
            name: name.into(),
        };
        match (mode, paired) {
            ("", Paired::Added(added)) => {
                assert_eq!(added, server("e1", "work"));
                assert_eq!(orca.reach(&added), Reach::Connected);
                assert_eq!(noted, Some(added.clone()));
                assert_eq!(orca.remove(&server("other", "work")), Ok(()));
                assert_eq!(orca.servers().unwrap().len(), 1);
                assert_eq!(orca.remove(&added), Ok(()));
                assert_eq!(orca.servers().unwrap(), []);
            }
            // The call succeeds for a server that does not answer, so only `reach` tells.
            ("remote_runtime_unavailable", Paired::Added(added)) => {
                assert_eq!(orca.reach(&added), Reach::Unreachable);
            }
            ("refuse", Paired::NotAdded(orca::Failed::Unclear)) => assert_eq!(noted, None),
            ("hang", Paired::NotAdded(orca::Failed::TimedOut)) => assert_eq!(noted, None),
            ("renew", Paired::Added(added)) => assert_eq!(added, server("e7", "mine")),
            _ => panic!("{mode}"),
        }
        let link: Vec<u8> = masked.iter().map(|byte| byte ^ 0xa5).collect();
        for file in ["servers", "added", "apps/yards.json"] {
            let bytes = fs::read(place.path(file)).unwrap_or_default();
            assert!(!bytes.windows(32).any(|part| part == link), "{mode} {file}");
        }
    }
}

#[test]
fn no_link_is_issued_if_orca_cannot_take_it() {
    let place = Place::new();
    place.program("orca-ide", ORCA);
    place.write("servers", &json!([{"id":"e7","name":"taken"}]).to_string());
    let code = |paired: Paired| match paired {
        Paired::Unchanged(error) => error.code,
        _ => panic!("something was issued"),
    };
    for (name, expected) in [
        ("taken", "app_name_taken"),
        ("two words", "app_name_invalid"),
    ] {
        let owner = StreamOwner::new(Kind::PairingLink, &["link", "ok"]);
        assert_eq!(code(pair(&place, &owner, name)), expected);
        assert_eq!(owner.frames().len(), 1, "only the plan was sent");
    }
    let empty = Place::new();
    let owner = StreamOwner::new(Kind::PairingLink, &["link", "ok"]);
    assert_eq!(code(pair(&empty, &owner, "work")), "orca_unavailable");
    assert_eq!(owner.frames().len(), 1);
    // The name of the entry of this very yard is no obstacle.
    let own = yard("work", "one", &["one"]);
    let server = Server {
        id: "e7".into(),
        name: "taken".into(),
    };
    place.routes().set_orca(&own, Some(server)).unwrap();
    let owner = StreamOwner::new(Kind::PairingLink, &["link", "error:internal"]);
    assert!(matches!(pair(&place, &owner, "taken"), Paired::Unknown(_)));
    assert!(!place.path("added").exists());
    let pairing = |route: Option<&str>| orca::Pairing {
        command: "orca".into(),
        verb: "pair".into(),
        route: route.map(Into::into),
    };
    assert!(pairing(Some("tailscale")).require().is_ok());
    for route in [None, Some("loopback"), Some("later")] {
        let error = pairing(route).require().unwrap_err();
        assert_eq!(error.code, "pairing_needs_tailscale");
    }
}

fn answers(checks: &[checks::Check]) -> Vec<(Id, Answer)> {
    checks
        .iter()
        .map(|check| (check.id, check.answer))
        .collect()
}

#[test]
fn without_evidence_no_check_passes() {
    use Answer::*;
    let nothing = checks::herdr(&HerdrFacts::default());
    assert_eq!(
        answers(&nothing),
        [
            (Id::KeyAccepted, Failed),
            (Id::AddressReachable, Unknown),
            (Id::YardKnown, Unknown),
            (Id::ProjectsVisible, Unknown),
            (Id::NoOldEntry, Unknown),
        ]
    );
    assert_eq!(nothing[0].repair, Some(Repair::CreateKey));
    let nothing = checks::orca(&OrcaFacts::default());
    assert!(nothing.iter().all(|check| check.answer == Unknown));
    // The list alone proves no login, and a machine without its ID no yard.
    let place = Place::new();
    let route = route(&place);
    let machines = Ok(vec![Machine {
        name: "work".into(),
        id: "new".into(),
        target: route.via().into(),
        state: MachineState::Connected,
    }]);
    let listed = Listed {
        computers: vec![(PRINT.into(), "active".into())],
        complete: true,
    };
    let mut facts = HerdrFacts {
        listed: Some(&listed),
        route: Some(&route),
        machines: Some(&machines),
        projects: Some(true),
        ..Default::default()
    };
    let checks = checks::herdr(&facts);
    assert!(checks.iter().all(|check| check.answer == Unknown));
    let login = accepted("new");
    facts.login = Some(&login);
    let checks = checks::herdr(&facts);
    assert!(checks.iter().all(|check| check.answer == Passed));
    facts.projects = None;
    assert_eq!(checks::herdr(&facts)[3].answer, Unknown);
    facts.projects = Some(false);
    let projects = checks::herdr(&facts).remove(3);
    assert_eq!(projects.repair, Some(Repair::RefreshProjects));
}

#[test]
fn each_cause_of_a_refused_way_has_its_own_repair() {
    let place = Place::new();
    let route = route(&place);
    let machines = Ok(vec![]);
    for (status, login, at, repair) in [
        ("stale", Login::KeyRefused, 0, Some(Repair::Reconcile)),
        ("changed", Login::KeyRefused, 0, Some(Repair::AllowComputer)),
        ("active", Login::KeyRefused, 0, None),
        ("", Login::KeyRefused, 0, Some(Repair::AllowComputer)),
        ("active", Login::Unreachable, 1, Some(Repair::Connect)),
        ("active", Login::OtherHostKey, 1, Some(Repair::Connect)),
        ("active", Login::ServerRefused, 1, Some(Repair::Reconnect)),
        ("active", accepted("new"), 2, Some(Repair::Connect)),
    ] {
        let computers = vec![(PRINT.to_owned(), status.to_owned())];
        let listed = Listed {
            computers: if status.is_empty() { vec![] } else { computers },
            complete: true,
        };
        let checks = checks::herdr(&HerdrFacts {
            listed: Some(&listed),
            route: Some(&route),
            login: Some(&login),
            machines: Some(&machines),
            ..Default::default()
        });
        assert_eq!(checks[at].answer, Answer::Failed, "{status} {login:?}");
        assert_eq!(checks[at].repair, repair, "{status} {login:?}");
        assert!(checks[at].cause.is_some());
    }
}

#[test]
fn an_entry_of_an_earlier_yard_is_named_with_its_removal() {
    let place = Place::new();
    let route = route(&place);
    let old = Machine {
        name: "work".into(),
        id: "old".into(),
        target: route.via().into(),
        state: MachineState::Unreachable,
    };
    let machines = Ok(vec![old.clone()]);
    let login = accepted("new");
    let checks = checks::herdr(&HerdrFacts {
        route: Some(&route),
        login: Some(&login),
        machines: Some(&machines),
        ..Default::default()
    });
    assert_eq!(checks[4].repair, Some(Repair::RemoveMachine(old)));
    let server = |id: &str| Server {
        id: id.into(),
        name: "work".into(),
    };
    let (servers, own, earlier) = (
        Ok(vec![server("e1"), server("e2")]),
        server("e2"),
        [server("e1")],
    );
    let mut facts = OrcaFacts {
        port: Some(true),
        own: Some(&own),
        earlier: &earlier,
        servers: Some(&servers),
        reach: Some(Reach::Connected),
        projects: Some(true),
    };
    let checks = checks::orca(&facts);
    assert_eq!(checks[3].repair, Some(Repair::RemoveServer(server("e1"))));
    assert!(checks[..3]
        .iter()
        .all(|check| check.answer == Answer::Passed));
    // Saved is not connected.
    for (reach, port, answer) in [
        (Reach::Unreachable, Some(true), Answer::Failed),
        (Reach::Refused, Some(true), Answer::Failed),
        (Reach::Unreachable, Some(false), Answer::Unknown),
        (Reach::Unknown, Some(true), Answer::Unknown),
    ] {
        (facts.reach, facts.port) = (Some(reach), port);
        assert_eq!(checks::orca(&facts)[1].answer, answer, "{reach:?}");
    }
}

#[test]
fn a_port_answers_or_not() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_eq!(orca::port_answers("127.0.0.1", port), Some(true));
    drop(listener);
    // A child that a parallel test forks holds the port until it runs its program.
    let deadline = Instant::now() + Duration::from_secs(5);
    while orca::port_answers("127.0.0.1", port) != Some(false) {
        assert!(Instant::now() < deadline, "the closed port answers");
    }
}

#[test]
fn an_endpoint_must_be_the_yard_that_was_asked_for_with_the_key_it_names() {
    let text = include_str!("../../../contract/yard-rpc/v1/fixtures/session-ssh.json");
    let answer = serde_json::from_str::<Value>(text).unwrap()["result"].clone();
    let read = |value: Value, yard: &str| {
        serde_json::from_value::<Prepared>(value)
            .unwrap()
            .accept(yard)
    };
    let endpoint = read(answer.clone(), "default").unwrap();
    assert_eq!((endpoint.user.as_str(), endpoint.port), ("dev", 2222));
    assert!(read(answer.clone(), "another").is_err());
    for (place, value) in [
        ("/kind", json!("vscode")),
        ("/scope", json!("host")),
        ("/ssh/address", json!("192.0.2.1")),
        ("/ssh/port", json!(0)),
        ("/ssh/devUser", json!("dev\nProxyCommand x")),
        ("/ssh/hostKey", json!(KEY)),
        ("/ssh/hostKeyFingerprint", json!(PRINT)),
    ] {
        let mut wrong = answer.clone();
        *wrong.pointer_mut(place).unwrap() = value;
        assert!(read(wrong, "default").is_err(), "{place}");
    }
}

#[test]
fn a_key_that_is_not_listed_can_be_that_of_the_host_itself() {
    let key = key(Holder::Agent);
    let listed = Listed {
        computers: vec![],
        complete: true,
    };
    for (local, login, answer, repair) in [
        (false, None, Answer::Failed, Repair::AllowComputer),
        (true, None, Answer::Unknown, Repair::Connect),
        (
            true,
            Some(&Login::KeyRefused),
            Answer::Failed,
            Repair::AllowComputer,
        ),
    ] {
        let check = checks::herdr(&HerdrFacts {
            key: Some(&key),
            listed: Some(&listed),
            local,
            login,
            ..Default::default()
        })
        .remove(0);
        assert_eq!((check.answer, check.repair), (answer, Some(repair)));
    }
}

/// Nothing of this module names a file of the user's SSH configuration.
#[test]
fn the_paths_of_the_module_stay_in_its_directory() {
    let place = Place::new();
    route(&place);
    let mut found: Vec<_> = fs::read_dir(place.path("apps"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.ends_with(".pub"))
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            "connections.lock",
            "known_hosts",
            "ssh_config",
            "yards.json"
        ]
    );
    assert_eq!(fs::read_dir(&place.0).unwrap().count(), 1);
    assert!(Path::new(route(&place).via().split(' ').nth(2).unwrap()).starts_with(&place.0));
}
