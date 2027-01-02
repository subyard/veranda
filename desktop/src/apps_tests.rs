use super::*;
use crate::model::tests::fleet;
use serde_json::{json, Value};
use veranda_lib::connect::checks::HerdrFacts;
use veranda_lib::connect::keys::{Agent, ComputerKey, Holder, Keys, Listed};
use veranda_lib::local_fleet::NativeError;
use veranda_lib::vocabulary::CONTRACT_REVISION;
use Answer::{Failed, Passed, Unknown as Open, Waiting};
use CheckState::{Attention, Info, Ok as Good, Unknown};

const MINE: &str = "SHA256:ZkAslGjFiUHdGf/WUL8rQvkib4PTvQatUV0OUQSncCA";

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> Part<T> {
    Part::Read(serde_json::from_value(value.clone()).unwrap())
}
fn unavailable<T>(function: Function) -> Part<T> {
    let old = Subyard::new("0.43.0", CONTRACT_REVISION, vec![]);
    Part::Unavailable(old.offers(function).unwrap_err())
}
fn failed<T>() -> Part<T> {
    Part::Failed(NativeError::new("incus_disconnected", "No answer."))
}
fn machine() -> Value {
    json!({
        "profile": "herdr", "name": "herdr", "command": "herdr", "title": "Herdr remote core",
        "selected": true, "state": "up", "bringUp": "up", "shutdown": "down",
        "plannable": ["up", "sync", "down"],
        "client": {"kind": "ssh-machine", "name": "atlas-web"}
    })
}
fn pairing() -> Value {
    json!({
        "profile": "orca", "name": "orca", "command": "orca", "title": "Orca remote server",
        "selected": true, "state": "up", "bringUp": "up", "shutdown": "down",
        "plannable": ["up", "down"],
        "client": {
            "kind": "pairing-link", "verb": "pair",
            "endpoint": {"host": "100.64.0.10", "port": 6768, "route": "tailscale"}
        }
    })
}

/// Nothing but the clock makes a time, so they are taken one after another.
fn times() -> Vec<(Instant, ReadStart)> {
    let mut times = vec![];
    for _ in 0..12 {
        let last = Instant::now();
        while Instant::now() == last {}
        times.push((Instant::now(), ReadStart::before(|| ()).0));
    }
    times
}

/// All that a page is made of, in the wire form; the default is that everything is well.
struct Yard {
    connection: Option<&'static str>,
    yard: LocalYard,
    /// Times in their order; the list of the apps is read at 0.
    times: Vec<(Instant, ReadStart)>,
    seen: i64,
    ended: Option<i64>,
    checked: i64,
    asked: Asked,
    operation: Option<(&'static str, Vec<String>)>,
    running: bool,
    resources: Vec<Value>,
    readiness: Value,
    access: Value,
    tools: Value,
    settings: Value,
    installed: Installed,
    connections: Connections,
}
impl Yard {
    fn new(resources: &[Value]) -> Self {
        let mut yard = fleet(None).owner.yards.remove(0);
        yard.name = "web".into();
        yard.kind = "container".into();
        yard.state = "running".into();
        yard.waiting_for_addresses.clear();
        let record = |name: &str| json!({"kind": "resource", "profile": name, "name": name, "state": "ready", "findings": []});
        Self {
            connection: Some("atlas"),
            yard,
            times: times(),
            seen: 1,
            ended: None,
            checked: 1,
            asked: Asked::default(),
            operation: None,
            running: true,
            resources: resources.to_vec(),
            readiness: json!({
                "schemaVersion": 1, "running": true, "freshness": "current",
                "records": [record("herdr"), record("orca")]
            }),
            access: json!({
                "schemaVersion": 1, "yard": "web", "source": "127.0.0.1", "otherKeys": 0,
                "computers": [
                    {"fingerprint": MINE, "type": "ssh-ed25519", "label": "laptop", "status": "active"}
                ]
            }),
            tools: json!({"yard": "web", "selection": {
                "requested": ["lathe"], "effective": ["lathe", "plumb"],
                "allows_coding_tools": true, "suppressed": false
            }}),
            settings: json!([]),
            installed: Installed {
                herdr: Presence::Installed,
                hc: Presence::Installed,
                orca: Presence::Installed,
                vscode: Presence::Installed,
                remote_ssh: Presence::Installed,
            },
            connections: Connections {
                herdr: Link::Connected("atlas-web".into()),
                orca: Link::Connected("atlas-web".into()),
                orca_port: Some(true),
                keys: Some(vec![MINE.into()]),
                ours: true,
                ..Connections::default()
            },
        }
    }
    fn with(resource: Value, change: impl FnOnce(&mut Self)) -> Self {
        let mut yard = Self::new(&[resource]);
        change(&mut yard);
        yard
    }
    fn found(&mut self, ids: &[&str]) {
        let findings: Vec<_> = ids
            .iter()
            .map(|id| {
                json!({"id": id, "reason": "raw", "repair": {"command": "herdr", "arguments": ["up"],"yard":"web"}})
            })
            .collect();
        for record in self.readiness["records"].as_array_mut().unwrap() {
            record["state"] = json!("drift");
            record["findings"] = json!(findings);
        }
    }
    fn apps(&self) -> YardApps {
        YardApps {
            host: "atlas".into(),
            subyard: Subyard::new(
                "0.43.0",
                CONTRACT_REVISION,
                [Function::Changes, Function::YardChecks]
                    .into_iter()
                    .flat_map(|f| f.needs())
                    .map(|c| c.as_str().into())
                    .collect(),
            ),
            connection: self.connection.map(Into::into),
            yard: Some(self.yard.key()),
            read: self.at(0).1,
            resources: read(&json!({
                "schemaVersion": 1, "yardName": "web", "running": self.running,
                "resources": self.resources
            })),
            tools: read(&self.tools),
            access: read(&self.access),
        }
    }
    fn at(&self, time: i64) -> (Instant, ReadStart) {
        self.times[usize::try_from(time + 2).unwrap()]
    }
    fn runs(&mut self, command: &'static str, arguments: &[&str]) {
        let arguments = arguments.iter().map(|word| (*word).into()).collect();
        self.operation = Some((command, arguments));
    }
    fn page_of(&self, apps: &YardApps, readiness: Option<&Part<Readiness>>) -> Page {
        self.answer(apps, readiness).unwrap()
    }
    fn answer(&self, apps: &YardApps, readiness: Option<&Part<Readiness>>) -> Option<Page> {
        page(&Facts {
            connection: self.connection,
            yard: &self.yard,
            seen: self.at(self.seen).1,
            operation: self
                .operation
                .as_ref()
                .map(|(command, arguments)| Running { command, arguments }),
            ended: self.ended.map(|time| self.at(time).0),
            apps,
            readiness,
            checked: self.at(self.checked).1,
            asked: &self.asked,
            settings: Some(&read(&self.settings)),
            installed: &self.installed,
            connections: &self.connections,
        })
    }
    fn page(&self) -> Page {
        self.page_of(&self.apps(), Some(&read(&self.readiness)))
    }
    /// The first app.
    fn row(&self) -> Row {
        self.page().apps.remove(0)
    }
    fn vscode(&self) -> Row {
        self.page().apps.pop().unwrap()
    }
}

fn label(row: &Row) -> Option<&str> {
    row.button.as_ref().map(|button| &*button.label)
}
fn answer(row: &Row, id: &str) -> Option<Answer> {
    let check = row.checks.iter().find(|check| check.id == id);
    check.map(|check| check.answer)
}
/// The command of a plan with its arguments.
fn words(plan: &Plan) -> String {
    format!("{} {}", plan.command(), plan.arguments().join(" "))
}
/// An action in words, a plan with its command.
fn does(action: &Action) -> String {
    match action {
        Action::Plan(plan) => words(plan),
        other => format!("{other:?}"),
    }
}

type Change = fn(&mut Yard);
/// The label of a button and what it does.
type Shown = (&'static str, &'static str);

/// The table of `docs/tasks/design/apps.md`: change, sentence, state, button and its action.
#[test]
fn each_state_of_herdr_has_its_sentence_and_button() {
    let cases: Vec<(Change, &str, CheckState, Option<Shown>)> = vec![
        (
            |yard| {
                yard.yard.kind = "vm".into();
                yard.resources[0]["unsupported"] = json!([{"code": "yard-kind", "text": "raw"}]);
            },
            "Herdr works with container yards only.",
            Info,
            None,
        ),
        (
            |yard| {
                yard.yard.state = "stopped".into();
                yard.running = false;
                yard.resources[0]["state"] = json!("unknown");
            },
            "Start the yard to see its apps.",
            Unknown,
            Some(("Start yard", "start ")),
        ),
        (
            |yard| yard.yard.waiting_for_addresses = vec!["ipv4".into()],
            "The yard is starting…",
            Info,
            None,
        ),
        (
            |yard| yard.yard.state = "not_created".into(),
            "This yard is not created yet.",
            Info,
            None,
        ),
        (
            |yard| yard.resources[0]["selected"] = json!(false),
            "Not set up in this yard.",
            Info,
            None,
        ),
        (
            |yard| {
                yard.resources[0]["selected"] = json!(false);
                yard.runs("herdr", &["up"]);
            },
            "Setting up Herdr in this yard…",
            Info,
            Some(("Details", "ShowOperation")),
        ),
        (
            |yard| yard.runs("herdr", &["down"]),
            "Turning Herdr off in this yard…",
            Info,
            Some(("Details", "ShowOperation")),
        ),
        (
            |yard| yard.resources[0]["state"] = json!("down"),
            "Not running in this yard.",
            Info,
            None,
        ),
        (
            |yard| {
                yard.resources[0]["state"] = json!("down");
                yard.found(&["core-stopped"]);
            },
            "Herdr stopped by itself.",
            Attention,
            Some(("Start Herdr", "herdr up")),
        ),
        (
            |yard| {
                yard.resources[0]["state"] = json!("down");
                yard.readiness["freshness"] = json!("outdated");
            },
            "Not running in this yard.",
            Info,
            None,
        ),
        (
            |yard| yard.resources[0]["state"] = json!("absent"),
            "Not running in this yard.",
            Info,
            None,
        ),
        (
            |yard| yard.found(&["linger"]),
            "Herdr stops when the last session ends.",
            Attention,
            Some(("Repair", "herdr up")),
        ),
        (
            |yard| yard.found(&["registration"]),
            "Herdr does not know all projects of this yard.",
            Attention,
            Some(("Refresh projects", "herdr sync")),
        ),
        (
            |yard| {
                yard.installed.herdr = Presence::NotFound;
                yard.installed.hc = Presence::NotFound;
            },
            "Ready in this yard. Herdr was not found on this computer.",
            Attention,
            Some(("Get Herdr", "Get(\"https://herdr.dev\")")),
        ),
        (
            |yard| yard.connections.herdr = Link::NotConnected,
            "Ready in this yard. Not connected to Herdr on this computer yet.",
            Attention,
            Some(("Connect", "Do(Connect(Herdr))")),
        ),
        (
            |yard| yard.connections.herdr = Link::Unknown,
            "Ready in this yard. Veranda cannot tell whether Herdr on this computer is connected.",
            Unknown,
            None,
        ),
        (
            |yard| yard.access["computers"] = json!([]),
            "The key of this computer is missing in this yard.",
            Attention,
            Some(("Allow computer…", "Do(Allow)")),
        ),
        (
            |_| {},
            "Connected as “atlas-web” · 1 project.",
            Good,
            Some(("Open Herdr", "Do(Open(Herdr))")),
        ),
        (
            |yard| yard.yard.projects.clear(),
            "Connected as “atlas-web” · no projects yet.",
            Good,
            Some(("Open Herdr", "Do(Open(Herdr))")),
        ),
        (
            |yard| yard.resources[0]["state"] = json!("unknown"),
            UNKNOWN,
            Unknown,
            None,
        ),
        (
            |yard| yard.resources[0]["state"] = json!("later"),
            UNKNOWN,
            Unknown,
            None,
        ),
        (
            |yard| {
                yard.resources[0].as_object_mut().unwrap().remove("state");
            },
            UNKNOWN,
            Unknown,
            None,
        ),
        (
            |yard| yard.resources[0]["client"]["kind"] = json!("later"),
            UNKNOWN,
            Unknown,
            None,
        ),
    ];
    for (change, sentence, state, button) in cases {
        let row = Yard::with(machine(), change).row();
        assert_eq!((&*row.sentence, row.state), (sentence, state));
        let shown = row.button.as_ref();
        let shown = shown.map(|button| (button.label.clone(), does(&button.action)));
        let button = button.map(|(label, action)| (label.into(), action.into()));
        assert_eq!(shown, button, "{sentence}");
        assert_eq!(row.name, "Herdr");
        assert!(!format!("{row:?}").contains("raw"), "{sentence}");
    }
}

#[test]
fn orca_says_first_what_blocks_the_way_to_it() {
    let cases: Vec<(Change, &str, Option<&str>)> = vec![
        (
            |yard| yard.resources[0]["client"]["endpoint"]["route"] = json!("loopback"),
            "Orca connects only through Tailscale.",
            None,
        ),
        (
            |yard| {
                yard.connections.orca_port = Some(false);
                yard.connections.orca = Link::NotConnected;
            },
            "Port 6768 of the server does not answer this computer. The rules of Tailscale may block it.",
            None,
        ),
        (
            |yard| yard.connections.orca = Link::NotConnected,
            "Ready in this yard. Not connected to Orca on this computer yet.",
            Some("Connect"),
        ),
        (
            |_| {},
            "Paired with Orca on this computer · 1 project.",
            Some("Open Orca"),
        ),
    ];
    for (change, sentence, button) in cases {
        let row = Yard::with(pairing(), change).row();
        assert_eq!((&*row.sentence, label(&row)), (sentence, button));
        assert_eq!(answer(&row, "key"), None, "Orca uses no key");
    }
}

#[test]
fn vs_code_needs_itself_its_extension_and_the_key() {
    let cases: Vec<(Change, &str, CheckState, Option<&str>)> = vec![
        (
            |yard| yard.yard.state = "stopped".into(),
            STOPPED,
            Unknown,
            Some("Start yard"),
        ),
        (
            |yard| yard.installed.vscode = Presence::NotFound,
            "VS Code was not found on this computer.",
            Attention,
            Some("Get VS Code"),
        ),
        (
            |yard| yard.installed.vscode = Presence::Unknown,
            "Veranda cannot tell whether VS Code is installed on this computer.",
            Unknown,
            None,
        ),
        (
            |yard| yard.installed.remote_ssh = Presence::NotFound,
            "VS Code needs its Remote - SSH extension.",
            Attention,
            Some("Install extension"),
        ),
        (
            |yard| yard.installed.remote_ssh = Presence::Unknown,
            "Veranda cannot tell whether VS Code has its Remote - SSH extension.",
            Unknown,
            None,
        ),
        (
            |yard| yard.access["computers"] = json!([]),
            "The key of this computer is missing in this yard.",
            Attention,
            Some("Allow computer…"),
        ),
        (
            |yard| yard.connections.keys = None,
            "Veranda cannot tell whether the key of this computer is accepted.",
            Unknown,
            Some("Show projects"),
        ),
        (
            |_| {},
            "Ready. Open a project from Overview.",
            Good,
            Some("Show projects"),
        ),
    ];
    for (change, sentence, state, button) in cases {
        let row = Yard::with(machine(), change).vscode();
        assert_eq!(
            (&*row.sentence, row.state, label(&row)),
            (sentence, state, button)
        );
        assert!(row.switch.is_none());
    }
    // The key of a yard on this computer is in no list, so nothing is said about it.
    let here = Yard::with(machine(), |yard| {
        yard.connection = None;
        yard.connections.keys = None;
    });
    assert_eq!(here.vscode().state, Good);
    assert_eq!(answer(&here.vscode(), "key"), None);
    assert_eq!(answer(&here.row(), "key"), None);
}

#[test]
fn the_checks_have_one_order_for_every_app() {
    let ids = |row: &Row| -> Vec<String> {
        let groups: Vec<_> = row.checks.iter().map(|check| check.group as u8).collect();
        assert!(groups.is_sorted(), "{groups:?}");
        row.checks.iter().map(|check| check.id.clone()).collect()
    };
    let page = Yard::new(&[machine(), pairing()]).page();
    assert_eq!(
        ids(&page.apps[0]),
        [
            "installed",
            "running",
            "selected",
            "service",
            "health",
            "key",
            "link",
            "projects"
        ]
    );
    assert_eq!(
        ids(&page.apps[1]),
        [
            "installed",
            "running",
            "selected",
            "service",
            "health",
            "tailscale",
            "port",
            "link",
            "projects"
        ]
    );
    assert_eq!(
        ids(&page.apps[2]),
        ["installed", "extension", "running", "key"]
    );
    let row = Yard::with(machine(), |yard| {
        yard.found(&["registration", "route", "linger"]);
    })
    .row();
    assert_eq!(
        ids(&row),
        [
            "installed",
            "running",
            "selected",
            "service",
            "finding:linger",
            "finding:route",
            "key",
            "finding:registration",
            "link"
        ]
    );
    // The first of them is the sentence, whatever order the host has.
    assert_eq!(row.sentence, "Herdr stops when the last session ends.");
    assert_eq!(row.summary.as_deref(), Some("3 problems found"));
}

#[test]
fn a_check_that_could_not_be_made_is_never_passed() {
    // Nothing was asked and nothing could be read.
    let mut yard = Yard::new(&[machine(), pairing()]);
    yard.installed = Installed::default();
    yard.connections = Connections::default();
    let mut apps = yard.apps();
    apps.access = failed();
    for readiness in [
        None,
        Some(failed()),
        Some(unavailable(Function::YardChecks)),
    ] {
        let page = yard.page_of(&apps, readiness.as_ref());
        for row in &page.apps {
            assert_eq!(row.state, Unknown, "{}", row.name);
            for check in &row.checks {
                // What the list of the services itself says is all that is known.
                let said = ["running", "selected", "service", "tailscale"];
                let passed = said.contains(&&*check.id);
                assert_eq!(check.answer == Passed, passed, "{} {}", row.name, check.id);
                assert!(check.answer != Open || check.cause.is_some());
            }
        }
        assert_eq!(answer(&page.apps[0], "health"), Some(Open));
        let summary = page.apps[0].summary.as_deref();
        assert_eq!(summary, Some("4 checks could not be made"));
    }

    // An old answer, one without this app and one that is unknown are no answers.
    let changes: [Change; 5] = [
        |yard| yard.readiness["freshness"] = json!("stale"),
        |yard| yard.readiness["freshness"] = json!("later"),
        |yard| yard.readiness["records"] = json!([]),
        |yard| yard.readiness["records"][0]["state"] = json!("unknown"),
        |yard| yard.readiness["records"][0]["state"] = json!("later"),
    ];
    for change in changes {
        let row = Yard::with(machine(), change).row();
        assert_eq!(answer(&row, "health"), Some(Open));
        assert_eq!(answer(&row, "projects"), Some(Open));
        assert_eq!(row.state, Unknown);
        assert_eq!(row.summary.as_deref(), Some("2 checks could not be made"));
    }
    // The findings of an old check can be wrong, so they are not shown.
    let row = Yard::with(machine(), |yard| {
        yard.found(&["linger"]);
        yard.readiness["freshness"] = json!("outdated");
    })
    .row();
    assert!(row.checks.iter().all(|check| check.answer != Failed));
}

#[test]
fn the_key_passes_only_if_the_yard_accepts_it_now() {
    let cases: Vec<(Change, Answer)> = vec![
        (|_| {}, Passed),
        (|yard| yard.connections.keys = None, Open),
        (|yard| yard.connections.keys = Some(vec![]), Failed),
        (|yard| yard.access["computers"] = json!([]), Failed),
        (
            |yard| yard.access["computers"][0]["status"] = json!("stale"),
            Failed,
        ),
        (
            |yard| yard.access["computers"][0]["status"] = json!("changed"),
            Open,
        ),
        (
            |yard| yard.access["computers"][0]["status"] = json!("later"),
            Open,
        ),
        // The key can be one of those that the list does not name.
        (
            |yard| {
                yard.access["computers"] = json!([]);
                yard.access["otherKeys"] = json!(1);
            },
            Open,
        ),
        (
            |yard| {
                yard.access["computers"] = json!([]);
                yard.access["omitted"] = json!(1);
            },
            Open,
        ),
    ];
    for (at, (change, expected)) in cases.into_iter().enumerate() {
        let row = Yard::with(machine(), change).row();
        assert_eq!(answer(&row, "key"), Some(expected), "case {at}");
    }
}

#[test]
fn a_later_check_waits_and_a_passed_one_of_the_yard_is_not_listed() {
    let row = Yard::with(machine(), |yard| {
        // A service that runs with a problem of its own is on.
        yard.found(&["linger"]);
        yard.installed.herdr = Presence::NotFound;
    })
    .row();
    assert_eq!(row.switch.as_ref().unwrap().on, Some(true));
    assert_eq!(row.sentence, "Herdr stops when the last session ends.");
    assert_eq!(answer(&row, "finding:linger"), Some(Failed));
    assert_eq!(answer(&row, "link"), Some(Waiting));
    assert_eq!(answer(&row, "projects"), Some(Waiting));
    let listed: Vec<_> = row
        .checks
        .iter()
        .filter(|check| check.listed())
        .map(|check| &*check.id)
        .collect();
    assert_eq!(listed, ["installed", "finding:linger", "key"]);
    // "Not connected yet" is a step and no problem.
    let row = Yard::with(machine(), |yard| {
        yard.connections.herdr = Link::NotConnected
    })
    .row();
    assert_eq!(row.summary.as_deref(), Some("No problems found"));
}

#[test]
fn the_switch_asks_for_the_verbs_that_the_host_names_and_plans() {
    let switch = |change: Change| Yard::with(machine(), change).row().switch.unwrap();
    let on = switch(|_| {});
    assert_eq!(on.on, Some(true));
    assert_eq!(words(&on.change.unwrap()), "herdr down");
    let off = switch(|yard| {
        yard.resources[0]["selected"] = json!(false);
        yard.resources[0]["bringUp"] = json!("enable");
        yard.resources[0]["plannable"] = json!(["enable"]);
    });
    let change = off.change.unwrap();
    assert!(off.on == Some(false) && change.ends().is_none());
    assert_eq!(words(&change), "herdr enable");
    let changes: [Change; 4] = [
        |yard| yard.resources[0]["plannable"] = json!(["up"]),
        |yard| yard.yard.state = "stopped".into(),
        |yard| yard.runs("herdr", &["sync"]),
        |yard| {
            yard.resources[0]["selected"] = json!(false);
            yard.resources[0]["plannable"] = json!(["down"]);
        },
    ];
    for change in changes {
        assert!(switch(change).change.is_err());
    }
    let row = Yard::with(machine(), |yard| {
        yard.resources[0]["state"] = json!("down");
        yard.resources[0]["plannable"] = json!(["down"]);
    })
    .row();
    assert_eq!(row.button, None);
}

#[test]
fn turning_an_app_off_names_the_sessions_that_end() {
    let ends = |resource: Value| -> String {
        let switch = Yard::new(&[resource]).row().switch.unwrap();
        switch.change.unwrap().ends().unwrap().into()
    };
    assert_eq!(
        ends(machine()),
        "This ends all terminal sessions in Herdr in yard web, with the agents that run in them."
    );
    assert_eq!(
        ends(pairing()),
        "This ends all agents and terminals that Orca runs in yard web."
    );
    let mut later = machine();
    later["profile"] = json!("later");
    later["name"] = json!("later");
    later["title"] = json!("Later app");
    assert_eq!(
        ends(later),
        "This ends all sessions of this app in yard web. Subyard says: “Later app”"
    );
}

#[test]
fn the_menu_has_what_an_app_can_do_besides_its_button() {
    let shown = |row: Row| -> Vec<(String, Action)> {
        let menu = row.menu.into_iter();
        menu.map(|item| (item.label, item.action)).collect()
    };
    let phone = |app| {
        let label = "Connect a phone or another computer…".to_owned();
        (label, Action::Do(Do::Device(app)))
    };
    let leave = |app| {
        let label = "Disconnect this computer…".to_owned();
        (label, Action::Do(Do::Disconnect(app)))
    };
    assert_eq!(
        shown(Yard::new(&[machine()]).row()),
        [phone(App::Herdr), leave(App::Herdr)]
    );
    assert_eq!(
        shown(Yard::new(&[pairing()]).row()),
        [phone(App::Orca), leave(App::Orca)]
    );
    let row = Yard::with(machine(), |yard| {
        yard.connections.herdr = Link::Unknown;
        yard.connections.ours = false;
    });
    assert_eq!(shown(row.row()), [phone(App::Herdr)]);
    // A link would lead another device to an address that it cannot reach.
    let mut local = pairing();
    local["client"]["endpoint"]["route"] = json!("loopback");
    let row = Yard::with(local, |yard| yard.connections.orca = Link::Never).row();
    assert_eq!(shown(row), []);
}

fn herdr_facts<'a>(keys: &'a Keys, listed: &'a Listed) -> HerdrFacts<'a> {
    HerdrFacts {
        running: veranda_lib::connect::Running::Yes,
        start_refused: None,
        restarted: false,
        keys: Some(keys),
        listed: Some(listed),
        route: None,
        login: None,
        linked: None,
        refused: None,
        projects: None,
    }
}
fn my_key() -> ComputerKey {
    ComputerKey {
        public: "ssh-ed25519 AAAA".into(),
        fingerprint: MINE.into(),
        holder: Holder::Agent,
        in_agent: true,
    }
}
fn my_keys(keys: Vec<ComputerKey>) -> Keys {
    Keys {
        agent: Agent::Ready,
        keys,
        made: None,
    }
}

#[test]
fn letting_this_computer_in_is_a_part_of_connecting_and_a_missing_key_comes_first() {
    let empty = Listed {
        computers: vec![],
        complete: true,
    };
    let row = |keys: Keys| {
        Yard::with(machine(), |yard| {
            yard.access["computers"] = json!([]);
            yard.connections.herdr = Link::Never;
            yard.connections.ours = false;
            let print = keys.keys.iter().map(|key| key.fingerprint.clone());
            yard.connections.keys = Some(print.collect());
            yard.connections.herdr_checks = connecting::herdr(&herdr_facts(&keys, &empty));
        })
        .row()
    };
    let known = row(my_keys(vec![my_key()]));
    assert_eq!(label(&known), Some("Connect"));
    assert_eq!(
        known.button.unwrap().action,
        Action::Do(Do::Connect(App::Herdr))
    );
    let key = known.checks.iter().find(|check| check.id == "key").unwrap();
    assert_eq!(key.answer, Failed);
    assert_eq!(key.button.as_ref().unwrap().action, Action::Do(Do::Allow));
    let none = row(my_keys(vec![]));
    assert_eq!(none.button.unwrap().action, Action::Do(Do::CreateKey));
}

#[test]
fn a_row_tells_what_is_done_here_and_what_came_of_it() {
    let doing = Yard::with(machine(), |yard| {
        yard.connections.working = Some((App::Herdr, "Connecting…".into()));
    })
    .row();
    assert_eq!((&*doing.sentence, doing.button), ("Connecting…", None));
    let told = |app| {
        Yard::with(machine(), |yard| {
            yard.connections.said = Some((app, "It did not answer.".into()));
        })
        .row()
        .detail
    };
    assert_eq!(told(App::Herdr).as_deref(), Some("It did not answer."));
    assert_ne!(told(App::Orca).as_deref(), Some("It did not answer."));
}

#[test]
fn a_connection_that_nobody_asked_about_is_not_called_connected() {
    let row = |link| Yard::with(machine(), |yard| yard.connections.herdr = link).row();
    let before = row(Link::Unasked);
    assert_eq!(
        before.sentence,
        "Ready in this yard. Veranda connected it to Herdr on this computer before."
    );
    assert_eq!(before.button.unwrap().action, Action::Do(Do::Look));
    let looking = row(Link::Looking);
    assert_eq!((looking.state, looking.button), (Info, None));
}

#[test]
fn a_yard_whose_start_was_refused_can_be_read_again() {
    let row = Yard::with(machine(), |yard| {
        yard.yard.state = "stopped".into();
        yard.running = false;
        yard.resources[0]["state"] = json!("unknown");
        let error = NativeError::new("owner_request_failed", "No.");
        yard.connections.start_refused = Some(error);
    })
    .row();
    assert_eq!(
        row.sentence,
        "The yard could not be started. It may be gone."
    );
    assert_eq!(label(&row), Some("Start yard"));
    assert_eq!(row.other.unwrap().action, Action::CheckAgain);
}

#[test]
fn the_computers_with_access_are_listed_and_one_can_be_taken_out() {
    let mut yard = Yard::new(&[machine()]);
    let other = "SHA256:AAAAjGFiUHdGf/WUL8rQvkib4PTvQatUV0OUQSncCA";
    let list = yard.access["computers"].as_array_mut().unwrap();
    list.push(
        json!({"fingerprint": other, "type": "ssh-ed25519", "label": "phone", "status": "stale"}),
    );
    let page = yard.page();
    let people = page.computers.unwrap();
    assert_eq!(people[0].text, format!("This computer. {MINE}"));
    assert_eq!(
        people[1].text,
        format!("Works only from an earlier address of the host. {other}")
    );
    let plan = people[1].remove.as_ref().unwrap();
    assert_eq!(words(plan), format!("access revoke {other}"));
    assert_eq!(
        plan.fingerprint.as_deref(),
        Some(&*format!("phone · {other}"))
    );
    assert!(plan.ends().is_some());
    assert_eq!(page.others, None);
    yard.access["otherKeys"] = json!(2);
    assert!(yard.page().others.is_some());
    yard.runs("init", &[]);
    assert!(yard.page().computers.unwrap()[0].remove.is_err());

    let changed = |words: &[&str]| {
        let words: Vec<String> = words.iter().map(|word| (*word).into()).collect();
        matches_change(&yard.apps(), "access", &words)
    };
    assert_eq!(changed(&["revoke", other]), Some(false));
    assert_eq!(changed(&["revoke", "SHA256:gone"]), Some(true));
    let add = |label| changed(&["add", "--key", "ssh-ed25519 AAAA", "--label", label]);
    assert_eq!(add("laptop"), Some(true));
    // It is there and cannot log in from here.
    assert_eq!(add("phone"), Some(false));
}

#[test]
fn an_app_of_another_profile_needs_no_new_code_and_other_services_are_no_apps() {
    let mut later = machine();
    later["profile"] = json!("later");
    later["name"] = json!("core");
    later["title"] = json!("Later app");
    let mut service = later.clone();
    service["name"] = json!("vpn");
    service.as_object_mut().unwrap().remove("client");
    // A host that leaves out how Herdr connects still has its switch.
    let mut bare = machine();
    bare.as_object_mut().unwrap().remove("client");
    let page = Yard::new(&[later.clone(), service, bare]).page();
    let rows: Vec<_> = page.apps.iter().map(|row| (&*row.id, &*row.name)).collect();
    assert_eq!(
        rows,
        [
            ("later/core", "Subyard says: “Later app”"),
            ("herdr/herdr", "Herdr"),
            ("orca", "Orca"),
            ("vscode", "VS Code")
        ]
    );
    assert_eq!(answer(&page.apps[0], "installed"), Some(Open));
    assert_eq!(page.apps[0].state, Unknown);
    later["client"]["kind"] = json!("later");
    let row = Yard::new(&[later]).row();
    assert_eq!(row.sentence, UNKNOWN);
    assert_eq!(
        row.detail.as_deref(),
        Some("Connect this app from the app itself.")
    );
    assert!(row.switch.unwrap().change.is_ok());
    assert!(row.menu.is_empty());
}

#[test]
fn a_part_that_is_missing_leaves_the_others() {
    let yard = Yard::new(&[machine()]);
    let mut apps = yard.apps();
    apps.resources = unavailable(Function::Apps);
    let page = yard.page_of(&apps, None);
    assert_eq!(
        page.unread.as_deref(),
        Some("This server does not offer this.")
    );
    assert_eq!(page.apps.len(), 1);
    assert_eq!(page.apps[0].state, Good);
    assert_eq!(page.tools.unwrap().len(), 2);
    let mut apps = yard.apps();
    apps.tools = failed();
    let page = yard.page_of(&apps, None);
    assert_eq!(page.apps.len(), 3);
    assert_eq!(
        page.apps[1].sentence,
        "This host does not offer Orca in this yard."
    );
    assert!(page.apps[1].switch.is_none() && page.apps[1].button.is_none());
    assert_eq!(page.tools.unwrap_err(), "No answer.");
}

#[test]
fn coding_tools_have_a_switch_each_and_a_tool_turned_off_stays_in_the_list() {
    let mut yard = Yard::new(&[]);
    // The host checks no name in this setting.
    yard.settings = json!([setting("lathe chisel ../x;y --yes")]);
    type Summary = (String, &'static str, Option<bool>, Option<Vec<String>>);
    let brief = |yard: &Yard| -> Vec<Summary> {
        let tools = yard.page().tools.unwrap().into_iter();
        tools
            .map(|tool| {
                let plan = tool.switch.change.ok();
                assert!(plan
                    .as_ref()
                    .is_none_or(|plan| plan.command() == "integration"));
                let arguments = plan.map(|plan| plan.arguments().to_vec());
                (tool.name, tool.sentence, tool.switch.on, arguments)
            })
            .collect()
    };
    let arguments = |verb: &str, name: &str| Some(vec![verb.to_owned(), name.to_owned()]);
    assert_eq!(
        brief(&yard),
        [
            (
                "chisel".into(),
                "Off.",
                Some(false),
                arguments("enable", "chisel")
            ),
            (
                "lathe".into(),
                "Turned on in this yard.",
                Some(true),
                arguments("disable", "lathe")
            ),
            (
                "plumb".into(),
                "Turned on because another tool needs it.",
                Some(true),
                None
            ),
        ]
    );
    yard.runs("integration", &["enable", "chisel"]);
    assert_eq!(brief(&yard)[0].1, "Changing…");
    assert_eq!(brief(&yard)[1].1, "Turned on in this yard.");
    yard.operation = None;
    yard.tools["selection"]["effective"] = json!([]);
    let lathe = &brief(&yard)[1];
    assert_eq!(lathe.1, "Veranda cannot tell the state of this tool.");
    assert_eq!(lathe.3, None);
    yard.yard.state = "stopped".into();
    for tool in brief(&yard) {
        assert_eq!((tool.1, tool.3), ("Start the yard to see its state.", None));
    }
    yard.tools["selection"]["suppressed"] = json!(true);
    assert_eq!(
        yard.page().tools.unwrap_err(),
        "Coding tools cannot run in this yard."
    );
}
fn setting(names: &str) -> Value {
    let text = include_str!("../../contract/yard-rpc/v1/fixtures/settings-list.json");
    let mut value = serde_json::from_str::<Value>(text).unwrap()["result"]["settings"][0].clone();
    value["name"] = json!(TOOLS);
    value["type"] = json!("name-list");
    value["default"] = json!(names);
    value["value"] = json!(names);
    value["provenance"][0]["value"] = json!(names);
    value
}

#[test]
fn herdr_and_orca_leave_the_environments_only_if_the_page_apps_has_them() {
    let new = Subyard::new("0.43.0", CONTRACT_REVISION, vec!["resource-list-v1".into()]);
    let old = Subyard::new("0.43.0", CONTRACT_REVISION, vec![]);
    let listed = Yard::new(&[machine()]).apps().resources;
    let lists =
        |profile, subyard, part: Option<&Part<Resources>>| in_environments(profile, subyard, part);
    assert!(!lists("herdr", &new, Some(&listed)));
    assert!(lists("orca", &new, Some(&listed)), "it has no other switch");
    assert!(lists("android", &new, Some(&listed)));
    for part in [None, Some(&failed())] {
        assert!(!lists("herdr", &new, part) && !lists("orca", &new, part));
        assert!(lists("android", &new, part));
        assert!(lists("herdr", &old, part));
    }
    let missing = unavailable(Function::Apps);
    assert!(lists("herdr", &old, Some(&missing)));
}

#[test]
fn a_new_yard_starts_with_the_apps_that_were_found_here() {
    let offered = ["default", "herdr", "orca"];
    let container = YardKind::Container;
    let all = Yard::new(&[]).installed;
    assert_eq!(
        candidates(&offered, Some(&container), &all),
        ["herdr", "orca"]
    );
    assert_eq!(candidates(&offered, Some(&YardKind::Vm), &all), ["orca"]);
    assert_eq!(
        candidates(&["default", "orca"], Some(&container), &all),
        ["orca"]
    );
    let mut some = all;
    some.orca = Presence::NotFound;
    // The command hc is there, but that is not the app.
    for herdr in [Presence::Unknown, Presence::NotFound] {
        some.herdr = herdr;
        assert!(candidates(&offered, Some(&container), &some).is_empty());
    }
}

#[test]
fn a_yard_is_never_called_stopped_while_something_works_in_it_or_nobody_knows() {
    let start = "Start the yard to see its state.";
    let old = |yard: &Yard| {
        let mut apps = yard.apps();
        apps.resources = unavailable(Function::Apps);
        let page = yard.page_of(&apps, None);
        let blocked = |tool: Tool| (tool.sentence, tool.switch.change.err());
        let tool = page.tools.unwrap().into_iter().map(blocked).next().unwrap();
        (page.apps[0].sentence.clone(), tool)
    };
    let cases: Vec<(Change, &str, &str, &str)> = vec![
        (
            |yard| yard.runs("start", &[]),
            "The yard is starting…",
            "The yard is starting…",
            "The yard is starting.",
        ),
        (
            |yard| yard.runs("herdr", &["up"]),
            "Changing…",
            "Changing…",
            "A change is running.",
        ),
        (
            |yard| {
                yard.yard.state = "stopped".into();
                yard.runs("init", &[]);
            },
            "Changing…",
            "Changing…",
            "A change is running.",
        ),
        (
            |yard| yard.yard.state = "later".into(),
            UNKNOWN,
            UNKNOWN_TOOL,
            "The state of the yard is unknown.",
        ),
        (
            |yard| yard.yard.state = "not_created".into(),
            "This yard is not created yet.",
            "This yard is not created yet.",
            "The yard is not created yet.",
        ),
        (
            |yard| yard.yard.state = "stopped".into(),
            STOPPED,
            start,
            "The yard is not running.",
        ),
    ];
    for (change, sentence, tool, reason) in cases {
        let yard = Yard::with(machine(), change);
        let expected = (sentence.to_owned(), (tool, Some(reason.to_owned())));
        assert_eq!(old(&yard), expected);
    }
    // Turning one tool on leaves the other ones and the apps as they are, on an old host too.
    let yard = Yard::with(machine(), |yard| {
        yard.runs("integration", &["disable", "lathe"])
    });
    assert_eq!(
        old(&yard).1,
        ("Changing…", Some("A change is running.".into()))
    );
    assert_eq!(old(&yard).0, "Ready. Open a project from Overview.");
    assert_eq!(yard.row().state, Good);
    // Whatever changes the yard itself, a list that says "running" does not speak against it.
    let yard = Yard::with(machine(), |yard| yard.runs("stop", &[]));
    assert_eq!(yard.row().sentence, "Changing…");
    assert!(yard.row().switch.unwrap().change.is_err());
}

#[test]
fn the_newer_of_the_state_and_the_list_counts() {
    let again = "Checking this yard…";
    let connected = "Connected as “atlas-web” · 1 project.";
    // State of the yard, when it was seen, list says running, end of an operation.
    for (state, seen, running, ended, sentence, outdated) in [
        ("running", 1, true, None, connected, false),
        ("running", 1, false, None, again, true),
        ("stopped", 1, true, None, STOPPED, false),
        ("later", 1, true, None, UNKNOWN, false),
        ("running", -1, false, None, STOPPED, false),
        ("stopped", -1, true, None, connected, false),
        ("later", -1, true, None, connected, false),
        // After the end of an operation only what was read since then counts.
        ("running", 3, true, Some(2), again, true),
        ("stopped", 3, true, Some(2), STOPPED, true),
        ("stopped", 1, true, Some(2), again, true),
        ("stopped", -2, true, Some(-1), connected, false),
        ("running", 1, true, Some(-1), connected, false),
    ] {
        let mut yard = Yard::new(&[machine()]);
        yard.yard.state = state.into();
        (yard.seen, yard.running, yard.ended) = (seen, running, ended);
        let page = yard.page();
        let case = format!("{state} {seen} {running} {ended:?}");
        assert_eq!(page.apps[0].sentence, sentence, "{case}");
        assert_eq!(page.outdated.is_some(), outdated, "{case}");
        // It is read again when the operation ends, not before.
        yard.runs("herdr", &["sync"]);
        assert!(yard.page().outdated.is_none(), "{case}");
    }
    // An old host has no list, but its tools are read with it.
    let mut yard = Yard::new(&[]);
    yard.ended = Some(2);
    yard.seen = 3;
    let mut apps = yard.apps();
    apps.resources = unavailable(Function::Apps);
    assert!(yard.page_of(&apps, None).outdated.is_some());
    // Read since then, but the state of the yard was not: reading the apps once more changes nothing.
    (yard.ended, yard.seen) = (Some(-1), -2);
    let page = yard.page_of(&apps, None);
    assert_eq!(page.apps[0].sentence, again);
    assert!(page.outdated.is_none());
}

#[test]
fn the_state_of_now_counts_more_than_the_last_check() {
    for id in ["core-stopped", "service"] {
        let row = Yard::with(machine(), |yard| yard.found(&[id])).row();
        assert_eq!(row.sentence, "Connected as “atlas-web” · 1 project.");
        assert_ne!(row.state, Good);
        let health = row.checks.iter().find(|check| check.id == "health");
        let health = health.unwrap();
        assert_eq!(health.answer, Open, "{id}");
        assert_eq!(
            health.cause.as_deref(),
            Some("The yard may have changed since its last check.")
        );
        assert!(row
            .checks
            .iter()
            .all(|check| !check.id.starts_with("finding:")));
    }
}

#[test]
fn only_the_command_of_herdr_is_named_as_what_it_is() {
    for (herdr, state) in [
        (Presence::NotFound, Attention),
        (Presence::Unknown, Unknown),
    ] {
        let row = Yard::with(machine(), |yard| {
            yard.installed.herdr = herdr;
            yard.connections.herdr = Link::Unknown;
        })
        .row();
        assert_eq!(row.state, state);
        assert_eq!(
            row.checks[0].cause.as_deref(),
            Some("Veranda found Herdr’s command-line tool only.")
        );
    }
}

#[test]
fn an_answer_and_a_plan_belong_to_their_yard() {
    let mut yard = Yard::new(&[machine()]);
    let apps = yard.apps();
    let plan = yard.row().switch.unwrap().change.unwrap();
    assert_eq!(plan.yard(), &(Some("atlas".into()), Some(yard.yard.key())));
    assert!(yard.answer(&apps, None).is_some());
    yard.connection = None;
    assert!(yard.answer(&apps, None).is_none(), "another host");
    yard.connection = Some("atlas");
    // A yard that was created anew with the same name.
    yard.yard.id = Some("0a8dbe5e-6d2c-4d53-8f0a-2f4f1a0f7c11".into());
    assert!(yard.answer(&apps, None).is_none(), "another yard");
}

#[test]
fn the_switch_is_the_live_state_of_the_list_and_nothing_else() {
    let checks: [Change; 6] = [
        |_| {},
        |yard| yard.readiness["freshness"] = json!("outdated"),
        |yard| yard.readiness["records"] = json!([]),
        |yard| yard.found(&["linger"]),
        |yard| yard.found(&["core-stopped"]),
        // It says "current", but was made before the last operation ended.
        |yard| (yard.ended, yard.checked) = (Some(-1), -2),
    ];
    for (state, selected, on, verb) in [
        (json!("up"), true, Some(true), Some("herdr down")),
        (json!("down"), true, Some(false), Some("herdr up")),
        (json!("absent"), true, Some(false), Some("herdr up")),
        (json!(null), false, Some(false), Some("herdr up")),
        (json!(null), true, None, None),
        (json!("unknown"), true, None, None),
        (json!("later"), true, None, None),
    ] {
        for (at, check) in checks.iter().enumerate() {
            let row = Yard::with(machine(), |yard| {
                yard.resources[0]["state"] = state.clone();
                yard.resources[0]["selected"] = json!(selected);
                check(yard);
            })
            .row();
            let switch = row.switch.unwrap();
            let plan = switch.change.ok().map(|plan| words(&plan));
            let expected = (on, verb.map(str::to_owned));
            assert_eq!((switch.on, plan), expected, "{state} {at}");
            if selected && on == Some(false) {
                // Without a finding of now nothing is said about the cause.
                let stopped = at == 4;
                let failed = row.checks.iter().any(|check| check.answer == Failed);
                let (sentence, state) = if stopped {
                    ("Herdr stopped by itself.", Attention)
                } else {
                    ("Not running in this yard.", Info)
                };
                assert_eq!((&*row.sentence, row.state), (sentence, state), "{at}");
                assert_eq!(failed, stopped, "{at}");
                assert_eq!(row.button.is_some(), stopped, "{at}");
            }
        }
    }
}

#[test]
fn a_stopped_app_that_was_not_found_here_has_two_problems() {
    let row = Yard::with(machine(), |yard| {
        yard.resources[0]["state"] = json!("down");
        yard.installed.herdr = Presence::NotFound;
        yard.found(&["core-stopped"]);
    })
    .row();
    assert_eq!(row.sentence, "Herdr stopped by itself.");
    assert_eq!(row.summary.as_deref(), Some("2 problems found"));
}

/// How often the page asks for one thing while nothing answers.
fn asks(
    yard: &mut Yard,
    which: fn(&Page) -> Option<Again>,
    count: fn(&mut Asked) -> &mut Tries,
) -> usize {
    let mut asked = 0;
    while let Some(again) = which(&yard.page()) {
        assert_eq!(again.pause.as_secs(), [0, 5, 15, 30, 60][asked]);
        count(&mut yard.asked).begin(&again);
        asked += 1;
        assert!(asked < 100, "for ever");
    }
    asked
}

#[test]
fn turning_an_app_off_keeps_the_disabled_switch_until_the_new_read() {
    let mut yard = Yard::new(&[machine()]);
    assert_eq!(yard.row().switch.unwrap().on, Some(true));
    yard.runs("herdr", &["down"]);
    assert_eq!(yard.row().sentence, "Turning Herdr off in this yard…");
    assert!(yard.row().switch.unwrap().change.is_err());
    // The last position remains visible but cannot be changed until the list arrives.
    yard.operation = None;
    yard.ended = Some(2);
    let page = yard.page();
    assert_eq!(page.apps[0].sentence, "Checking this yard…");
    let switch = page.apps[0].switch.as_ref().unwrap();
    assert_eq!(switch.on, Some(true));
    assert!(switch.change.is_err());
    assert!(page.outdated.is_some() && page.unchecked.is_some());
    // The next answers: the list is of now, the check is an old one.
    yard.times.drain(..3);
    (yard.ended, yard.seen, yard.checked) = (Some(-1), 1, 1);
    yard.resources[0]["state"] = json!("down");
    yard.readiness["freshness"] = json!("outdated");
    yard.found(&["core-stopped"]);
    let page = yard.page();
    let off = |row: &Row, sentence: &str| {
        assert_eq!(row.sentence, sentence);
        let switch = row.switch.clone().unwrap();
        assert_eq!(switch.on, Some(false));
        assert_eq!(words(&switch.change.unwrap()), "herdr up");
    };
    off(&page.apps[0], "Not running in this yard.");
    assert!(page.outdated.is_none() && page.unchecked.is_some());
    yard.readiness = Yard::new(&[]).readiness;
    off(&yard.row(), "Not running in this yard.");
    assert!(yard.page().unchecked.is_none());
}

#[test]
fn a_yard_that_starts_with_an_app_that_is_off_shows_it_off() {
    let mut yard = Yard::new(&[machine()]);
    yard.yard.state = "stopped".into();
    yard.running = false;
    yard.resources[0]["state"] = json!("unknown");
    yard.readiness["running"] = json!(false);
    yard.readiness["records"] = json!([]);
    assert_eq!(yard.row().sentence, STOPPED);
    assert_eq!(yard.row().switch.unwrap().on, None);
    // Somebody else starts it, so no operation of Veranda ends.
    yard.yard.state = "running".into();
    assert_eq!(yard.row().sentence, "Checking this yard…");
    assert!(yard.page().outdated.is_some());
    yard.times.remove(0);
    yard.running = true;
    yard.resources[0]["state"] = json!("down");
    yard.readiness["running"] = json!(true);
    yard.readiness["freshness"] = json!("outdated");
    let row = yard.row();
    assert_eq!(row.sentence, "Not running in this yard.");
    assert_eq!((row.switch.unwrap().on, row.detail), (Some(false), None));
    assert!(yard.page().outdated.is_none());
    // The check is asked for a few times, then the row says that it is old.
    let made = asks(&mut yard, |page| page.unchecked, |asked| &mut asked.yard);
    assert_eq!(made, PAUSES.len());
    assert_eq!(yard.row().detail.as_deref(), Some(OLD_CHECK));
    assert_eq!(yard.row().switch.unwrap().on, Some(false));
    yard.readiness["freshness"] = json!("current");
    assert_eq!(yard.row().detail, None);
}

#[test]
fn a_read_that_fails_is_asked_for_only_a_few_times() {
    let mut yard = Yard::new(&[machine()]);
    (yard.ended, yard.seen) = (Some(2), 3);
    // No new answer comes, so the times stay as they are.
    let made = asks(&mut yard, |page| page.unchecked, |asked| &mut asked.yard);
    assert_eq!(made, PAUSES.len());
    assert_eq!(yard.row().sentence, "Checking this yard…");
    // The old position is visible only while waiting for a fresh list.
    yard.resources[0]["selected"] = json!(false);
    assert_eq!(yard.row().switch.unwrap().on, Some(false));
    let made = asks(&mut yard, |page| page.outdated, |asked| &mut asked.apps);
    assert_eq!(made, PAUSES.len());
    let old = "The last known state is old. Choose “Check again”.";
    assert_eq!((&*yard.row().sentence, yard.row().state), (old, Unknown));
    assert_eq!(yard.row().switch.unwrap().on, None);
    assert!(yard.row().switch.unwrap().change.is_err());
    assert_eq!(yard.page().tools.unwrap()[0].sentence, old);
    // The end of another operation is another cause.
    yard.ended = Some(4);
    assert!(yard.page().outdated.is_some() && yard.page().unchecked.is_some());
    // Nothing is asked while one runs.
    yard.runs("herdr", &["up"]);
    assert!(yard.page().outdated.is_none() && yard.page().unchecked.is_none());
}

#[test]
fn the_yard_is_checked_again_until_the_answer_is_current() {
    for (ended, checked, freshness, again) in [
        (None, 1, "outdated", false),
        (Some(0), -1, "current", true),
        (Some(0), 5, "outdated", true),
        (Some(0), 5, "absent", true),
        (Some(0), 5, "current", false),
    ] {
        let mut yard = Yard::new(&[machine()]);
        (yard.ended, yard.checked) = (ended, checked);
        yard.readiness["freshness"] = json!(freshness);
        let case = format!("{ended:?} {checked} {freshness}");
        assert_eq!(yard.page().unchecked.is_some(), again, "{case}");
    }
    let mut yard = Yard::new(&[machine()]);
    yard.ended = Some(0);
    let apps = yard.apps();
    let old = unavailable(Function::YardChecks);
    assert!(yard.page_of(&apps, Some(&old)).unchecked.is_none());
    assert!(yard.page_of(&apps, Some(&failed())).unchecked.is_some());
}

#[test]
fn a_list_of_the_yards_that_was_asked_for_before_a_start_ended_is_no_newer_state() {
    let mut yard = Yard::new(&[machine()]);
    yard.yard.state = "stopped".into();
    (yard.seen, yard.ended) = (-2, Some(-1));
    let row = yard.row();
    assert_eq!(row.sentence, "Connected as “atlas-web” · 1 project.");
}

#[test]
fn orca_names_what_it_needs_before_it_is_turned_on() {
    let detail = |change: Change| {
        let mut off = pairing();
        off["selected"] = json!(false);
        let row = Yard::with(off, change).row();
        assert_eq!(row.sentence, "Not set up in this yard.");
        assert!(row.switch.unwrap().change.is_ok());
        row.detail
    };
    assert_eq!(detail(|_| {}), None);
    assert_eq!(
        detail(|yard| yard.resources[0]["client"]["endpoint"]["route"] = json!("loopback"))
            .as_deref(),
        Some("Orca connects only through Tailscale.")
    );
    let unknown = detail(|yard| {
        let client = yard.resources[0]["client"].as_object_mut().unwrap();
        client.remove("endpoint");
    });
    assert_eq!(
        unknown.as_deref(),
        Some("Orca needs a server that is connected to Tailscale.")
    );
}

#[test]
fn the_switch_shows_no_position_that_nobody_knows() {
    for (state, selected, on, reason) in [
        ("stopped", true, None, STOPPED),
        ("stopped", false, Some(false), STOPPED),
        ("later", true, None, "The state of the yard is unknown."),
    ] {
        let row = Yard::with(machine(), |yard| {
            yard.yard.state = state.into();
            yard.resources[0]["selected"] = json!(selected);
        })
        .row();
        let switch = row.switch.unwrap();
        assert_eq!((switch.on, switch.change), (on, Err(reason.into())));
    }
}

#[test]
fn an_app_that_cannot_run_here_has_a_switch_only_to_turn_it_off() {
    let row = |change: Change| {
        let yard = Yard::with(machine(), |yard| {
            yard.resources[0]["unsupported"] =
                json!([{"code": "policy-disabled", "text": "Not here."}]);
            yard.resources[0].as_object_mut().unwrap().remove("state");
            change(yard);
        });
        let new = Subyard::new("0.43.0", CONTRACT_REVISION, vec!["resource-list-v1".into()]);
        let list = yard.apps().resources;
        assert!(!in_environments("herdr", &new, Some(&list)));
        let row = yard.row();
        assert_eq!(row.sentence, "Herdr cannot run in this yard.");
        assert_eq!(row.detail.as_deref(), Some("Subyard says: “Not here.”"));
        row
    };
    let switch = row(|_| {}).switch.unwrap();
    let plan = switch.change.unwrap();
    assert_eq!((switch.on, words(&plan)), (None, "herdr down".into()));
    assert!(plan.ends().is_some());
    let none: [Change; 3] = [
        |yard| yard.resources[0]["plannable"] = json!(["up"]),
        |yard| yard.resources[0]["selected"] = json!(false),
        |yard| yard.resources[0]["state"] = json!("down"),
    ];
    for change in none {
        assert_eq!(row(change).switch, None);
    }
    let blocked: [Change; 2] = [
        |yard| yard.yard.state = "stopped".into(),
        |yard| yard.runs("herdr", &["down"]),
    ];
    for change in blocked {
        assert!(row(change).switch.unwrap().change.is_err());
    }
}

#[test]
fn a_repair_is_not_a_switch_even_when_both_ask_for_the_same_verb() {
    let repair = Yard::with(machine(), |y| y.found(&["linger"])).row();
    let start = Yard::with(machine(), |y| {
        y.resources[0]["state"] = json!("down");
        y.found(&["core-stopped"]);
    })
    .row();
    let plan = |row: Row| match row.button.unwrap().action {
        Action::Plan(p) => p,
        _ => panic!(),
    };
    let (repair, start) = (plan(repair), plan(start));
    assert_eq!(words(&repair), words(&start));
    assert!(!repair.app_change && start.app_change);
}

#[test]
fn disabling_a_needed_tool_checks_the_choice() {
    let mut yard = Yard::new(&[]);
    let args = ["disable".into(), "lathe".into()];
    assert_eq!(
        matches_change(&yard.apps(), INTEGRATION, &args),
        Some(false)
    );
    yard.tools["selection"]["requested"] = json!([]);
    assert_eq!(matches_change(&yard.apps(), INTEGRATION, &args), Some(true));
    assert!(yard
        .page()
        .tools
        .unwrap()
        .iter()
        .any(|tool| tool.name == "lathe" && tool.sentence.contains("another tool")));
}

#[test]
fn checking_after_a_change_preserves_only_known_tool_positions() {
    let mut yard = Yard::new(&[]);
    yard.ended = Some(2);
    yard.settings = json!([setting("chisel")]);
    let tools = yard.page().tools.unwrap();
    for tool in &tools {
        assert_eq!(tool.switch.on, Some(tool.name != "chisel"));
        assert!(tool.switch.change.is_err());
    }
    yard.tools["selection"]["effective"] = json!([]);
    assert_eq!(yard.page().tools.unwrap()[1].switch.on, None);
}
