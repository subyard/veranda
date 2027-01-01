//! Apps of this computer and a yard in the real window. Herdr, Orca and the login are synthetic:
//! each keeps what it has in a file of the fixture.
use super::*;
use serde_json::{json, Value};

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFNjq/M43XXNjEd85hzUhKYHHWFifIjMPICWzp++Ciy4";
const PRINT: &str = "SHA256:TxZK+ksH4eweEfOgYqfGycNVLmMqGVADtutL+em5rYg";
/// The public half that another device shows.
const PHONE: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f";
/// What the yard issues. It is an invented text.
const LINK: &str = "invented-pairing-link";

const HC: &str = r#"#!/usr/bin/env python3
import json, os, sys
root = os.path.dirname(os.path.abspath(__file__))
def path(name): return os.path.join(root, name)
def machines():
    try: return json.load(open(path('machines')))
    except FileNotFoundError: return []
def save(now): json.dump(now, open(path('machines'), 'w'))
with open(path('hc-calls'), 'a') as calls: calls.write(' '.join(sys.argv[1:3]) + '\n')
if sys.argv[1] == 'server': print(json.dumps({'stopped': True})); sys.exit()
if sys.argv[2] == 'ls': print(json.dumps({'machines': machines()}))
elif sys.argv[2] == 'rm':
    save([one for one in machines() if one['name'] != sys.argv[3]]); print('{}')
else:
    name, via = (sys.argv[sys.argv.index(word) + 1] for word in ('--name', '--via'))
    save(machines() + [{'name': name, 'id': 'core1', 'target': via, 'state': 'connected'}]); print('{}')
"#;
const ORCA: &str = r#"#!/usr/bin/env python3
import json, os, sys
root = os.path.dirname(os.path.abspath(__file__))
def path(name): return os.path.join(root, name)
def servers():
    try: return json.load(open(path('servers')))
    except FileNotFoundError: return []
def save(now): json.dump(now, open(path('servers'), 'w'))
def answer(**result): print(json.dumps({'ok': True, 'result': result})); sys.exit()
arguments = sys.argv[1:]
if arguments[0] == 'open': open(path('orca-opened'), 'w').close(); sys.exit()
if arguments[0] == 'status':
    answer(target={'kind': 'environment', 'environment': arguments[2]}, runtime={'reachable': True})
if arguments[1] == 'list': answer(environments=servers())
if arguments[1] == 'rm':
    save([one for one in servers() if one['id'] != arguments[3]]); answer(removed={})
with open(path('orca-got'), 'w') as got: got.write(str(len(arguments[5])))
new = {'id': 'e1', 'name': arguments[3]}
with open(path('server-names'), 'a') as names: names.write(arguments[3] + '\n')
save(servers() + [new]); answer(environment=new)
"#;

impl Fixture {
    /// A yard with both apps up, and both on this computer. `known` is whether the yard lets this
    /// computer in already.
    fn linking(known: bool) -> Self {
        let fixture = Self::open(&["default"]);
        // It answers as Orca in the yard would: the check only opens the port.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        fixture.set("port", &port.local_addr().unwrap().port().to_string());
        std::mem::forget(port);
        std::env::set_var("HOME", &fixture.root);
        for (tool, script) in [
            ("hc", HC),
            (
                "herdr-app",
                "#!/bin/sh\n: > \"$(dirname \"$0\")/herdr-opened\"\n",
            ),
            ("orca-ide", ORCA),
            ("ssh-add", &format!("#!/bin/sh\necho '{KEY} mine'\n")),
        ] {
            fixture.set(tool, script);
            let file = fixture.root.join(tool);
            fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fixture.set("privilege", r#"{"root":"none","steps":[]}"#);
        fixture.set("steps", r#"[{"consequence":"Change who can log in."}]"#);
        let mine = json!({"fingerprint": PRINT, "type": "ssh-ed25519", "label": "laptop",
                          "source": "127.0.0.1", "status": "active"});
        fixture.set(
            "access",
            &json!(known.then_some(mine).as_slice()).to_string(),
        );
        fixture.apps_up("tailscale");
        fixture.set("requests", "");
        fixture.select(1);
        fixture.stack().set_visible_child_name("Apps");
        fixture.wait("the apps", || {
            fixture.shows("Ready in this yard.") && !fixture.shows("Looking at")
        });
        fixture
    }
    fn apps_up(&self, route: &str) {
        let service = |id: &str, client: Value| {
            json!({"profile": id, "name": id, "title": id, "command": id, "selected": true,
                   "state": "up", "bringUp": "up", "shutdown": "down", "plannable": ["up", "down"],
                   "client": client})
        };
        let port: u16 = self.file("port").parse().unwrap();
        let orca = json!({"kind": "pairing-link", "verb": "pair", "name": "atlas-web",
                          "endpoint": {"host": "127.0.0.1", "port": port, "route": route}});
        let herdr = json!({"kind": "ssh-machine", "name": "atlas-web"});
        let apps = [service("herdr", herdr), service("orca", orca)];
        self.set(
            "apps",
            &json!({"running": true, "resources": apps}).to_string(),
        );
        self.set(
            "readiness",
            r#"[{"kind":"resource","profile":"herdr","name":"herdr","state":"ready","findings":[]},
                {"kind":"resource","profile":"orca","name":"orca","state":"ready","findings":[]}]"#,
        );
    }
    /// The names of the servers that Orca has or had.
    pub(super) fn servers(&self) -> Vec<String> {
        let names = self.file("server-names");
        names.lines().map(Into::into).collect()
    }
    fn file(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(name)).unwrap_or_default()
    }
    fn choose_in_dialog(&self, name: &str) {
        self.wait(name, || {
            let dialog = |button: &gtk::Button| button.ancestor(adw::Dialog::static_type());
            self.buttons(name)
                .iter()
                .any(|button| button.is_sensitive() && dialog(button).is_some())
        });
        let buttons = self.buttons(name).into_iter();
        let button = buttons.filter(|one| one.ancestor(adw::Dialog::static_type()).is_some());
        button.last().unwrap().emit_clicked();
    }
    /// An entry of the menu of an app.
    fn choose(&self, app: &str, entry: &str) {
        let menu = self.widgets().into_iter().find_map(|widget| {
            let menu = widget.downcast::<gtk::MenuButton>().ok()?;
            (menu.widget_name() == format!("More for {app}")).then_some(menu)
        });
        let menu = menu.unwrap();
        let model = menu.menu_model().unwrap();
        let text = |index, name| model.item_attribute_value(index, name, None);
        let place = (0..model.n_items()).find(|index| {
            let label = text(*index, "label");
            label.and_then(|label| label.get::<String>()).as_deref() == Some(entry)
        });
        let action = text(place.expect(entry), "action").unwrap();
        menu.activate_action(&action.get::<String>().unwrap(), None)
            .unwrap();
    }
    fn closed(&self) {
        self.wait("no dialog", || self.dialogs() == 0);
    }
    fn connect_herdr(&self) {
        self.click("Connect Herdr");
        self.wait("Herdr", || self.shows("Connected as “"));
    }
}

#[test]
#[ignore = "requires a private X11 display"]
fn herdr_gets_a_yard_after_the_yard_let_this_computer_in() {
    let f = Fixture::linking(false);
    f.wait("no connection", || {
        f.shows("Veranda has not connected it to Herdr on this computer yet.")
    });
    assert_eq!(f.file("hc-calls"), "", "Herdr was asked without a press");
    f.app_picture("connect");
    f.click("Connect Herdr");
    f.reviews("Allow computer");
    f.wait("the key", || {
        f.shows("Fingerprint of the key") && f.shows(PRINT)
    });
    assert_ne!(f.focus(), f.button("Allow computer").map(|b| b.upcast()));
    f.app_picture("allow");
    f.set("finish", "");
    f.click("Allow computer");
    f.wait("the connection", || f.shows("Connected as “"));
    assert!(f.file("machines").contains("\"atlas-web\""));
    f.wait("this computer in the list", || {
        f.shows("This computer. SHA256:")
    });
    f.app_picture("connected");
    f.click("Open Herdr");
    f.wait("Herdr opens", || f.root.join("herdr-opened").exists());

    f.choose("Herdr", "Disconnect this computer…");
    f.wait("the question", || {
        f.shows("Disconnect Herdr from yard default?")
    });
    f.app_picture("disconnect");
    f.choose_in_dialog("Cancel");
    f.closed();
    assert!(f.file("machines").contains("atlas-web"));
    f.choose("Herdr", "Disconnect this computer…");
    f.choose_in_dialog("Disconnect");
    f.wait("no entry", || f.file("machines") == "[]");
    f.wait("the page", || f.is_open("Connect Herdr"));
}

#[test]
#[ignore = "requires a private X11 display"]
fn a_name_that_herdr_has_already_is_asked_for() {
    let f = Fixture::linking(true);
    f.set(
        "machines",
        r#"[{"name": "atlas-web", "id": "other", "target": "ssh other", "state": "connected"}]"#,
    );
    f.click("Connect Herdr");
    f.wait("the question", || f.shows("Name of the yard in Herdr"));
    assert!(!f.is_open("Connect"), "the taken name is accepted");
    f.app_picture("name");
    f.find::<adw::EntryRow>().set_text("web-two");
    f.choose_in_dialog("Connect");
    f.wait("the connection", || f.shows("Connected as “"));
    assert!(f.file("machines").contains("web-two"));
}

#[test]
#[ignore = "requires a private X11 display"]
fn a_yard_that_herdr_uses_is_disconnected_before_it_stops() {
    let f = Fixture::linking(true);
    f.connect_herdr();
    f.stack().set_visible_child_name("Overview");
    f.click("Stop…");
    f.wait("the question", || {
        f.shows("Herdr on this computer uses this yard")
    });
    f.app_picture("in-use");
    f.choose_in_dialog("Cancel");
    f.closed();
    assert_eq!(f.requested("operation.plan"), 0);
    f.stack().set_visible_child_name("Apps");
    f.wait("the switch", || f.app_switch("Herdr").is_sensitive());
    f.app_switch("Herdr").activate();
    f.choose_in_dialog("Disconnect and continue");
    f.reviews("Turn off");
    assert_eq!(f.file("machines"), "[]");
    f.discard();
}

#[test]
#[ignore = "requires a private X11 display"]
fn a_yard_in_use_offers_to_disconnect_herdr_beside_the_refusal() {
    let f = Fixture::linking(true);
    f.connect_herdr();
    f.set(
        "refuse-plan",
        r#"{"code": "precondition-blocked", "message": "no", "data": {"schemaVersion": 1,
            "refusals": [{"source": "host", "code": "yard-ssh-active", "text": "no"}]}}"#,
    );
    f.stack().set_visible_child_name("Overview");
    f.click("Stop…");
    f.choose_in_dialog("Continue anyway");
    f.wait("the refusal", || f.shows("Not possible now"));
    f.click("Details");
    f.wait("the way out", || f.is_open("Disconnect Herdr here…"));
    f.app_picture("refused");
    f.click("Disconnect Herdr here…");
    f.choose_in_dialog("Disconnect");
    f.wait("no entry", || f.file("machines") == "[]");
}

#[test]
#[ignore = "requires a private X11 display"]
fn a_computer_is_let_in_and_taken_out_again() {
    let f = Fixture::linking(true);
    f.click("Allow another computer…");
    f.wait("the address", || f.shows("127.0.0.1, port 2222"));
    f.click("Allow device…");
    f.wait("the missing name", || {
        f.shows("Enter a name for the device.")
    });
    let fields: Vec<_> = f
        .widgets()
        .into_iter()
        .filter_map(|widget| widget.downcast::<adw::EntryRow>().ok())
        .collect();
    fields[0].set_text("my phone");
    fields[1].set_text("no key");
    f.click("Allow device…");
    f.wait("the wrong key", || {
        f.shows("This is not one public SSH key.")
    });
    f.app_picture("device");
    fields[1].set_text(PHONE);
    f.click("Allow device…");
    f.reviews("Allow computer");
    assert!(f.shows("Allow computer my-phone to open"));
    f.set("finish", "");
    f.click("Allow computer");
    f.wait("the list", || {
        f.dialogs() == 0 && f.button("Remove my-phone").is_some()
    });
    f.app_picture("computers");
    f.unset("finish");
    f.click("Remove my-phone");
    f.reviews("Take access away");
    assert!(f.shows("cannot log in to this yard any more"));
    f.app_picture("revoke");
    f.set("finish", "");
    f.click("Take access away");
    f.wait("the shorter list", || f.button("Remove my-phone").is_none());
    assert!(f.button("Remove laptop").is_some());
}

#[test]
#[ignore = "requires a private X11 display"]
fn orca_gets_a_link_that_nobody_sees() {
    let f = Fixture::linking(true);
    f.wait("no connection", || {
        f.shows("Not connected to Orca on this computer yet.")
    });
    f.click("Connect Orca");
    f.reviews("Connect");
    f.app_picture("pair");
    f.set("finish", "");
    f.choose_in_dialog("Connect");
    f.wait("the server", || f.shows("Paired with Orca"));
    assert_eq!(f.file("orca-got"), LINK.len().to_string());
    assert!(!f.said().iter().any(|text| text.contains(LINK)));
    for file in ["frames", "trace", "requests"] {
        assert!(!f.file(file).contains(LINK), "{file}");
    }
    assert!(!f.stored("apps").contains(LINK));
    f.app_picture("orca-connected");
    f.choose("Orca", "Disconnect this computer…");
    f.choose_in_dialog("Disconnect");
    f.wait("no server", || f.file("servers") == "[]");

    // For another device the link goes to the clipboard.
    f.choose("Orca", "Connect a phone or another computer…");
    f.reviews("Copy pairing link");
    f.click("Copy pairing link");
    f.wait("the clipboard", || {
        f.shows("It leaves the clipboard after one minute.")
    });
    assert!(!f.said().iter().any(|text| text.contains(LINK)));
    let content = f.window().clipboard().content().unwrap();
    let text = content.value(String::static_type()).unwrap();
    assert_eq!(text.get::<String>().unwrap(), LINK);
}

#[test]
#[ignore = "requires a private X11 display"]
fn orca_without_tailscale_is_explained_and_not_offered() {
    let f = Fixture::linking(true);
    f.apps_up("loopback");
    f.click("Check again");
    f.wait("the reason", || {
        f.shows("Tailscale") && f.button("Connect Orca").is_none()
    });
    f.app_picture("no-tailscale");
}

#[test]
#[ignore = "requires a private X11 display"]
fn a_yard_whose_ssh_stopped_is_restarted() {
    let f = Fixture::linking(true);
    f.connect_herdr();
    let closed = "Connection closed by 127.0.0.1 port 2222\n";
    f.set("login-failure", closed);
    f.click("Check again");
    f.wait("the repair", || {
        f.shows("SSH in the yard has probably stopped.") && f.is_open("Restart yard…")
    });
    f.app_picture("restart");
    f.click("Restart yard…");
    f.choose_in_dialog("Continue anyway");
    f.reviews("Stop yard");
    f.set("finish", "");
    f.click("Stop yard");
    // The start follows with a review of its own.
    f.reviews("Start yard");
    f.unset("login-failure");
    f.click("Start yard");
    f.wait("the connection", || f.shows("Connected as “"));
    assert_eq!(f.requested("operation.execute"), 2);
}
