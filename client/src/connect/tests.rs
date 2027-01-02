//! Every program is a stub and every directory is invented. All secrets are invented.
use super::checks::{self, Answer, HerdrFacts, Id, OrcaFacts, Repair};
use super::herdr::{self, Connected, Entry, Failed, Herdr, Linked, MachineState, Owned};
use super::keys::{self, Access, Agent, ComputerKey, Holder, Keys, Listed};
use super::orca::{self, Orca, Paired, Reach, Server};
use super::route::{EarlierServers, Login, Recorded, Route, Routes};
use super::*;
use crate::connections::Through;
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

const HOST_PRINT: &str = "SHA256:RXm/ruZ0eTzRXKwi1AQEDynB0VgHQ2ac9KPSFdf/YnA";
const OTHER_PRINT: &str = "SHA256:ZkAslGjFiUHdGf/WUL8rQvkib4PTvQatUV0OUQSncCA";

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
        fingerprint: HOST_PRINT.into(),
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
        start_state: None,
        waiting_for_addresses: vec![],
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
/// Where the files of the yard `id` are.
fn folder(id: &str) -> String {
    format!("apps/host-example-owner/id-{id}")
}
/// What `ssh` makes of a configuration.
fn resolved(place: &Place, via: &str) -> Vec<String> {
    let words: Vec<_> = via.split(' ').collect();
    let output = Command::new(words[0])
        .args(&words[1..words.len() - 1])
        .args(["-G", words[4]])
        .env("HOME", place.path("home"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    text.lines().map(Into::into).collect()
}
fn names(place: &Place, directory: &str) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(place.path(directory))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
/// Whether a process runs and is no zombie.
fn runs(pid: &str) -> bool {
    fs::read(format!("/proc/{}/cmdline", pid.trim())).is_ok_and(|line| !line.is_empty())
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
    assert_eq!(made.holder, Holder::File(own.join("key/id_ed25519")));
    let mode = |name: &str| fs::metadata(own.join(name)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode("key/id_ed25519"), 0o600);
    assert_eq!(keys::create(&own).unwrap(), made);
    assert_eq!(Keys::from(&own, None, none()).keys, [made]);
    assert_eq!(names(&place, "apps"), ["connections.lock", "key"]);
}

#[test]
fn a_new_key_replaces_nothing_that_is_there() {
    let place = Place::new();
    place
        .routes()
        .put(
            &yard("work", "one", &["one"]),
            &endpoint(1),
            &key(Holder::Agent),
            None,
        )
        .unwrap();
    let own = place.path("apps");
    // A public half without a private one, which leads to a file of the user.
    let precious = place.write("precious", "KEEP");
    fs::create_dir(own.join("key")).unwrap();
    std::os::unix::fs::symlink(&precious, own.join("key/id_ed25519.pub")).unwrap();
    assert_eq!(keys::create(&own).unwrap_err().code, "key_incomplete");
    assert_eq!(place.read("precious"), "KEEP");
    assert_eq!(names(&place, "apps/key"), ["id_ed25519.pub"]);
}

#[test]
fn an_incomplete_key_is_named_and_left_as_it_is() {
    type Damage = fn(&Path);
    fn private_mode(key: &Path, mode: u32) {
        let mode = fs::Permissions::from_mode(mode);
        fs::set_permissions(key.join("id_ed25519"), mode).unwrap()
    }
    let damages: [(&str, Damage); 10] = [
        ("no private half", |key| {
            fs::remove_file(key.join("id_ed25519")).unwrap()
        }),
        ("no public half", |key| {
            fs::remove_file(key.join("id_ed25519.pub")).unwrap()
        }),
        ("no permission to read the private half", |key| {
            private_mode(key, 0o000)
        }),
        ("only a permission to write it", |key| {
            private_mode(key, 0o200)
        }),
        ("a private half that can be run", |key| {
            private_mode(key, 0o700)
        }),
        ("open directory", |key| {
            fs::set_permissions(key, fs::Permissions::from_mode(0o755)).unwrap()
        }),
        ("open private half", |key| private_mode(key, 0o640)),
        ("private half with two names", |key| {
            fs::hard_link(key.join("id_ed25519"), key.join("second")).unwrap()
        }),
        ("another kind of key", |key| {
            // A good one, so only its kind is wrong.
            let other = key.with_file_name("other");
            let made = Command::new("ssh-keygen")
                .args(["-q", "-t", "ecdsa", "-N", "", "-C", "x", "-f"])
                .arg(&other)
                .status();
            assert!(made.unwrap().success());
            fs::copy(other.with_extension("pub"), key.join("id_ed25519.pub")).unwrap();
        }),
        ("directory elsewhere", |key| {
            let moved = key.with_file_name("moved");
            fs::rename(key, &moved).unwrap();
            std::os::unix::fs::symlink(moved, key).unwrap()
        }),
    ];
    for (name, damage) in damages {
        let place = Place::new();
        let own = place.path("apps");
        keys::create(&own).unwrap();
        damage(&own.join("key"));
        let state = || {
            let mut files = names(&place, "apps/key");
            files.push(place.read("apps/key/id_ed25519.pub"));
            files
        };
        let before = state();
        let error = keys::create(&own).unwrap_err();
        assert_eq!(error.code, "key_incomplete", "{name}");
        assert!(error.message.contains(own.join("key").to_str().unwrap()));
        assert_eq!(state(), before, "{name}");
        let offered = Keys::from(&own, None, Command::new("false"));
        assert_eq!(offered.keys, [], "{name}");
    }
    let place = Place::new();
    let own = place.path("apps");
    let made = keys::create(&own).unwrap();
    for mode in [0o600, 0o400] {
        private_mode(&own.join("key"), mode);
        assert_eq!(keys::create(&own).unwrap(), made);
    }
}

#[test]
fn only_a_public_key_in_a_file_of_its_own_is_taken() {
    let place = Place::new();
    let ssh = place.path("ssh");
    let found = || Keys::from(&place.path("apps"), Some(&ssh), Command::new("false")).keys;
    place.write("ssh/id_ed25519", "INVENTED PRIVATE KEY");
    let public = ssh.join("id_ed25519.pub");
    // It would be a good key, but it is somewhere else.
    let elsewhere = place.write("elsewhere", KEY);
    std::os::unix::fs::symlink(elsewhere, &public).unwrap();
    assert_eq!(found(), []);
    fs::remove_file(&public).unwrap();
    // Opening this one must not wait for a writer.
    let made = Command::new("mkfifo").arg(&public).status();
    assert!(made.unwrap().success());
    let (sender, receiver) = std::sync::mpsc::channel();
    let (own, usual) = (place.path("apps"), ssh.clone());
    std::thread::spawn(move || {
        let _ = sender.send(Keys::from(&own, Some(&usual), Command::new("false")).keys);
    });
    let answer = receiver.recv_timeout(Duration::from_secs(10));
    assert_eq!(answer.expect("the search waits"), []);
    fs::remove_file(&public).unwrap();
    // A second name of a file could be that of a private key.
    let elsewhere = place.write("elsewhere", KEY);
    fs::hard_link(elsewhere, &public).unwrap();
    assert_eq!(found(), []);
    fs::remove_file(&public).unwrap();
    // The private half under the wrong name is overwritten in memory, not kept.
    let masked = masked_link();
    let secret: Vec<u8> = masked.iter().map(|byte| byte ^ 0xa5).collect();
    let mut text = b"-----BEGIN OPENSSH PRIVATE KEY-----\n".to_vec();
    text.extend(&secret);
    fs::write(&public, protected_text(text)).unwrap();
    drop(crate::protected::Secret::new(secret));
    assert_eq!(found(), []);
    assert_eq!(copies_in_memory(&masked), 0);
    place.write("ssh/id_ed25519.pub", &format!("{OTHER} x\nanything\n"));
    assert_eq!(found()[0].public, OTHER);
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
fn a_yard_has_a_private_directory_that_ssh_resolves_with_its_pinned_key() {
    let place = Place::new();
    let routes = place.routes();
    let one = yard("work", "one", &["one", "two"]);
    let two = yard("other", "two", &["one", "two"]);
    let through = Some(Through {
        connection: "saved-1".into(),
        destination: "dev@example.test:2200".into(),
        host_key: HOST_KEY.into(),
    });
    let agent = key(Holder::Agent);
    let first = routes
        .put(&one, &endpoint(2222), &agent, through.clone())
        .unwrap();
    let file = key(Holder::File(place.path("ssh/id_ed25519")));
    let second = routes.put(&two, &endpoint(2223), &file, None).unwrap();
    // The same yard under a new name and port keeps what Herdr has saved.
    let renamed = yard("renamed", "one", &["one", "two"]);
    let again = routes
        .put(&renamed, &endpoint(2299), &agent, through)
        .unwrap();
    assert_eq!(again.via(), first.via());
    let config = place.read(&(folder("one") + "/ssh_config"));
    assert_eq!(config.matches("Match originalhost ").count(), 1);
    assert!(!config
        .lines()
        .any(|line| line.trim_start().starts_with("Host ")));
    let files = names(&place, &folder("one"));
    assert_eq!(files.len(), 3);
    for name in &files {
        let mode = fs::metadata(place.path(&folder("one")).join(name)).unwrap();
        assert_eq!(mode.permissions().mode() & 0o777, 0o600, "{name}");
    }
    let alias = again.via().rsplit(' ').next().unwrap();
    let own = place.path(&folder("one"));
    let own = own.display();
    let lines = resolved(&place, again.via());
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
        format!("identityfile {own}/{}", files[0]),
        format!("userknownhostsfile {own}/{}", files[1]),
    ] {
        assert!(lines.contains(&line), "{line}");
    }
    // The way through the server is made from data, with the pin beside this directory.
    let proxy = lines
        .iter()
        .find(|line| line.starts_with("proxycommand "))
        .unwrap();
    let pin = place.path("veranda-stored-saved-1.known_hosts");
    for part in [
        pin.to_str().unwrap(),
        "'-p' '2200'",
        "'-W' '127.0.0.1:2299' '--' 'example.test'",
    ] {
        assert!(proxy.contains(part), "{part} in {proxy}");
    }
    let read = |name: &str| place.read(&format!("{}/{name}", folder("one")));
    assert_eq!(read(&files[0]), format!("{KEY}\n"));
    assert_eq!(read(&files[1]), format!("{alias}-key {HOST_KEY}\n"));
    routes.forget(&again).unwrap();
    assert!(!place.path(&folder("one")).exists());
    assert_eq!(routes.route(&renamed).unwrap(), None);
    assert_eq!(routes.route(&two).unwrap(), Some(second));
}

#[test]
fn an_interrupted_change_leaves_the_old_way_whole() {
    let place = Place::new();
    let routes = place.routes();
    let own = yard("work", "one", &["one"]);
    let route = route(&place);
    let before = resolved(&place, route.via());
    // The change to another key stops while it writes the new files.
    let mut other = key(Holder::Agent);
    (other.public, other.fingerprint) = (OTHER.into(), OTHER_PRINT.into());
    let blocked = place.path(&format!(
        "{}/key-{}.pub",
        folder("one"),
        OTHER_PRINT[7..].replace('/', "_")
    ));
    fs::create_dir(&blocked).unwrap();
    assert!(routes.put(&own, &endpoint(2299), &other, None).is_err());
    assert_eq!(resolved(&place, route.via()), before);
    assert_eq!(routes.route(&own).unwrap().as_ref(), Some(&route));
    // Every file that it names is there and has its old content.
    for line in before
        .iter()
        .filter(|line| line.starts_with("identityfile ") || line.starts_with("userknownhostsfile "))
    {
        let text = fs::read_to_string(line.split(' ').nth(1).unwrap()).unwrap();
        assert!(text.contains(KEY) || text.contains(HOST_KEY), "{line}");
    }
    // Then it succeeds, and what the old way used goes.
    fs::remove_dir(blocked).unwrap();
    let changed = routes.put(&own, &endpoint(2299), &other, None).unwrap();
    assert_eq!(changed.fingerprint(), OTHER_PRINT);
    assert_eq!(names(&place, &folder("one")).len(), 3);
}

#[test]
fn what_an_interrupted_first_change_left_is_no_obstacle() {
    let place = Place::new();
    let routes = place.routes();
    let own = yard("work", "one", &["one"]);
    let config = place.path(&(folder("one") + "/ssh_config"));
    let made = route(&place);
    // It stopped before the configuration was there, and one file is not even right.
    fs::remove_file(&config).unwrap();
    assert_eq!(routes.route(&own).unwrap(), None);
    let left = names(&place, &folder("one"));
    fs::write(place.path(&folder("one")).join(&left[0]), "half").unwrap();
    let again = route(&place);
    assert_ne!(again, made);
    let files = names(&place, &folder("one"));
    assert_eq!(files.len(), 3);
    let read = |name: &str| place.read(&format!("{}/{name}", folder("one")));
    assert_eq!(read(&files[0]), format!("{KEY}\n"));
    assert!(read(&files[1]).contains(HOST_KEY));
    // While the configuration names a file, another content is no work of Veranda.
    fs::write(place.path(&folder("one")).join(&files[0]), "changed").unwrap();
    let agent = key(Holder::Agent);
    let error = routes.put(&own, &endpoint(2222), &agent, None).unwrap_err();
    assert_eq!(error.code, "app_entries_invalid");
    assert_eq!(read(&files[0]), "changed");
}

#[test]
fn files_that_veranda_did_not_make_stay() {
    let place = Place::new();
    let routes = place.routes();
    let own = yard("work", "one", &["one"]);
    let first = route(&place);
    let hash = &PRINT[7..].replace('/', "_").replace('+', "-");
    let mut foreign = vec![
        "key-backup".to_owned(),
        "known_hosts-manual".into(),
        "notes.editor.tmp".into(),
        format!("key-{hash}.pub.bak"),
        format!("known_hosts-{hash}"),
        format!("known_hosts-veranda-00112233445566zz-{hash}"),
    ];
    for name in &foreign {
        place.write(&format!("{}/{name}", folder("one")), "mine");
    }
    // One that an interrupted change left goes.
    let ours = format!("{}/{}.editor.tmp", folder("one"), "0a".repeat(24));
    place.write(&ours, "x");
    let mut other = key(Holder::Agent);
    (other.public, other.fingerprint) = (OTHER.into(), OTHER_PRINT.into());
    let second = routes.put(&own, &endpoint(2222), &other, None).unwrap();
    assert_eq!(first.via(), second.via());
    assert!(!place.path(&ours).exists());
    assert_eq!(names(&place, &folder("one")).len(), foreign.len() + 3);
    routes.forget(&second).unwrap();
    foreign.sort();
    assert_eq!(names(&place, &folder("one")), foreign);
}

#[test]
fn only_what_was_shown_is_forgotten() {
    let place = Place::new();
    let routes = place.routes();
    let own = yard("work", "one", &["one"]);
    let instead = yard("work", "two", &["two"]);
    let agent = key(Holder::Agent);
    let code = |result: Result<(), NativeError>| result.unwrap_err().code;
    // This window has seen these.
    let seen = route(&place);
    let x = routes.set_orca(&own, server("x", "work")).unwrap();
    let new = routes.put(&instead, &endpoint(2223), &agent, None).unwrap();
    let machines = json!([row("work", Some("old"), seen.via(), "unreachable")]);
    let machine = owned(linked(Some(&new), machines, None));
    // Another one connects the yard anew, with another key and another server.
    let mut other = key(Holder::Agent);
    (other.public, other.fingerprint) = (OTHER.into(), OTHER_PRINT.into());
    let newer = routes.put(&own, &endpoint(2222), &other, None).unwrap();
    let y = routes.set_orca(&own, server("y", "work")).unwrap();
    for result in [
        routes.forget(&seen),
        routes.forget_server(&own, &x),
        routes.forget_earlier_route(&new, &machine),
        routes.forget_earlier_server(&instead, &x),
    ] {
        assert_eq!(code(result), "app_entry_changed");
    }
    assert_eq!(routes.route(&own).unwrap().as_ref(), Some(&newer));
    assert_eq!(routes.orca(&own).unwrap().as_ref(), Some(&y));
    routes.forget_server(&own, &y).unwrap();
    routes.forget(&newer).unwrap();
    assert_eq!(code(routes.forget(&newer)), "app_entry_changed");
    assert!(!place.path(&folder("one")).exists());
}

#[test]
fn an_old_confirmation_does_not_reach_the_way_to_a_yard_made_anew() {
    let place = Place::new();
    let routes = place.routes();
    let seen = route(&place);
    // The yard is created anew with the same ID. Only its own key differs.
    let own = yard("work", "one", &["one"]);
    let mut anew = endpoint(2222);
    (anew.host_key, anew.fingerprint) = (OTHER.into(), OTHER_PRINT.into());
    let new = routes.put(&own, &anew, &key(Holder::Agent), None).unwrap();
    assert_eq!(new.via(), seen.via());
    let files = || names(&place, &folder("one"));
    let before = files();
    assert_eq!(routes.forget(&seen).unwrap_err().code, "app_entry_changed");
    assert_eq!(files(), before);
    assert_eq!(routes.route(&own).unwrap().as_ref(), Some(&new));
    routes.forget(&new).unwrap();
    assert_eq!(routes.route(&own).unwrap(), None);
}

#[test]
fn an_empty_file_is_damaged_and_only_an_absent_one_is_none() {
    let place = Place::new();
    let routes = place.routes();
    let own = yard("work", "one", &["one"]);
    assert_eq!(routes.route(&own).unwrap(), None);
    route(&place);
    for name in names(&place, &folder("one")) {
        let file = place.path(&folder("one")).join(&name);
        let good = fs::read(&file).unwrap();
        fs::write(&file, "").unwrap();
        let put = routes.put(&own, &endpoint(2222), &key(Holder::Agent), None);
        assert_eq!(put.unwrap_err().code, "app_entries_invalid", "{name}");
        assert_eq!(fs::read(&file).unwrap(), b"", "{name}");
        if name == "ssh_config" {
            let read = routes.route(&own);
            assert_eq!(read.unwrap_err().code, "app_entries_invalid");
            // Seen as an earlier yard, it leaves open what was there.
            let instead = yard("work", "two", &["two"]);
            assert!(!routes.earlier_orca(&instead).unwrap().complete);
        }
        fs::write(&file, good).unwrap();
    }
}

#[test]
fn a_prepared_way_is_the_one_that_was_asked_for_and_not_that_of_another_window() {
    let place = Place::new();
    let routes = place.routes();
    let own = yard("work", "one", &["one"]);
    let mut other = key(Holder::Agent);
    (other.public, other.fingerprint) = (OTHER.into(), OTHER_PRINT.into());
    let (beside, yard) = (routes.clone(), own.clone());
    super::route::PUBLISHED.set(Some(Box::new(move || {
        let theirs = beside.put(&yard, &endpoint(2223), &other, None).unwrap();
        assert_eq!(theirs.fingerprint(), OTHER_PRINT);
    })));
    let mine = route(&place);
    assert_eq!(mine.fingerprint(), PRINT);
    let saved = routes.route(&own).unwrap().unwrap();
    assert_eq!(saved.fingerprint(), OTHER_PRINT);
    // So the login notices that this way is not the saved one.
    let ssh = Command::new(place.path("absent"));
    let login = mine.login_by(ssh, Duration::from_secs(5));
    assert_eq!(login.unwrap_err().code, "app_entry_changed");
}

/// What permits a removal comes only from the record, never from other data.
#[test]
fn a_permission_to_remove_cannot_be_read_from_data() {
    struct Of<T>(std::marker::PhantomData<T>);
    trait Otherwise {
        const READABLE: bool = false;
    }
    impl<T> Otherwise for Of<T> {}
    // Where it applies it goes before the constant of the trait.
    impl<T: serde::de::DeserializeOwned> Of<T> {
        const READABLE: bool = true;
    }
    assert_eq!(
        [
            Of::<Server>::READABLE,
            Of::<Recorded>::READABLE,
            Of::<Owned>::READABLE
        ],
        [true, false, false]
    );
}

#[test]
fn directives_that_do_not_fit_the_record_count_as_damaged() {
    let place = Place::new();
    route(&place);
    let own = yard("work", "one", &["one"]);
    let file = place.path(&(folder("one") + "/ssh_config"));
    let good = fs::read_to_string(&file).unwrap();
    for bad in [
        good.replace("\n  Port 2222", "\n  Port 2223"),
        good.replace("StrictHostKeyChecking yes", "StrictHostKeyChecking no"),
        good.clone() + "  ProxyCommand something\n",
    ] {
        assert_ne!(bad, good);
        fs::write(&file, bad).unwrap();
        let error = place.routes().route(&own).unwrap_err();
        assert_eq!(error.code, "app_entries_invalid");
    }
    fs::write(&file, good).unwrap();
    assert!(place.routes().route(&own).unwrap().is_some());
}

#[test]
fn an_unreadable_earlier_entry_leaves_the_check_unknown() {
    let place = Place::new();
    let routes = place.routes();
    route(&place);
    let instead = yard("work", "two", &["two"]);
    let agent = key(Holder::Agent);
    routes.put(&instead, &endpoint(2223), &agent, None).unwrap();
    let linked = Ok(Linked::Yes(Entry::Users("work".into())));
    let servers = Ok(vec![server("e2", "work")]);
    let own = recorded("e2", "work");
    let login = Ok(accepted("new"));
    let last = || {
        let route = routes.route(&instead).unwrap().unwrap();
        let earlier = routes.earlier_orca(&instead).unwrap();
        let herdr = checks::herdr(&HerdrFacts {
            route: Some(&route),
            login: Some(&login),
            linked: Some(&linked),
            ..Default::default()
        });
        let orca = checks::orca(&OrcaFacts {
            own: Some(&own),
            earlier: Some(&earlier),
            servers: Some(&servers),
            ..Default::default()
        });
        (herdr[5].answer, orca[4].answer)
    };
    assert_eq!(last(), (Answer::Passed, Answer::Passed));
    let file = place.path(&(folder("one") + "/ssh_config"));
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("work", "wor")).unwrap();
    // The changed record is valid, and another name is no earlier yard.
    assert_eq!(last(), (Answer::Passed, Answer::Passed));
    fs::write(&file, "damaged").unwrap();
    assert_eq!(last(), (Answer::Unknown, Answer::Unknown));
    // A yard that is there is no earlier one, whatever its file says.
    let both = yard("work", "two", &["one", "two"]);
    assert!(routes.earlier_orca(&both).unwrap().complete);
}

#[test]
fn two_windows_can_make_the_directory_at_the_same_moment() {
    for _ in 0..200 {
        let place = Place::new();
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for id in ["one", "two", "three", "four"] {
                let (place, start) = (&place, &start);
                scope.spawn(move || {
                    let own = yard("work", id, &[id]);
                    start.wait();
                    if let Err(error) = place.routes().set_orca(&own, server(id, "work")) {
                        assert_eq!(error.code, "connection_store_busy");
                    }
                });
            }
        });
    }
}

#[test]
fn a_host_cannot_add_a_second_key() {
    let place = Place::new();
    let mut endpoint = endpoint(2222);
    endpoint.host_key = format!("{HOST_KEY}\n* {OTHER}");
    let own = yard("work", "one", &["one"]);
    let agent = key(Holder::Agent);
    assert!(place.routes().put(&own, &endpoint, &agent, None).is_err());
    assert!(!place.path(&folder("one")).exists());
}

#[test]
fn only_a_yard_that_is_gone_is_an_earlier_one_and_each_is_forgotten_by_itself() {
    let place = Place::new();
    let routes = place.routes();
    let key = key(Holder::Agent);
    let server = |id: &str| server(id, "work");
    let mut vias = vec![];
    // Two generations, each with both apps.
    for id in ["one", "zero"] {
        let old = yard("work", id, &[id]);
        let way = routes.put(&old, &endpoint(2222), &key, None).unwrap();
        vias.push(way.via().to_owned());
        routes.set_orca(&old, server(id)).unwrap();
    }
    // They were renamed, and another yard has their name now.
    let beside = yard("work", "two", &["one", "two", "zero"]);
    let way = routes.put(&beside, &endpoint(2223), &key, None).unwrap();
    assert!(!vias.iter().any(|via| way.is_earlier(via)));
    assert_eq!(routes.earlier_orca(&beside).unwrap().servers, []);
    // They were deleted.
    let instead = yard("work", "two", &["two"]);
    let earlier = || {
        let way = routes.route(&instead).unwrap().unwrap();
        assert!(!way.is_earlier(way.via()));
        let ways: Vec<_> = vias.iter().map(|via| way.is_earlier(via)).collect();
        (ways, routes.earlier_orca(&instead).unwrap().servers)
    };
    let (one, zero) = (recorded("one", "work"), recorded("zero", "work"));
    assert_eq!(
        earlier(),
        (vec![true, true], vec![one.clone(), zero.clone()])
    );
    routes.forget_earlier_server(&instead, &one).unwrap();
    assert_eq!(earlier(), (vec![true, true], vec![zero.clone()]));
    let seen = routes.route(&instead).unwrap().unwrap();
    let machine = |via: &str| {
        let machines = json!([row("work", Some("old"), via, "unreachable")]);
        owned(linked(Some(&seen), machines, None))
    };
    routes
        .forget_earlier_route(&seen, &machine(&vias[1]))
        .unwrap();
    assert_eq!(earlier(), (vec![true, false], vec![zero]));
    // The way of the yard itself is not one of them.
    routes
        .forget_earlier_route(&seen, &machine(way.via()))
        .unwrap();
    assert!(routes.route(&instead).unwrap().is_some());
}

#[test]
fn a_file_that_cannot_be_published_or_read_harms_no_other_yard() {
    let place = Place::new();
    let own = yard("work", "one", &["one"]);
    let agent = key(Holder::Agent);
    let spaced = Routes::new(place.path("with space"));
    let error = spaced.put(&own, &endpoint(2222), &agent, None).unwrap_err();
    assert_eq!(error.code, "app_path_unsupported");
    assert!(!place.path("with space").exists());
    let route = route(&place);
    let seen = route.clone();
    let routes = place.routes();
    let file = folder("one") + "/ssh_config";
    let config = place.read(&file);
    // Longer than what is read again.
    let long = key(Holder::File(place.path(&"a".repeat(70_000))));
    let error = routes.put(&own, &endpoint(2222), &long, None).unwrap_err();
    assert_eq!(error.code, "app_entries_invalid");
    assert_eq!(place.read(&file), config);
    assert_eq!(routes.route(&own).unwrap(), Some(route));
    let damaged = config.replace("\"schemaVersion\": 1", "\"schemaVersion\": 2");
    assert_ne!(damaged, config);
    fs::write(place.path(&file), &damaged).unwrap();
    for error in [
        routes.put(&own, &endpoint(1), &agent, None).unwrap_err(),
        routes.forget(&seen).unwrap_err(),
    ] {
        assert_eq!(error.code, "app_entries_invalid");
    }
    assert_eq!(place.read(&file), damaged);
    let other = yard("work", "two", &["two"]);
    routes.put(&other, &endpoint(2223), &agent, None).unwrap();
    assert!(routes.route(&other).unwrap().is_some());
}

#[test]
fn a_login_tells_the_yard_from_the_server_before_it() {
    let place = Place::new();
    let route = route(&place);
    let host = format!("{}-key", route.via().rsplit(' ').next().unwrap());
    let answer = |out: &str, err: &str, code: i32| {
        let ssh = format!("#!/bin/sh\nprintf '%s' '{out}'\nprintf '%s' '{err}' >&2\nexit {code}\n");
        let ssh = place.program("ssh-stub", &ssh);
        route
            .login_by(Command::new(ssh), Duration::from_secs(5))
            .unwrap()
    };
    assert_eq!(
        answer(r#"{"id":"abc1","name":"yard","machine_id":"m1"}"#, "", 0),
        accepted("abc1")
    );
    let nameless = Login::Accepted { core: None };
    assert_eq!(answer("not json", "", 0), nameless);
    assert_eq!(answer("", "", 1), nameless);
    assert_eq!(answer("", "sh: not found", 127), Login::NoHerdr);
    let denied = "dev@127.0.0.1: Permission denied (publickey).";
    let ends = "Connection closed by UNKNOWN port 65535";
    for (text, expected) in [
        (denied.to_owned(), Login::KeyRefused),
        (
            "Connection closed by 127.0.0.1 port 2222\r\n".into(),
            Login::YardClosed,
        ),
        // Another port, more words, or a yard that has looked at the key.
        (
            "Connection closed by 127.0.0.1 port 22220".into(),
            Login::Unknown,
        ),
        (
            "Connection closed by 127.0.0.1 port 22".into(),
            Login::Unknown,
        ),
        (
            "Connection closed by 192.0.2.1 port 2222".into(),
            Login::Unknown,
        ),
        (
            format!("{denied}\nConnection closed by 127.0.0.1 port 2222"),
            Login::KeyRefused,
        ),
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
    assert_eq!(login.unwrap(), Login::Unknown);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn the_login_reads_the_id_of_herdr_and_starts_nothing() {
    let place = Place::new();
    let route = route(&place);
    // Runs what it is told to, with an invented home.
    let home = place.path("yard");
    let ssh = place.program(
        "ssh-stub",
        &format!(
            "#!/bin/sh\nfor last; do :; done\nHOME='{}' exec sh -c \"$last\"\n",
            home.display()
        ),
    );
    let login = || {
        route
            .login_by(Command::new(&ssh), Duration::from_secs(5))
            .unwrap()
    };
    fs::create_dir_all(home.join(".local/bin")).unwrap();
    assert_eq!(login(), Login::NoHerdr);
    place.program("yard/.local/bin/herdr-core", "#!/bin/sh\ntouch ~/started\n");
    assert_eq!(login(), Login::Accepted { core: None });
    place.write(
        "yard/.local/state/herdr-core/default/core.json",
        "{\n  \"id\": \"abc1\",\n  \"name\": \"yard\",\n  \"machine_id\": \"m1\"\n}",
    );
    assert_eq!(login(), accepted("abc1"));
    assert!(!home.join("started").exists());
}

#[test]
fn a_login_counts_only_for_the_way_that_it_tried() {
    let place = Place::new();
    let routes = place.routes();
    let own = yard("work", "one", &["one"]);
    let seen = route(&place);
    let mut other = key(Holder::Agent);
    (other.public, other.fingerprint) = (OTHER.into(), OTHER_PRINT.into());
    let agent = key(Holder::Agent);
    // Notes the key that it is told to offer, then waits if it has to.
    let ssh = place.program(
        "ssh-stub",
        "#!/bin/sh\nhere=$(dirname \"$0\")\nkey=$(sed -n 's/^ *IdentityFile \"*\\([^\"]*\\)\"*$/\\1/p' \"$2\")\n\
         cat \"$key\" >> \"$here/offered\"\nwhile [ -e \"$here/wait\" ]; do sleep 0.02; done\n",
    );
    let login = |route: &Route| route.login_by(Command::new(&ssh), Duration::from_secs(20));
    let changed = |result: Result<Login, NativeError>| {
        assert_eq!(result.unwrap_err().code, "app_entry_changed");
    };
    assert_eq!(login(&seen).unwrap(), Login::Accepted { core: None });
    assert_eq!(place.read("offered"), format!("{KEY}\n"));
    // Another window takes another key. This one must not be told that its own was accepted.
    let newer = routes.put(&own, &endpoint(2222), &other, None).unwrap();
    changed(login(&seen));
    assert_eq!(place.read("offered"), format!("{KEY}\n"), "ssh ran");
    assert!(login(&newer).is_ok());
    assert_eq!(place.read("offered"), format!("{KEY}\n{OTHER}\n"));
    // The change comes while `ssh` runs, also if the old way comes back before it ends.
    for back in [false, true] {
        let seen = routes.put(&own, &endpoint(2222), &agent, None).unwrap();
        place.write("offered", "");
        place.write("wait", "");
        std::thread::scope(|scope| {
            let running = scope.spawn(|| login(&seen));
            let started = Instant::now();
            while place.read("offered").is_empty() {
                assert!(started.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(10));
            }
            routes.put(&own, &endpoint(2222), &other, None).unwrap();
            if back {
                let same = routes.put(&own, &endpoint(2222), &agent, None);
                assert_eq!(same.unwrap(), seen);
            }
            fs::remove_file(place.path("wait")).unwrap();
            changed(running.join().unwrap());
        });
    }
    // The checks say so, and Herdr is not told to use a way that nobody tried.
    let error = Err(NativeError::new("app_entry_changed", "synthetic"));
    let checks = checks::herdr(&HerdrFacts {
        running: Running::Yes,
        route: Some(&seen),
        login: Some(&error),
        linked: Some(&Ok(Linked::Absent)),
        ..Default::default()
    });
    assert_eq!(checks[1].answer, Answer::Unknown);
    assert_eq!(checks[2].answer, Answer::Unknown);
    let stub = Stub::new(json!([]), "");
    let routes = stub.place.routes();
    routes.put(&own, &endpoint(2222), &other, None).unwrap();
    assert!(matches!(stub.connect(), Connected::NotCurrent(_)));
    assert_eq!(stub.calls(), ["machine ls"]);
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
    print('a line before', file=sys.stderr)
    print(json.dumps({'error': {'hint': 'PRIVATE', 'kind': kind, 'message': 'PRIVATE text'}},
                     separators=(',', ':')), file=sys.stderr)
    sys.exit(code)
assert arguments[-1] == '--json'
if arguments[:2] == ['server', 'stop']:
    if mode == 'stopped': fail('unavailable', 5)
    print(json.dumps({'stopped': not mode.startswith('ended')})); sys.exit(mode == 'ended-badly')
assert arguments[0] == 'machine'
if arguments[1] == 'ls':
    if mode == 'core':
        # Like the Herdr that a query starts: it outlives the command and holds its output.
        core = subprocess.Popen(['sh', '-c', 'sleep 1; echo late; echo late >&2; exec sleep 30'])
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
/// A row of `hc machine ls --json` with all fields that the real one has.
fn row(name: &str, id: Option<&str>, target: &str, state: &str) -> Value {
    json!({"host":name,"id":id,"keeps_running_after_logout":true,"logout_linger_user":"dev",
        "name":name,"session":null,"state":state,"target":target,"temporary":false,
        "version":"0.1.23","via":true})
}
fn machine(name: &str, id: &str, target: &str) -> Value {
    row(name, Some(id), target, "connected")
}
/// What Herdr with these machines has for the yard whose service has the ID `core`.
fn linked(route: Option<&Route>, machines: Value, core: Option<&str>) -> Linked {
    let place = Place::new();
    let herdr = Herdr::at(place.program("hc", HC));
    let own = route.map_or("OWN", Route::via);
    place.write("machines", &machines.to_string().replace("OWN", own));
    herdr.linked(route, core.map(accepted).as_ref()).unwrap()
}
fn owned(linked: Linked) -> Owned {
    match linked {
        Linked::Yes(Entry::Ours(own))
        | Linked::No(Entry::Ours(own), _)
        | Linked::Unresolved(Some(Entry::Ours(own)))
        | Linked::Earlier(own) => own,
        other => panic!("{other:?}"),
    }
}
/// A short name for each outcome, with the name of the entry.
fn told(linked: &Linked) -> String {
    let entry = |entry: &Entry| match entry {
        Entry::Ours(own) => format!("ours {}", own.name()),
        Entry::Users(name) => format!("users {name}"),
    };
    match linked {
        Linked::Yes(of) => format!("yes {}", entry(of)),
        Linked::No(of, why) => format!("no {} {why:?}", entry(of)),
        Linked::Earlier(own) => format!("earlier {}", own.name()),
        Linked::Absent => "absent".into(),
        Linked::Unresolved(Some(of)) => format!("unresolved {}", entry(of)),
        Linked::Unresolved(None) => "unresolved".into(),
    }
}

#[test]
fn herdr_has_the_yard_only_by_the_record_and_is_connected_only_by_its_word() {
    let place = Place::new();
    let routes = place.routes();
    // An earlier yard had this name, and Veranda still has its record.
    let gone = yard("work", "zero", &["zero"]);
    let agent = key(Holder::Agent);
    let before = routes.put(&gone, &endpoint(2222), &agent, None).unwrap();
    let route = route(&place);
    let file = route.via().rsplit_once(' ').unwrap().0;
    let unrecorded = format!("{file} veranda-00112233445566ff");
    let longer = format!("{} -v", route.via());
    let one = |id, target: &str, state| json!([row("m", id, target, state)]);
    let (new, old) = (Some("new"), Some("old"));
    let with = Some(&route);
    let table = [
        // The entry of Veranda, by the state in Herdr. A yard that says something else changes nothing.
        (with, one(new, "OWN", "connected"), new, "yes ours m"),
        (with, one(old, "OWN", "connected"), new, "yes ours m"),
        (with, one(None, "OWN", "connected"), None, "yes ours m"),
        (
            with,
            one(new, "OWN", "connecting"),
            new,
            "unresolved ours m",
        ),
        (with, one(new, "OWN", "later"), new, "unresolved ours m"),
        (with, one(old, "OWN", "unreachable"), new, "earlier m"),
        (with, one(old, "OWN", "needs_login"), new, "earlier m"),
        (with, one(old, "OWN", "needs_update"), new, "earlier m"),
        (
            with,
            one(new, "OWN", "unreachable"),
            new,
            "no ours m Unreachable",
        ),
        (
            with,
            one(new, "OWN", "needs_login"),
            new,
            "no ours m NeedsLogin",
        ),
        (
            with,
            one(new, "OWN", "needs_update"),
            new,
            "no ours m NeedsUpdate",
        ),
        (
            with,
            one(None, "OWN", "unreachable"),
            new,
            "unresolved ours m",
        ),
        (
            with,
            one(Some(""), "OWN", "unreachable"),
            new,
            "unresolved ours m",
        ),
        (
            with,
            one(old, "OWN", "unreachable"),
            None,
            "unresolved ours m",
        ),
        // The record of an earlier yard, whatever the ID.
        (
            with,
            one(old, before.via(), "unreachable"),
            new,
            "earlier m",
        ),
        (
            with,
            one(None, before.via(), "connecting"),
            None,
            "earlier m",
        ),
        (with, one(new, before.via(), "connected"), new, "earlier m"),
        // The ID alone names an entry of the user. So does a target without a record.
        (with, one(new, "box", "connected"), new, "yes users m"),
        (
            with,
            one(new, "box", "connecting"),
            new,
            "unresolved users m",
        ),
        (
            with,
            one(new, "box", "unreachable"),
            new,
            "no users m Unreachable",
        ),
        (with, one(new, &unrecorded, "connected"), new, "yes users m"),
        (with, one(old, &unrecorded, "unreachable"), new, "absent"),
        (with, one(old, &longer, "unreachable"), new, "absent"),
        (None, one(new, "OWN", "connected"), None, "unresolved"),
        // Something else.
        (with, json!([]), None, "absent"),
        (None, json!([]), None, "absent"),
        (with, one(old, "box", "connected"), new, "absent"),
        (with, one(old, "box", "connected"), None, "unresolved"),
        (with, one(None, "box", "connected"), new, "unresolved"),
        // Several: the one that is not connected decides.
        (
            with,
            json!([
                row("a", new, "OWN", "connected"),
                row("b", new, "OWN", "unreachable")
            ]),
            new,
            "no ours b Unreachable",
        ),
        (
            with,
            json!([
                row("a", new, "box", "connected"),
                row("b", old, "OWN", "unreachable")
            ]),
            new,
            "earlier b",
        ),
    ];
    for (route, machines, core, expected) in table {
        let shown = format!("{machines} {core:?}");
        assert_eq!(told(&linked(route, machines, core)), expected, "{shown}");
    }
}

#[test]
fn only_a_connected_entry_passes_and_only_an_earlier_one_is_offered_for_removal() {
    // The entry of an earlier yard has no other repair, and both rows name it.
    let place = Place::new();
    let route = route(&place);
    let login = Ok(accepted("new"));
    let one = |id, target, state| {
        let machines = json!([row("m", Some(id), target, state)]);
        linked(Some(&route), machines, Some("new"))
    };
    use Answer::{Failed as Bad, Passed as Good, Unknown as Open};
    let connect = || Some(Repair::Connect);
    for (linked, known, old, repair, named) in [
        (one("new", "OWN", "connected"), Good, Good, None, false),
        (one("new", "box", "connected"), Good, Good, None, true),
        (one("new", "OWN", "unreachable"), Bad, Good, None, false),
        (one("new", "OWN", "needs_update"), Bad, Good, None, false),
        (
            one("new", "OWN", "needs_login"),
            Bad,
            Good,
            Some(Repair::EndHerdrService),
            false,
        ),
        (one("new", "box", "unreachable"), Bad, Good, None, true),
        (one("old", "OWN", "unreachable"), Bad, Bad, None, true),
        (one("old", "box", "connected"), Bad, Good, connect(), false),
        (one("new", "OWN", "connecting"), Open, Open, None, false),
        (one("new", "box", "connecting"), Open, Good, None, true),
        (Linked::Unresolved(None), Open, Good, connect(), false),
    ] {
        let removal = match &linked {
            Linked::Earlier(own) => Some(Repair::RemoveMachine(own.clone())),
            _ => None,
        };
        let repair = removal.clone().or(repair);
        let shown = told(&linked);
        let linked = Ok(linked);
        let checks = checks::herdr(&HerdrFacts {
            running: Running::Yes,
            route: Some(&route),
            login: Some(&login),
            linked: Some(&linked),
            projects: Some(true),
            ..Default::default()
        });
        assert_eq!(
            (checks[3].answer, checks[5].answer),
            (known, old),
            "{shown}"
        );
        assert_eq!((&checks[3].repair, &checks[5].repair), (&repair, &removal));
        assert_eq!(checks[3].entry.is_some(), named, "{shown}");
        assert_eq!(checks[5].entry.is_some(), removal.is_some(), "{shown}");
        assert_eq!(checks[4].answer == Good, known == Good, "{shown}");
    }
}

#[test]
fn a_yard_is_added_to_herdr_once_and_nothing_else_changes() {
    let stub = Stub::new(json!([machine("mine", "x", "box")]), "");
    for expected in [true, false] {
        let Connected::Is { linked, added } = stub.connect() else {
            panic!("not added");
        };
        // Herdr is still connecting, so nobody may say that it is connected.
        assert_eq!(told(&linked), "unresolved ours work");
        assert_eq!(added, expected);
    }
    let machines = stub.herdr.machines().unwrap();
    assert_eq!(machines.len(), 2);
    assert_eq!(machines[1].target, stub.route.via());
    assert_eq!(machines[1].state, MachineState::Connecting);
}

#[test]
fn a_login_without_an_id_is_no_refusal() {
    let nameless = || Login::Accepted { core: None };
    for (machines, expected, was_added) in [
        (json!([]), "unresolved ours work", true),
        (json!([machine("m", "x", "OWN")]), "yes ours m", false),
        (
            json!([row("m", None, "box", "connected")]),
            "unresolved ours work",
            true,
        ),
    ] {
        let stub = Stub::new(machines, "");
        let answer = stub.herdr.connect_as(&stub.route, "work", nameless());
        let Connected::Is { linked, added } = answer else {
            panic!("{answer:?}");
        };
        assert_eq!((told(&linked).as_str(), added), (expected, was_added));
    }
}

#[test]
fn a_connect_that_is_offered_is_not_refused_for_the_same_facts() {
    use Running::*;
    let stub = Stub::new(json!([]), "");
    let logins = || {
        [
            Login::Accepted { core: None },
            accepted("new"),
            Login::NoHerdr,
            Login::KeyRefused,
            Login::OtherHostKey,
            Login::Unreachable,
            Login::ServerFailed,
            Login::YardClosed,
            Login::Closed,
            Login::Unknown,
        ]
    };
    let mut offers = 0;
    for machines in [
        json!([]),
        json!([row("m", Some("old"), "OWN", "unreachable")]),
        json!([row("m", Some("new"), "OWN", "connected")]),
        json!([row("m", Some("new"), "box", "connecting")]),
        json!([row("m", None, "box", "connected")]),
    ] {
        let text = machines.to_string().replace("OWN", stub.route.via());
        for login in logins() {
            stub.place.write("machines", &text);
            let linked = stub.herdr.linked(Some(&stub.route), Some(&login));
            let answer = stub.herdr.connect_as(&stub.route, "work", login.clone());
            // Also the answer that adds nothing, because only the earlier yard is there.
            let refused = matches!(
                answer,
                Connected::NoLogin(_)
                    | Connected::Is {
                        linked: Linked::Earlier(_),
                        ..
                    }
            );
            let shown = format!("{login:?} {linked:?}");
            // These two say that the address or the key of the yard is another one. Their Connect
            // prepares the way again, so it does not start from the facts of this login.
            let renews = matches!(login, Login::OtherHostKey | Login::Unreachable);
            let login = Ok(login);
            for running in [Yes, YardStopped, AppOff, Unknown] {
                let checks = checks::herdr(&HerdrFacts {
                    running,
                    route: Some(&stub.route),
                    login: Some(&login),
                    linked: Some(&linked),
                    ..Default::default()
                });
                for check in checks {
                    if check.repair != Some(Repair::Connect) {
                        continue;
                    }
                    offers += 1;
                    assert_eq!(running, Yes, "{shown}");
                    let renewed = renews && check.id == Id::AddressReachable;
                    assert!(!refused || renewed, "{shown} {check:?}");
                }
            }
        }
    }
    assert!(offers > 10, "{offers}");
}

#[test]
fn herdr_is_left_alone_when_the_yard_or_its_name_is_there_already() {
    let is = |linked| Connected::Is {
        linked,
        added: false,
    };
    let own = Stub::new(json!([row("work", Some("old"), "OWN", "unreachable")]), "");
    let earlier = own.herdr.linked(Some(&own.route), Some(&accepted("new")));
    let earlier = is(earlier.unwrap());
    assert!(matches!(
        earlier,
        Connected::Is {
            linked: Linked::Earlier(_),
            ..
        }
    ));
    for (stub, expected) in [
        (own, earlier),
        (
            Stub::new(json!([machine("elsewhere", "new", "box")]), ""),
            is(Linked::Yes(Entry::Users("elsewhere".into()))),
        ),
        (
            Stub::new(json!([machine("work", "x", "box")]), ""),
            Connected::NameTaken,
        ),
        (Stub::new(json!([]), "name_taken"), Connected::NameTaken),
        (
            Stub::new(json!([]), "already_added"),
            Connected::Failed(Failed::AlreadyAdded),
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
fn herdr_that_uses_an_old_agent_is_told_from_a_yard_that_refuses() {
    let stub = Stub::new(json!([]), "needs_login");
    assert_eq!(stub.connect(), Connected::Failed(Failed::NeedsLogin));
    let login = Ok(accepted("new"));
    let known = |machines: Value, refused: Option<&Failed>| {
        let linked = Ok(linked(Some(&stub.route), machines, Some("new")));
        checks::herdr(&HerdrFacts {
            running: Running::Yes,
            route: Some(&stub.route),
            login: Some(&login),
            linked: Some(&linked),
            refused,
            ..Default::default()
        })
        .remove(3)
    };
    for check in [
        known(json!([]), Some(&Failed::NeedsLogin)),
        known(
            json!([row("work", Some("new"), "OWN", "needs_login")]),
            None,
        ),
    ] {
        assert_eq!(check.answer, Answer::Failed);
        assert_eq!(check.cause, Some(herdr::OTHER_AGENT));
        assert_eq!(check.repair, Some(Repair::EndHerdrService));
    }
    // It is connected now, so the old refusal is over.
    let connected = json!([machine("work", "new", "OWN")]);
    let check = known(connected, Some(&Failed::NeedsLogin));
    assert_eq!(check.answer, Answer::Passed);
    assert_eq!(stub.herdr.end_service(), Ok(()));
    let stopped = Stub::new(json!([]), "stopped");
    assert_eq!(stopped.herdr.end_service(), Err(Failed::NotRunning));
    let ended = Stub::new(json!([]), "ended");
    assert_eq!(ended.herdr.end_service(), Ok(()));
    let failed = Stub::new(json!([]), "ended-badly");
    assert!(failed.herdr.end_service().is_err());
    // Herdr that is open starts it again, and nothing tells that before the next check.
    assert!(herdr::SERVICE_ENDS.contains("Close Herdr first"));
    // Nothing else ends it.
    let calls = stub.calls();
    let ends = calls.iter().filter(|call| *call == "server stop");
    assert_eq!(ends.count(), 1);
}

#[test]
fn a_yard_or_app_that_does_not_run_is_not_started_by_connecting() {
    let stub = Stub::new(json!([]), "");
    for running in [Running::YardStopped, Running::AppOff, Running::Unknown] {
        let answer = stub.herdr.connect(&stub.route, "work", running);
        assert_eq!(answer, Connected::NotRunning(running));
    }
    assert!(stub.calls().is_empty());
}

#[test]
fn after_a_call_without_an_answer_the_list_decides() {
    let stub = Stub::new(json!([]), "hang");
    assert_eq!(stub.connect(), Connected::Failed(Failed::TimedOut));
    let stub = Stub::new(json!([]), "hang-added");
    assert!(matches!(stub.connect(), Connected::Is { added: true, .. }));
}

#[test]
fn a_herdr_that_a_query_started_is_neither_awaited_nor_ended() {
    let stub = Stub::new(json!([]), "core");
    let started = Instant::now();
    assert_eq!(stub.herdr.machines(), Ok(vec![]));
    assert!(started.elapsed() < Duration::from_secs(10));
    let core: i32 = stub.place.read("core").parse().unwrap();
    // It writes to the pipe that it got, which must not end it either.
    std::thread::sleep(Duration::from_secs(2));
    assert!(runs(&core.to_string()), "the core was ended");
    unsafe { libc::kill(core, libc::SIGKILL) };
}

#[test]
fn an_entry_is_removed_only_while_it_is_the_one_that_was_shown() {
    let shown = json!([row("work", Some("old"), "OWN", "unreachable")]);
    let removals = |stub: &Stub| {
        let calls = stub.calls();
        calls.iter().filter(|call| *call == "machine rm").count()
    };
    let user = row("mine", Some("x"), "box", "connected");
    for (now, expected, rest, asked) in [
        (json!([shown[0], user]), Ok(()), json!([user]), 1),
        (json!([user]), Ok(()), json!([user]), 0),
        // Another ID, another target, another name.
        (
            json!([machine("work", "new", "OWN")]),
            Err(Failed::Changed),
            json!([machine("work", "new", "OWN")]),
            0,
        ),
        (
            json!([machine("work", "old", "box")]),
            Err(Failed::Changed),
            json!([machine("work", "old", "box")]),
            0,
        ),
        (
            json!([machine("other", "old", "OWN")]),
            Err(Failed::Changed),
            json!([machine("other", "old", "OWN")]),
            0,
        ),
        // A second entry over the same way still needs its record.
        (
            json!([shown[0], machine("second", "old", "OWN")]),
            Err(Failed::Changed),
            json!([machine("second", "old", "OWN")]),
            1,
        ),
    ] {
        let stub = Stub::new(shown.clone(), "");
        let own = owned(
            stub.herdr
                .linked(Some(&stub.route), Some(&accepted("new")))
                .unwrap(),
        );
        let text = |machines: &Value| machines.to_string().replace("OWN", stub.route.via());
        stub.place.write("machines", &text(&now));
        assert_eq!(stub.herdr.remove(&own), expected, "{now}");
        assert_eq!(removals(&stub), asked, "{now}");
        let left: Value = serde_json::from_str(&stub.place.read("machines")).unwrap();
        assert_eq!(left.to_string(), text(&rest));
    }
}

/// Keeps its servers in a file beside it. It notes the link only by its length.
const ORCA: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys, time
root = os.path.dirname(os.path.abspath(__file__))
def load(name, default):
    try: return json.load(open(os.path.join(root, name)))
    except FileNotFoundError: return default
servers, mode = load('servers', []), load('mode', '')
arguments = sys.argv[1:]
def answer(ok, **value):
    print(json.dumps(dict(ok=ok, id='local', **value))); sys.exit(0 if ok else 1)
def save():
    json.dump(servers, open(os.path.join(root, 'servers'), 'w'))
def add(name):
    servers.append({'id': 'e%d' % (len(servers) + 1), 'name': name, 'createdAt': 1}); save()
def leave(link):
    # A child that has the link and holds the output.
    child = subprocess.Popen(['sh', '-c', 'sleep 30; :', 'sh', link])
    open(os.path.join(root, 'child'), 'w').write(str(child.pid))
assert arguments[-1] == '--json'
with open(os.path.join(root, 'environment'), 'w') as seen: seen.write(' '.join(sorted(os.environ)))
def resolve(selector):
    # As Orca does it: by the ID, and by the name only if there is no such ID.
    found = [one for one in servers if one['id'] == selector] or [one for one in servers if one['name'] == selector]
    if len(found) != 1: answer(False, error={'code': 'invalid_argument'})
    return found[0]
if mode == 'swap' and arguments[1] != 'list':
    # Another window exchanges the names before this call reads them.
    servers[0]['name'], servers[1]['name'] = servers[1]['name'], servers[0]['name']; save()
if arguments[0] == 'status':
    assert arguments[1] == '--environment'
    asked = arguments[2]
    with open(os.path.join(root, 'asked'), 'a') as names: names.write(resolve(asked)['id'] + '\n')
    if mode == 'gone-meanwhile':
        del servers[0]; save()
    if mode == 'local':
        answer(True, result={'target': {'kind': 'local'}, 'runtime': {'reachable': True}})
    if mode == 'elsewhere':
        answer(True, result={'target': {'kind': 'environment', 'environment': asked},
                             'relay': {'reachable': True}, 'runtime': {'reachable': False}})
    if mode in ('remote_runtime_unavailable', 'unauthorized'):
        answer(False, error={'code': mode, 'message': 'PRIVATE'})
    answer(True, result={'target': {'kind': 'environment', 'environment': asked},
                         'runtime': {'reachable': True, 'connectionState': 'connected'}})
if arguments[1] == 'list':
    if mode == 'no-list' and os.path.exists(os.path.join(root, 'added')): answer(False, error={'code': 'x'})
    answer(True, result={'environments': servers})
if arguments[1] == 'rm':
    servers.remove(resolve(arguments[3]))
    save()
    answer(True, result={'removed': {}})
name, link = arguments[3], arguments[5]
assert arguments[:3] == ['environment', 'add', '--name'] and arguments[4] == '--pairing-code'
with open(os.path.join(root, 'added'), 'a') as added: added.write(f'{len(link)} {sys.stdin.read()!r}\n')
if mode == 'echo-hang':
    leave(link)
    for output in (sys.stdout, sys.stderr): print(link, file=output, flush=True)
    time.sleep(30)
if mode == 'hang-added':
    add(name); time.sleep(30)
if mode == 'other-added':
    add('work-by-someone'); time.sleep(30)
if mode == 'refuse':
    print(link, file=sys.stderr); answer(False, error={'code': 'unauthorized', 'message': link})
if mode in ('renew', 'renew-other'):
    answer(True, result={'environment': servers[0], 'updatedExisting': True, 'link': link})
if mode == 'leaves': leave(link)
add(name)
answer(True, result={'environment': servers[-1], 'link': link})
"#;

/// A link of printable characters, given as what `StreamOwner` unmasks.
fn masked_link() -> [u8; 32] {
    let mut masked = [0; 32];
    getrandom::fill(&mut masked).unwrap();
    masked.map(|byte| (b'a' + byte % 26) ^ 0xa5)
}
/// For a secret that a test itself writes to a file.
fn protected_text(text: Vec<u8>) -> impl AsRef<[u8]> {
    struct Text(crate::protected::Secret);
    impl AsRef<[u8]> for Text {
        fn as_ref(&self) -> &[u8] {
            self.0.expose()
        }
    }
    Text(crate::protected::Secret::new(text))
}
fn pair(place: &Place, owner: &StreamOwner, name: &str) -> Paired {
    let plan = owner.plan(Kind::PairingLink);
    let target = orca::Target {
        yard: yard("work", "one", &["one"]),
        routes: place.routes(),
    };
    let ready = match target.ready(Orca::at(place.path("orca-ide")), name) {
        Ok(ready) => ready,
        Err(error) => return Paired::Unchanged(error),
    };
    let mut outcome = None;
    plan.confirm(None, |end| outcome = Some(end.outcome));
    ready.take(outcome.unwrap())
}

/// The record that Veranda makes of a server.
fn recorded(id: &str, name: &str) -> Recorded {
    let own = yard("work", "one", &["one"]);
    let place = Place::new();
    place.routes().set_orca(&own, server(id, name)).unwrap()
}
fn server(id: &str, name: &str) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
    }
}

#[test]
fn a_link_goes_from_the_yard_to_orca_and_leaves_no_copy() {
    let own = yard("work", "one", &["one"]);
    for (mode, servers, noted) in [
        ("", json!([]), None),
        ("leaves", json!([]), None),
        ("hang-added", json!([]), None),
        ("refuse", json!([]), None),
        ("echo-hang", json!([]), None),
        ("no-list", json!([]), None),
        // Another call adds a server at the same time.
        ("other-added", json!([]), None),
        // Orca keeps the name of a server that it has already.
        ("renew", json!([{"id":"e7","name":"mine"}]), Some("e7")),
        (
            "renew-other",
            json!([{"id":"e7","name":"mine"}]),
            Some("e8"),
        ),
    ] {
        let place = Place::new();
        place.program("orca-ide", ORCA);
        place.write("mode", &json!(mode).to_string());
        place.write("servers", &servers.to_string());
        if let Some(id) = noted {
            place.routes().set_orca(&own, server(id, "work")).unwrap();
        }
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
        if matches!(mode, "echo-hang" | "leaves") {
            let child = place.read("child");
            while runs(&child) {
                assert!(Instant::now() < left, "{mode}: a process has the link");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // Nothing of this process beyond what Orca needs.
        assert!(!place.read("environment").contains("CARGO"));
        let now = place.routes().orca(&own).unwrap();
        match (mode, paired) {
            ("" | "leaves" | "hang-added", Paired::Added(added)) => {
                assert_eq!(added.id(), "e1");
                let ending = added.name().strip_prefix("work-").unwrap();
                assert_eq!(ending.len(), 8);
                assert!(valid_name(added.name()));
                assert_eq!(now, Some(added));
            }
            ("renew", Paired::Added(added)) => assert_eq!(added, recorded("e7", "mine")),
            // Orca had the link, so nothing is said about it.
            (
                "refuse" | "echo-hang" | "no-list" | "other-added" | "renew-other",
                Paired::Unconfirmed(error),
            ) => {
                assert_eq!(error.code, "orca_result_unknown");
                assert!(error.message.contains("\"work-"));
                assert!(!error.message.contains("link"));
                assert_eq!(now.as_ref().map(Recorded::id), noted);
            }
            _ => panic!("{mode}"),
        }
        let link: Vec<u8> = masked.iter().map(|byte| byte ^ 0xa5).collect();
        let config = folder("one") + "/ssh_config";
        for file in ["servers", "added", &config] {
            let bytes = fs::read(place.path(file)).unwrap_or_default();
            assert!(!bytes.windows(32).any(|part| part == link), "{mode} {file}");
        }
    }
}

#[test]
fn only_a_link_that_never_left_veranda_is_called_valid() {
    // It takes the link and ends as if the shell had not found it.
    for status in [126, 127] {
        let place = Place::new();
        place.program(
            "orca-ide",
            &format!("#!/bin/sh\n[ \"$2\" = list ] || exit {status}\necho '{{\"ok\":true,\"result\":{{\"environments\":[]}}}}'\n"),
        );
        let owner = StreamOwner::new(Kind::PairingLink, &["link", "ok"])
            .with("masked", json!(masked_link()));
        let Paired::Unconfirmed(error) = pair(&place, &owner, "work") else {
            panic!("{status}")
        };
        assert_eq!(error.code, "orca_result_unknown");
    }
    // No link of Orca has a space, so this one was not given to it.
    let place = Place::new();
    place.program("orca-ide", ORCA);
    let owner = StreamOwner::new(Kind::PairingLink, &["link", "ok"])
        .with("masked", json!(vec![b' ' ^ 0xa5; 32]));
    assert!(matches!(
        pair(&place, &owner, "work"),
        Paired::NotAdded(orca::Failed::Unclear)
    ));
    assert!(!place.path("added").exists());
}

#[test]
fn no_link_is_issued_if_orca_cannot_take_it() {
    let place = Place::new();
    place.program("orca-ide", ORCA);
    let code = |paired: Paired| match paired {
        Paired::Unchanged(error) => error.code,
        _ => panic!("something was issued"),
    };
    let owner = StreamOwner::new(Kind::PairingLink, &["link", "ok"]);
    assert_eq!(code(pair(&place, &owner, "two words")), "app_name_invalid");
    assert_eq!(owner.frames().len(), 1, "only the plan was sent");
    let empty = Place::new();
    let owner = StreamOwner::new(Kind::PairingLink, &["link", "ok"]);
    assert_eq!(code(pair(&empty, &owner, "work")), "orca_unavailable");
    assert_eq!(owner.frames().len(), 1);
    let owner = StreamOwner::new(Kind::PairingLink, &["link", "error:internal"]);
    assert!(matches!(pair(&place, &owner, "work"), Paired::Unknown(_)));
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

#[test]
fn a_server_of_orca_is_followed_by_its_id_and_not_by_its_name() {
    let place = Place::new();
    let orca = Orca::at(place.program("orca-ide", ORCA));
    let put = |servers: &[Server], mode: &str| {
        let rows = servers
            .iter()
            .map(|one| json!({"id":one.id,"name":one.name}));
        place.write("servers", &Value::from_iter(rows).to_string());
        place.write("mode", &json!(mode).to_string());
        place.write("asked", "");
    };
    let noted = recorded("a", "work");
    // The user renamed it and gave its name to another one, or does so during the call.
    let swapped = [server("a", "other"), server("b", "work")];
    let same_name = [server("a", "work"), server("b", "work")];
    for (servers, mode) in [(&swapped, ""), (&swapped, "swap"), (&same_name, "")] {
        put(servers, mode);
        assert_eq!(orca.reach(&noted), Reach::Connected);
        assert_eq!(place.read("asked"), "a\n");
        put(servers, mode);
        assert_eq!(orca.remove(&noted), Ok(()));
        let left: Vec<_> = orca
            .servers()
            .unwrap()
            .into_iter()
            .map(|one| one.id)
            .collect();
        assert_eq!(left, ["b"], "{mode}");
        assert_eq!(orca.remove(&noted), Ok(()));
    }
    for (mode, expected) in [
        ("remote_runtime_unavailable", Reach::Unreachable),
        ("unauthorized", Reach::Refused),
        // An answer about Orca here, one that says so in another place, and a server that went.
        ("local", Reach::Unknown),
        ("elsewhere", Reach::Unknown),
        ("gone-meanwhile", Reach::Unknown),
    ] {
        put(&swapped, mode);
        assert_eq!(orca.reach(&noted), expected, "{mode}");
    }
    // Once this one is gone, its ID would mean the other one.
    let ambiguous = [server("a", "work"), server("b", "a")];
    put(&ambiguous, "");
    assert_eq!(orca.reach(&noted), Reach::Unknown);
    assert_eq!(place.read("asked"), "");
    assert_eq!(orca.remove(&noted), Err(orca::Failed::Unclear));
    assert_eq!(orca.servers().unwrap(), ambiguous);
}

#[test]
fn the_limit_holds_for_the_input_too() {
    let input = crate::protected::Secret::new(vec![b'x'; 1 << 20]);
    let mut deaf = Command::new("sleep");
    deaf.arg("30");
    let started = Instant::now();
    let limit = Duration::from_millis(300);
    let ran = super::tool::run(&mut deaf, Some(&input), limit, super::tool::After::EndGroup);
    assert!(matches!(ran, Err(super::tool::Failure::TimedOut)));
    assert!(started.elapsed() < Duration::from_secs(10));
    // One that reads gets all of it, and too much output is cut.
    let mut count = Command::new("sh");
    count.args(["-c", "tee /dev/stderr | wc -c"]);
    let ran = super::tool::run(
        &mut count,
        Some(&input),
        Duration::from_secs(20),
        super::tool::After::EndGroup,
    );
    let Ok(ran) = ran else { panic!() };
    assert_eq!(ran.text().trim(), (1 << 20).to_string());
    assert_eq!(ran.errors().len(), 256 * 1024);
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
            (Id::Running, Unknown),
            (Id::KeyAccepted, Unknown),
            (Id::AddressReachable, Unknown),
            (Id::YardKnown, Unknown),
            (Id::ProjectsVisible, Unknown),
            (Id::NoOldEntry, Unknown),
        ]
    );
    assert_eq!(nothing[1].repair, None);
    let nothing = checks::orca(&OrcaFacts::default());
    assert!(nothing.iter().all(|check| check.answer == Unknown));
    // The list alone proves no login.
    let place = Place::new();
    let route = route(&place);
    let linked = Ok(linked(
        Some(&route),
        json!([machine("m", "new", "OWN")]),
        None,
    ));
    let listed = Listed {
        computers: vec![(PRINT.into(), "active".into())],
        complete: true,
    };
    let mut facts = HerdrFacts {
        listed: Some(&listed),
        route: Some(&route),
        linked: Some(&linked),
        projects: Some(true),
        running: Running::Yes,
        ..Default::default()
    };
    let checks = checks::herdr(&facts);
    assert!(checks[1..3].iter().all(|check| check.answer == Unknown));
    let login = Ok(accepted("new"));
    facts.login = Some(&login);
    let checks = checks::herdr(&facts);
    assert!(checks.iter().all(|check| check.answer == Passed));
    facts.projects = None;
    assert_eq!(checks::herdr(&facts)[4].answer, Unknown);
    facts.projects = Some(false);
    let projects = checks::herdr(&facts).remove(4);
    assert_eq!(projects.repair, Some(Repair::RefreshProjects));
}

#[test]
fn each_cause_of_a_refused_way_has_its_own_repair() {
    let place = Place::new();
    let route = route(&place);
    let linked = Ok(Linked::Absent);
    for (status, login, at, repair) in [
        ("stale", Login::KeyRefused, 1, Some(Repair::Reconcile)),
        ("changed", Login::KeyRefused, 1, Some(Repair::AllowComputer)),
        ("active", Login::KeyRefused, 1, None),
        ("", Login::KeyRefused, 1, Some(Repair::AllowComputer)),
        ("active", Login::Unreachable, 2, Some(Repair::Connect)),
        ("active", Login::OtherHostKey, 2, Some(Repair::Connect)),
        ("active", Login::ServerFailed, 2, Some(Repair::Reconnect)),
        ("active", Login::YardClosed, 2, Some(Repair::RestartYard)),
        ("active", accepted("new"), 3, Some(Repair::Connect)),
    ] {
        let computers = vec![(PRINT.to_owned(), status.to_owned())];
        let listed = Listed {
            computers: if status.is_empty() { vec![] } else { computers },
            complete: true,
        };
        let login = Ok(login);
        let checks = checks::herdr(&HerdrFacts {
            running: Running::Yes,
            listed: Some(&listed),
            route: Some(&route),
            login: Some(&login),
            linked: Some(&linked),
            ..Default::default()
        });
        assert_eq!(checks[at].answer, Answer::Failed, "{status} {login:?}");
        assert_eq!(checks[at].repair, repair, "{status} {login:?}");
        assert!(checks[at].cause.is_some());
        assert_eq!(checks[at].other, None);
    }
}

/// What `ssh` said in the trials and to two real servers, up to the check with its repairs.
#[test]
fn only_a_connection_that_the_yard_may_have_closed_offers_a_restart() {
    let place = Place::new();
    let direct = route(&place);
    let through = Some(Through {
        connection: "saved-1".into(),
        destination: "dev@127.0.0.1:2200".into(),
        host_key: HOST_KEY.into(),
    });
    let yard = yard("other", "two", &["two"]);
    let agent = key(Holder::Agent);
    let over = place
        .routes()
        .put(&yard, &endpoint(2222), &agent, through)
        .unwrap();
    let host = |route: &Route| format!("{}-key", route.via().rsplit(' ').next().unwrap());
    let changed = |host: &str| {
        format!("@@@@@@@@\r\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\r\nHost key for {host} has changed and you have requested strict checking.\r\nHost key verification failed.\r\n")
    };
    let ends = "Connection closed by UNKNOWN port 65535\r\n";
    let denied = "dev@127.0.0.1: Permission denied (publickey).\r\n";
    let hop = |text: &str| format!("{text}{ends}");
    use Repair::{Connect, Reconnect, RestartYard};
    let server = || (Login::ServerFailed, Some(Reconnect), None, Some(Reconnect));
    let ambiguous = || (Login::Closed, Some(Reconnect), Some(RestartYard), None);
    let yard_closed = || (Login::YardClosed, Some(RestartYard), None, None);
    let again = |login| (login, Some(Connect), None, Some(Connect));
    let nothing = |login| (login, None, None, None);
    for (route, text, (expected, repair, other, after)) in [
        // The first connection has failed.
        (&over, hop(&changed("veranda-stored-saved-1")), server()),
        (
            &over,
            hop("No ED25519 host key is known for veranda-stored-saved-1 and you have requested strict checking.\r\nHost key verification failed.\r\n"),
            server(),
        ),
        (
            &over,
            hop("ssh: connect to host 127.0.0.1 port 2200: Connection refused\r\n"),
            server(),
        ),
        (
            &over,
            hop("ssh: Could not resolve hostname example.test: Name or service not known\r\n"),
            server(),
        ),
        (&over, hop(denied), server()),
        (
            &over,
            hop("Connection closed by 127.0.0.1 port 2200\r\n"),
            server(),
        ),
        (
            &over,
            hop("Connection reset by 127.0.0.1 port 2200\r\n"),
            server(),
        ),
        (
            &over,
            hop("channel 0: open failed: administratively prohibited: open failed\r\nstdio forwarding failed\r\n"),
            server(),
        ),
        // Nothing says where it ended.
        (&over, ends.into(), ambiguous()),
        (&over, hop("something new\r\n"), ambiguous()),
        (
            &direct,
            "Connection closed by 127.0.0.1 port 2222\r\n".into(),
            yard_closed(),
        ),
        (
            &over,
            hop("channel 0: open failed: connect failed: Connection refused\r\nstdio forwarding failed\r\n"),
            again(Login::Unreachable),
        ),
        (
            &direct,
            "ssh: connect to host 127.0.0.1 port 2222: Connection refused\r\n".into(),
            again(Login::Unreachable),
        ),
        (&over, changed(&host(&over)), again(Login::OtherHostKey)),
        (&direct, changed(&host(&direct)), again(Login::OtherHostKey)),
        (&over, denied.into(), nothing(Login::KeyRefused)),
        (&direct, denied.into(), nothing(Login::KeyRefused)),
        // Not over a server, where the yard has no port of its own in the words of `ssh`.
        (
            &over,
            "Connection closed by 127.0.0.1 port 2222\r\n".into(),
            nothing(Login::Unknown),
        ),
        (
            &direct,
            "kex_exchange_identification: read: Connection reset by peer\r\nConnection reset by 127.0.0.1 port 2222\r\n".into(),
            nothing(Login::Unknown),
        ),
    ] {
        let ssh = format!("#!/bin/sh\nprintf '%s' '{text}' >&2\nexit 255\n");
        let ssh = Command::new(place.program("ssh-stub", &ssh));
        let login = route.login_by(ssh, Duration::from_secs(5));
        assert_eq!(login, Ok(expected), "{text}");
        for (running, restarted) in [
            (Running::Yes, false),
            (Running::Yes, true),
            (Running::AppOff, false),
            (Running::AppOff, true),
            (Running::YardStopped, false),
        ] {
            let check = checks::herdr(&HerdrFacts {
                running,
                restarted,
                route: Some(route),
                login: Some(&login),
                ..Default::default()
            })
            .remove(2);
            let hidden = match running {
                Running::YardStopped => true,
                // Preparing the way again would start the app.
                Running::AppOff => repair == Some(Connect),
                _ => false,
            };
            let wanted = match (hidden, restarted) {
                (true, _) => (&None, &None),
                (_, true) => (&after, &None),
                _ => (&repair, &other),
            };
            assert_eq!((&check.repair, &check.other), wanted, "{running:?} {text}");
            let cause = check.cause.unwrap_or_default();
            // Only a yard that closed the connection itself is blamed alone.
            let (yard, forbids) = (
                cause.contains("turned off inside the yard"),
                cause.contains("the server does not allow"),
            );
            let closed = restarted && matches!(login, Ok(Login::Closed));
            let own = restarted && matches!(login, Ok(Login::YardClosed));
            assert_eq!((yard, forbids), (closed || own, closed), "{cause}");
        }
    }
}

#[test]
fn another_key_is_offered_if_the_agent_lacks_that_of_the_way_and_is_never_taken_by_itself() {
    let place = Place::new();
    // The way was made with a key in a file that needs a passphrase, while an agent had it.
    fs::create_dir(place.path("ssh")).unwrap();
    let private = place.path("ssh/id_ed25519");
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "invented", "-C", "x", "-f"])
        .arg(&private)
        .status();
    assert!(made.unwrap().success());
    let line = place.read("ssh/id_ed25519.pub");
    let own = line.split(' ').take(2).collect::<Vec<_>>().join(" ");
    let (ssh, veranda) = (place.path("ssh"), place.path("found"));
    let listing = |keys: &[&str], code: i32| {
        let mut command = Command::new("sh");
        command.args(["-c", &format!("printf '{}'; exit {code}", keys.join("\\n"))]);
        command
    };
    let find = |keys: &[&str], code| Keys::from(&veranda, Some(&ssh), listing(keys, code));
    let before = find(&[&own], 0);
    let own_key = before.keys[0].clone();
    assert_eq!(own_key.holder, Holder::File(private));
    let yard = yard("work", "one", &["one"]);
    let route = place
        .routes()
        .put(&yard, &endpoint(2222), &own_key, None)
        .unwrap();
    let linked = Ok(Linked::Absent);
    let check = |keys: &Keys, status: &str, running, login: Option<Login>| {
        let listed = Listed {
            computers: vec![(own_key.fingerprint.clone(), status.into())],
            complete: true,
        };
        let login = login.map(Ok);
        checks::herdr(&HerdrFacts {
            running,
            keys: Some(keys),
            listed: Some(&listed),
            route: Some(&route),
            login: login.as_ref(),
            linked: Some(&linked),
            ..Default::default()
        })
    };
    let refused = || Some(Login::KeyRefused);
    let connects = |checks: &[checks::Check]| {
        let mut repairs = checks.iter().map(|check| &check.repair);
        repairs.any(|repair| *repair == Some(Repair::Connect))
    };

    // The new agent has another key. The file is still there.
    let keys = find(&[KEY], 0);
    assert!(keys.has(route.fingerprint()));
    let other = Some(Repair::UseKey(key(Holder::Agent)));
    for running in [Running::Yes, Running::AppOff] {
        let check = check(&keys, "active", running, refused()).remove(1);
        assert_eq!((check.answer, &check.repair), (Answer::Failed, &other));
    }
    // What the yard itself says about a key that is here comes first.
    let stale = check(&keys, "stale", Running::Yes, refused());
    assert_eq!(stale[1].repair, Some(Repair::Reconcile));
    let stopped = check(&keys, "active", Running::YardStopped, refused());
    assert_eq!(stopped[1].repair, None);
    // The agent has both, or only the current one: that is never offered.
    for lines in [&[KEY, &own][..], &[&own]] {
        let checks = check(&find(lines, 0), "active", Running::Yes, refused());
        assert_eq!(checks[1].repair, None);
    }
    // Nothing else can be used: a file may need a passphrase, except the key that Veranda made.
    let elsewhere = place.path("elsewhere");
    let file = place.write("elsewhere/id_ed25519", "x");
    place.write("elsewhere/id_ed25519.pub", KEY);
    let only_file = Keys::from(&veranda, Some(&elsewhere), listing(&[], 1));
    assert_eq!(only_file.keys[0].holder, Holder::File(file));
    let checks = check(&only_file, "active", Running::Yes, refused());
    assert_eq!(checks[1].repair, None);
    // Nor can a key be let in that is not found. Another one is made only by the button that says so.
    for status in ["other", "changed"] {
        let gone = check(&only_file, status, Running::Yes, refused());
        assert_eq!(gone[1].repair, Some(Repair::CreateKey));
        assert_eq!(gone[1].cause, Some(checks::KEY_NOT_FOUND));
    }
    let here = check(&find(&[&own], 0), "other", Running::Yes, refused());
    assert_eq!(here[1].repair, Some(Repair::AllowComputer));
    let made = keys::create(&veranda).unwrap();
    let checks = check(&find(&[], 1), "active", Running::Yes, refused());
    assert_eq!(checks[1].repair, Some(Repair::UseKey(made)));

    // No answer, or one that is not read whole, does not show that the agent lacks the key.
    let many = vec![KEY; 33];
    for (keys, words) in [
        (find(&[], 2), "did not answer"),
        (find(&many, 0), "more keys"),
    ] {
        let check = check(&keys, "active", Running::Yes, refused()).remove(1);
        assert_eq!((check.answer, check.repair), (Answer::Failed, None));
        let cause = check.cause.unwrap();
        assert!(cause.contains("could not use") && cause.contains(words));
        assert!(!cause.contains("does not have it"), "{cause}");
    }
    assert_eq!(find(&vec![KEY; 32], 0).agent, Agent::Ready);

    // Without the file Veranda does not find the key at all, so it cannot prepare the way again.
    let gone = |lines: &[&str], code| Keys::from(&place.path("no"), None, listing(lines, code));
    for login in [None, Some(Login::Unreachable), Some(Login::OtherHostKey)] {
        let checks = check(&gone(&[KEY], 0), "active", Running::Yes, login.clone());
        assert_eq!(checks[1].repair, other);
        assert!(!connects(&checks));
        let checks = check(&gone(&[], 2), "active", Running::Yes, login.clone());
        assert_eq!(
            (checks[1].answer, &checks[1].repair),
            (Answer::Unknown, &None)
        );
        assert!(!connects(&checks));
        assert!(connects(&check(&keys, "active", Running::Yes, login)));
    }
    let login = Some(accepted("new"));
    let checks = check(&gone(&[KEY], 0), "active", Running::Yes, login);
    assert_eq!(checks[1].answer, Answer::Passed);
    assert!(connects(&checks));
}

#[test]
fn a_yard_that_could_not_be_started_may_be_gone() {
    // The shape of the only answer that a deleted yard gives to `start`.
    let refused = |code: &str| NativeError::new(code, "Subyard could not complete the request.");
    let (gone, stale) = (refused("owner_request_failed"), refused("plan_stale"));
    for (error, other) in [
        (None, None),
        (Some(&stale), None),
        (Some(&gone), Some(Repair::Refresh)),
    ] {
        for running in [Running::YardStopped, Running::Yes] {
            let stopped = running == Running::YardStopped;
            let herdr = checks::herdr(&HerdrFacts {
                running,
                start_refused: error,
                ..Default::default()
            });
            let orca = checks::orca(&OrcaFacts {
                running,
                start_refused: error,
                ..Default::default()
            });
            for checks in [herdr, orca] {
                assert_eq!(checks[0].repair, stopped.then_some(Repair::StartYard));
                assert_eq!(checks[0].other, other.clone().filter(|_| stopped));
            }
        }
    }
}

#[test]
fn a_server_of_an_earlier_yard_is_named_with_its_removal() {
    let server = |id: &str| Server {
        id: id.into(),
        name: "work".into(),
    };
    let (servers, own, known) = (
        Ok(vec![server("e1"), server("e2")]),
        recorded("e2", "work"),
        [recorded("e1", "before")],
    );
    let earlier = EarlierServers {
        servers: known.into(),
        complete: true,
    };
    let mut facts = OrcaFacts {
        running: Running::Yes,
        start_refused: None,
        port: Some(true),
        own: Some(&own),
        earlier: Some(&earlier),
        servers: Some(&servers),
        reach: Some(Reach::Connected),
        projects: Some(true),
    };
    let checks = checks::orca(&facts);
    let removal = Repair::RemoveServer(recorded("e1", "before"));
    assert_eq!(checks[4].repair, Some(removal));
    // Named as Orca shows it now.
    assert_eq!(checks[4].entry.as_deref(), Some("work"));
    assert!(checks[..4]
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
        assert_eq!(checks::orca(&facts)[2].answer, answer, "{reach:?}");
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
        // The first key is right, and `ssh-keygen` reads only that one.
        (
            "/ssh/hostKey",
            json!(format!(
                "{}\n* {OTHER}",
                answer["ssh"]["hostKey"].as_str().unwrap()
            )),
        ),
    ] {
        let mut wrong = answer.clone();
        *wrong.pointer_mut(place).unwrap() = value;
        assert!(read(wrong, "default").is_err(), "{place}");
    }
}

#[test]
fn a_key_that_is_not_listed_is_offered_also_on_the_own_host() {
    let mut keys = Keys {
        agent: Agent::Ready,
        keys: vec![key(Holder::Agent)],
        made: None,
    };
    let listed = Listed {
        computers: vec![],
        complete: true,
    };
    let check = checks::herdr(&HerdrFacts {
        keys: Some(&keys),
        listed: Some(&listed),
        ..Default::default()
    })
    .remove(1);
    assert_eq!(check.answer, Answer::Failed);
    assert_eq!(check.repair, Some(Repair::AllowComputer));
    keys.keys.clear();
    for (keys, repair) in [(Some(&keys), Some(Repair::CreateKey)), (None, None)] {
        let facts = HerdrFacts {
            keys,
            ..Default::default()
        };
        assert_eq!(checks::herdr(&facts)[1].repair, repair);
    }
}

#[test]
fn what_runs_is_read_from_the_resources_of_the_contract() {
    let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    let list = read(include_str!(
        "../../../contract/yard-rpc/v1/fixtures/resource-list.json"
    ));
    let list = &list["result"];
    let resources = list["resources"].as_array().unwrap();
    let all = |yard: Option<bool>| -> Vec<Running> {
        let states = resources.iter().map(|resource| resource["state"].as_str());
        states.map(|state| Running::of(yard, state)).collect()
    };
    let running = list["running"].as_bool();
    use Running::*;
    assert_eq!(all(running), [Yes, AppOff, Unknown]);
    assert_eq!(all(running.map(|yes| !yes)), [YardStopped; 3]);
    assert_eq!(all(None), [Unknown; 3]);
    // The words that the fixture does not have.
    for (word, expected) in [("down", AppOff), ("unknown", Unknown), ("later", Unknown)] {
        assert_eq!(Running::of(running, Some(word)), expected);
    }
}

#[test]
fn what_does_not_run_comes_first_and_is_started_before_anything_else() {
    let place = Place::new();
    let route = route(&place);
    let linked = Ok(Linked::Absent);
    let servers = Ok(vec![]);
    for (running, login, start) in [
        (Running::YardStopped, Login::Unreachable, Repair::StartYard),
        (Running::YardStopped, Login::Closed, Repair::StartYard),
        (Running::AppOff, accepted("new"), Repair::StartApp),
    ] {
        let login = Ok(login);
        let herdr = checks::herdr(&HerdrFacts {
            running,
            route: Some(&route),
            login: Some(&login),
            linked: Some(&linked),
            ..Default::default()
        });
        let orca = checks::orca(&OrcaFacts {
            running,
            port: Some(false),
            servers: Some(&servers),
            ..Default::default()
        });
        for checks in [herdr, orca] {
            assert_eq!(checks[0].answer, Answer::Failed);
            assert_eq!(checks[0].repair, Some(start.clone()));
            for check in &checks[1..] {
                assert_ne!(check.answer, Answer::Failed, "{running:?} {check:?}");
                assert_eq!((&check.repair, &check.other), (&None, &None));
            }
        }
    }
    // A refused key is one also while the app is off.
    let off = checks::herdr(&HerdrFacts {
        running: Running::AppOff,
        route: Some(&route),
        login: Some(&Ok(Login::KeyRefused)),
        ..Default::default()
    });
    assert_eq!(off[1].repair, Some(Repair::AllowComputer));
}

/// Nothing of this module names a file of the user's SSH configuration.
#[test]
fn the_paths_of_the_module_stay_in_its_directory() {
    let place = Place::new();
    let route = route(&place);
    assert_eq!(
        names(&place, "apps"),
        ["connections.lock", "host-example-owner"]
    );
    assert_eq!(names(&place, &folder("one"))[2], "ssh_config");
    assert_eq!(fs::read_dir(&place.0).unwrap().count(), 1);
    assert!(Path::new(route.via().split(' ').nth(2).unwrap()).starts_with(&place.0));
}

#[test]
fn the_list_of_the_yard_decides_about_a_key() {
    let fixture = include_str!("../../../contract/yard-rpc/v1/fixtures/access-list.json");
    let answer: Value = serde_json::from_str(fixture).unwrap();
    let mut list = answer["result"].clone();
    let listed = |list: &Value| {
        let access: crate::access::Access = serde_json::from_value(list.clone()).unwrap();
        Listed::of(&access)
    };
    let print = |place: usize| list["computers"][place]["fingerprint"].as_str().unwrap();
    let now = listed(&list);
    assert_eq!(now.access(print(0)), Access::Active);
    assert_eq!(now.access(print(1)), Access::Stale);
    // The yard accepts one more key that the list leaves out.
    assert_eq!(now.access("SHA256:other"), Access::Unknown);
    list["otherKeys"] = json!(0);
    assert_eq!(listed(&list).access("SHA256:other"), Access::NotListed);
}
