//! The real window with a synthetic owner on a private display. Widgets are found the
//! way a user finds them: by what is shown. Each check runs in its own process.
use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

/// Acts as `yard`, or as `ssh` to a remote owner. Files in its directory steer it.
const OWNER: &str = r#"#!/usr/bin/env python3
import datetime, json, os, struct, sys, threading, time
root = os.path.dirname(os.path.abspath(sys.argv[0]))
remote = os.path.basename(sys.argv[0]) == 'ssh'
fixtures = os.environ['VERANDA_WINDOW_FRAMES']
def path(name): return os.path.join(root, name)
if remote and os.path.exists(path('ssh-failure')):
    sys.stderr.write(open(path('ssh-failure')).read())
    sys.exit(255)
arguments = ' '.join(sys.argv).split()
selected = arguments[arguments.index('-Y') + 1] if '-Y' in arguments else 'default'
def active_release():
    try: return open(path('release')).read()
    except FileNotFoundError: return ''
release = active_release()
lock = threading.Lock()
running, threads = {}, []
def fixture(name):
    with open(os.path.join(fixtures, name + '.frame'), 'rb') as source:
        return json.loads(source.read()[4:])['result']
def reply(request, result=None, code=None):
    value = dict(version=1, type='response', id=request['id'])
    if code: value['error'] = dict(code=code, message='synthetic ' + code)
    else: value['result'] = result
    if request['method'] != 'rpc.negotiate':
        value['operationId'] = request.get('operationId') or request['id']
    send(value)
def send(value):
    body = json.dumps(value).encode()
    with lock:
        sys.stdout.buffer.write(struct.pack('>I', len(body)) + body)
        sys.stdout.buffer.flush()
def changes():
    sequence = 0
    while True:
        time.sleep(0.01)
        try: os.unlink(path('exit'))
        except FileNotFoundError: pass
        else: os._exit(1)
        if remote:
            if os.path.exists(path('ssh-failure')): os._exit(255)
            continue
        try: os.unlink(path('change'))
        except FileNotFoundError: continue
        sequence += 1
        with open(os.path.join(fixtures, 'incus-lifecycle.frame'), 'rb') as source:
            event = json.loads(source.read()[4:])
        event.update(sequence=sequence, revision=sequence, operationId='')
        send(event)
def plan(request):
    while os.path.exists(path('hold-plan')): time.sleep(0.01)
    result = fixture('operation-exact')
    result['plan'].update(operationId=request['operationId'], command=request['params']['command'],
                          arguments=request['params']['arguments'])
    expires = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=60)
    result['expiresAt'] = expires.strftime('%Y-%m-%dT%H:%M:%SZ')
    reply(request, result)
def execute(request):
    cancelled = running[request['operationId']]
    while not cancelled.is_set():
        if os.path.exists(path('crash')): os._exit(1)
        if os.path.exists(path('finish')):
            result = fixture('operation-execute-follow-ups' if os.path.exists(path('follow-up')) else 'operation-execute')
            result['plan']['operationId'] = result['result']['operationId'] = request['operationId']
            return reply(request, result)
        time.sleep(0.01)
    time.sleep(1)
    open(path('unwound'), 'w').close()
    reply(request, code='cancelled')
threading.Thread(target=changes, daemon=True).start()
while True:
    prefix = sys.stdin.buffer.read(4)
    if not prefix: break
    request = json.loads(sys.stdin.buffer.read(struct.unpack('>I', prefix)[0]))
    if request['type'] == 'cancel':
        if request['operationId'] in running: running[request['operationId']].set()
        continue
    method = request['method']
    with lock, open(path('requests'), 'a') as log: log.write(method + '\n')
    if method in ('operation.plan', 'operation.execute', 'session.prepare') and active_release() != release:
        reply(request, code='owner_context_changed')
        continue
    if method in ('operation.plan', 'operation.execute'):
        if method == 'operation.execute': running[request['operationId']] = threading.Event()
        threads.append(threading.Thread(target=plan if method == 'operation.plan' else execute, args=[request]))
        threads[-1].start()
        continue
    names = {'rpc.negotiate': 'negotiate', 'owner.inventory': 'owner-inventory', 'context.get': 'context',
             'profile.list': 'profile-list', 'settings.list': 'settings-list',
             'host.sync.status': 'host-sync-status', 'yard.status': 'yard-status'}
    result = fixture(names[method]) if method in names else {'pong': True}
    if method == 'owner.inventory':
        while os.path.exists(path('hold-reads')):
            time.sleep(0.01)
            try: os.unlink(path('release-read'))
            except FileNotFoundError: continue
            break
        template = result['yards'][0]
        template.pop('readiness', None)
        with open(path('remote-yards' if remote else 'yards')) as source: yards = json.load(source)
        result['yards'] = [dict(template, name=name, projects=[
            dict(template['projects'][0], name=project, projectId=project, target=name) for project in projects])
            for name, projects, _ in yards]
        for yard, (_, _, facts) in zip(result['yards'], yards): yard.update(facts)
    # The golden negotiation keeps an older revision.
    if method == 'rpc.negotiate': result['contractRevision'] = CONTRACT_REVISION
    if remote and 'hostId' in result: result['hostId'] = 'remote-owner'
    if method in ('context.get', 'profile.list', 'settings.list'): result['yardName'] = selected
    reply(request, result)
for thread in threads: thread.join()
"#;

struct Fixture {
    root: PathBuf,
    app: Application,
    #[cfg(feature = "measurement")]
    probe: Probe,
}

impl Fixture {
    fn open(yards: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("veranda-window-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let owner = OWNER.replace(
            "CONTRACT_REVISION",
            &veranda_lib::vocabulary::CONTRACT_REVISION.to_string(),
        );
        for (tool, script) in [
            ("yard", owner.as_str()),
            ("ssh", &owner),
            ("ssh-add", "#!/bin/sh\necho 256 synthetic key\n"),
            (
                "ssh-keyscan",
                "#!/bin/sh\necho host ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEB\n",
            ),
        ] {
            fs::write(root.join(tool), script).unwrap();
            fs::set_permissions(root.join(tool), fs::Permissions::from_mode(0o700)).unwrap();
        }
        let path = std::env::join_paths(
            std::iter::once(root.clone())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        std::env::set_var("PATH", path);
        std::env::set_var("SSH_AUTH_SOCK", root.join("agent"));
        std::env::set_var(
            "VERANDA_WINDOW_FRAMES",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../contract/yard-rpc/v1/fixtures"
            ),
        );
        let app = Application::builder()
            .application_id("org.subyard.VerandaWindowTest")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gtk::gio::Cancellable::NONE).unwrap();
        std::env::set_var("SUBYARD_VERANDA_TRACE", root.join("trace"));
        let probe = Probe::from_environment();
        let fixture = Self {
            root,
            app,
            #[cfg(feature = "measurement")]
            probe: probe.clone(),
        };
        fixture.yards("yards", yards);
        fixture.yards("remote-yards", &["default"]);
        build_ui(&fixture.app, fixture.root.join("state"), probe);
        fixture.wait("the local owner", || fixture.shows("Connected"));
        fixture.wait("the details", || {
            fixture
                .button("Start")
                .is_some_and(|start| start.is_sensitive())
        });
        fixture
    }
    /// Every yard has two projects.
    fn yards(&self, file: &str, yards: &[&str]) {
        let yards: Vec<_> = yards.iter().map(|name| (*name, "{}".into())).collect();
        self.yards_with(file, &yards);
    }
    /// Yards with further inventory fields as JSON.
    fn yards_with(&self, file: &str, yards: &[(&str, String)]) {
        let yards: Vec<_> = yards
            .iter()
            .map(|(name, facts)| format!("[{name:?}, [\"{name}-one\", \"{name}-two\"], {facts}]"))
            .collect();
        fs::write(self.root.join(file), format!("[{}]", yards.join(","))).unwrap();
    }
    fn set(&self, file: &str, text: &str) {
        fs::write(self.root.join(file), text).unwrap();
    }
    fn unset(&self, file: &str) {
        fs::remove_file(self.root.join(file)).unwrap();
    }
    fn wait(&self, what: &str, done: impl Fn() -> bool) {
        let context = glib::MainContext::default();
        let end = Instant::now() + Duration::from_secs(8);
        while !done() {
            assert!(Instant::now() < end, "no {what}; shown: {}", self.text());
            while context.pending() {
                context.iteration(false);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn pump(&self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn window(&self) -> gtk::Window {
        self.app
            .windows()
            .into_iter()
            .next()
            .expect("the window is open")
    }
    /// Mapped widgets of every open window, dialogs included.
    fn widgets(&self) -> Vec<gtk::Widget> {
        fn collect(widget: gtk::Widget, all: &mut Vec<gtk::Widget>) {
            let mut child = widget.first_child();
            while let Some(widget) = child {
                child = widget.next_sibling();
                collect(widget, all);
            }
            if widget.is_mapped() {
                all.push(widget);
            }
        }
        let mut all = vec![];
        for window in gtk::Window::list_toplevels() {
            collect(window, &mut all);
        }
        all
    }
    fn labels(&self) -> Vec<gtk::Label> {
        self.widgets()
            .into_iter()
            .filter_map(|widget| widget.downcast().ok())
            .collect()
    }
    fn text(&self) -> String {
        let labels: Vec<_> = self.labels().iter().map(|label| label.text()).collect();
        labels.join("\n")
    }
    fn shows(&self, text: &str) -> bool {
        self.text().contains(text)
    }
    fn button(&self, name: &str) -> Option<gtk::Button> {
        self.widgets()
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Button>().ok())
            .find(|button| {
                button
                    .label()
                    .is_some_and(|label| label.replace('_', "") == name)
            })
    }
    fn click(&self, name: &str) {
        self.wait(name, || {
            self.button(name)
                .is_some_and(|button| button.is_sensitive())
        });
        let button = self.button(name).unwrap();
        button.grab_focus();
        button.emit_clicked();
    }
    fn focus(&self) -> Option<gtk::Widget> {
        RootExt::focus(&self.window())
    }
    fn navigation(&self) -> gtk::ListBox {
        self.widgets()
            .into_iter()
            .find_map(|widget| widget.downcast().ok())
            .unwrap()
    }
    fn rows(&self) -> Vec<gtk::Widget> {
        let mut rows = vec![];
        let mut child = self.navigation().first_child();
        while let Some(row) = child {
            child = row.next_sibling();
            rows.push(row);
        }
        rows
    }
    fn select(&self, index: i32) {
        let navigation = self.navigation();
        let row = navigation.row_at_index(index).unwrap();
        row.grab_focus();
        navigation.select_row(Some(&row));
    }
    /// A read of an unchanged owner, from the first notice to usable actions.
    fn refresh(&self) {
        self.button("Refresh").unwrap().emit_clicked();
        self.pump(Duration::from_millis(400));
        self.wait("a finished read", || self.shows("Connected"));
    }
    /// The owner reports a change: actions are disabled until it was read again.
    fn owner_changes(&self, action: &str) {
        self.set("hold-reads", "");
        self.set("change", "");
        let disabled = || {
            self.button(action)
                .is_some_and(|button| !button.is_sensitive())
        };
        self.wait("disabled actions", disabled);
        self.unset("hold-reads");
        self.wait("enabled actions", || !disabled() && self.shows("Connected"));
    }
    fn plan(&self, action: &str) {
        self.click(action);
        self.wait("the review", || self.shows("Confirmation:"));
    }
    fn execute(&self) {
        self.plan("Stop");
        self.click("Execute reviewed plan");
        self.wait("a running operation", || {
            self.button("Cancel operation")
                .is_some_and(|cancel| cancel.is_sensitive())
        });
    }
    fn stored(&self, file: &str) -> String {
        let mut text = String::new();
        for entry in fs::read_dir(self.root.join("state")).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name().to_string_lossy().contains(file) {
                text.push_str(&fs::read_to_string(entry.path()).unwrap());
            }
        }
        text
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn refreshes_and_selection_keep_rows_buttons_focus_and_scroll() {
    let names: Vec<_> = std::iter::once("default".to_string())
        .chain((0..30).map(|index| format!("yard-{index:02}")))
        .collect();
    let mut yards: Vec<_> = names.iter().map(String::as_str).collect();
    let fixture = Fixture::open(&yards);
    let before = fixture.rows();
    assert_eq!(before.len(), 32);
    fixture.select(20);
    fixture.wait("another yard", || fixture.shows("Local owner / yard-18"));
    fixture.refresh();
    assert!(
        fixture.rows() == before,
        "selecting and reading replaced rows"
    );
    assert_eq!(fixture.focus().as_ref(), Some(&before[20]));

    // The user scrolled away; a refresh with other yards keeps that position.
    let scroll = fixture
        .navigation()
        .ancestor(gtk::ScrolledWindow::static_type())
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap()
        .vadjustment();
    assert!(scroll.value() > 0.0);
    scroll.set_value(0.0);
    yards.remove(30);
    yards.insert(1, "added");
    fixture.yards("yards", &yards);
    fixture.refresh();
    let after = fixture.rows();
    assert_eq!(after.len(), 32);
    assert_eq!((&after[0], &after[1]), (&before[0], &before[1]));
    assert!(after[3..] == before[2..31], "kept yards got new rows");
    assert_eq!(fixture.focus().as_ref(), Some(&before[20]));
    assert_eq!(scroll.value(), 0.0);

    // Buttons that a read disables get their focus back.
    let start = fixture.button("Start").unwrap();
    start.grab_focus();
    fixture.owner_changes("Start");
    fixture.wait("focus on the same action", || {
        fixture.focus().as_ref() == Some(start.upcast_ref())
    });

    let stack = fixture
        .widgets()
        .into_iter()
        .find_map(|widget| widget.downcast::<gtk::Stack>().ok())
        .unwrap();
    stack.set_visible_child_name("Projects");
    fixture.wait("project actions", || {
        fixture
            .button("Code")
            .is_some_and(|code| code.is_sensitive())
    });
    assert!(fixture.shows("yard-18-one"));
    let code = fixture.button("Code").unwrap();
    code.grab_focus();
    fixture.owner_changes("Code");
    fixture.wait("focus on the same project", || {
        fixture.focus().as_ref() == Some(code.upcast_ref())
    });
    assert!(fixture.button("Code").as_ref() == Some(&code));
}

fn yard_id(digit: char) -> String {
    let group = digit.to_string();
    format!(
        r#"{{"id": "{}-0000-4000-8000-000000000000"}}"#,
        group.repeat(8)
    )
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn rows_and_plans_follow_the_yard_and_not_its_name() {
    let fixture = Fixture::open(&["default"]);
    let show = |yards: &[(&str, String)]| {
        fixture.yards_with("yards", yards);
        fixture.refresh();
    };
    show(&[("default", yard_id('d')), ("work", yard_id('a'))]);
    fixture.select(2);
    fixture.wait("the yard", || fixture.shows("Local owner / work"));
    let before = fixture.rows();

    // Renamed, with a check result: the same row with new texts.
    let checked = yard_id('a').replace(
        '}',
        r#", "readiness": {"freshness": "current", "findings": 2, "unknown": 0}}"#,
    );
    show(&[("default", yard_id('d')), ("lab", checked)]);
    assert!(fixture.rows() == before, "a rename replaced rows");
    assert!(fixture.shows("Local owner / lab") && fixture.shows("lab · 2 findings"));
    assert!(fixture.shows("Readiness: 2 findings") && !fixture.shows("work"));
    let row = &before[2];
    let described = || gtk::test_accessible_has_property(row, gtk::AccessibleProperty::Description);
    assert!(described());
    assert_eq!(fixture.focus().as_ref(), Some(row));
    assert_eq!(
        fixture.navigation().selected_row().as_ref(),
        row.downcast_ref()
    );
    show(&[("default", yard_id('d')), ("lab", yard_id('a'))]);
    assert!(!fixture.shows("findings") && !described());

    // Another yard under the same name: a new row, and the selection does not pass on.
    show(&[("default", yard_id('d')), ("lab", yard_id('b'))]);
    let after = fixture.rows();
    assert!(after[..2] == before[..2] && after[2] != before[2]);
    assert!(fixture.shows("Local owner / default"));
    assert_eq!(fixture.focus().as_ref(), Some(&after[1]));

    // A reviewed plan cannot reach the yard that took over its name.
    fixture.plan("Stop");
    assert!(fixture
        .button("Execute reviewed plan")
        .unwrap()
        .is_sensitive());
    show(&[("default", yard_id('c')), ("lab", yard_id('b'))]);
    fixture.wait("the details of the new yard", || {
        fixture
            .button("Stop")
            .is_some_and(|stop| stop.is_sensitive())
    });
    assert!(fixture.shows("Local owner / default") && fixture.rows()[1] != before[1]);
    assert!(!fixture
        .button("Execute reviewed plan")
        .unwrap()
        .is_sensitive());
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_refresh_without_changes_keeps_every_widget_and_reads_details_once() {
    let fixture = Fixture::open(&["default", "work"]);
    let quiet = || {
        fixture.wait("usable actions", || {
            fixture
                .button("Shell")
                .is_some_and(|shell| shell.is_sensitive())
        });
        fixture.pump(Duration::from_millis(300));
    };
    // A yard, then its owner host.
    for (row, details) in [(1, "yard.status"), (0, "host.sync.status")] {
        fixture.select(row);
        quiet();
        let before = fixture.widgets();
        fixture.set("requests", "");
        fixture.refresh();
        quiet();
        assert!(fixture.widgets() == before, "row {row}: replaced widgets");
        let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
        let count = |method| requests.lines().filter(|line| *line == method).count();
        assert_eq!(
            (count("owner.inventory"), count(details)),
            (1, 1),
            "{requests}"
        );
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_update_outside_the_window_reconnects_once_and_repeats_no_plan() {
    let fixture = Fixture::open(&["default"]);
    let stack = fixture
        .widgets()
        .into_iter()
        .find_map(|widget| widget.downcast::<gtk::Stack>().ok())
        .unwrap();
    stack.set_visible_child_name("Settings");
    let editor = || {
        fixture
            .widgets()
            .into_iter()
            .find_map(|widget| widget.downcast::<gtk::TextView>().ok())
    };
    fixture.wait("a settings editor", || editor().is_some());
    let draft = editor().unwrap();
    draft.buffer().set_text("2300");
    stack.set_visible_child_name("Overview");
    let count = |method: &str| {
        let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
        requests.lines().filter(|line| *line == method).count()
    };
    let reconnected = || {
        fixture.wait("a new session", || count("rpc.negotiate") == 1);
        fixture.wait("usable actions", || {
            fixture
                .button("Stop")
                .is_some_and(|stop| stop.is_sensitive())
        });
        // Long enough for a loop to show.
        fixture.pump(Duration::from_millis(1500));
        assert_eq!(count("rpc.negotiate"), 1);
        assert!(!fixture.shows("Connection lost"));
        stack.set_visible_child_name("Settings");
        fixture.wait("the same editor", || editor().as_ref() == Some(&draft));
        let buffer = draft.buffer();
        assert_eq!(
            buffer.text(&buffer.start_iter(), &buffer.end_iter(), true),
            "2300"
        );
        assert!(fixture.stored("desktop").contains("2300"));
        stack.set_visible_child_name("Overview");
    };

    // Another program updated Subyard: the plan is refused and not sent again.
    fixture.set("requests", "");
    fixture.set("release", "2");
    fixture.click("Stop");
    fixture.wait("the refusal", || fixture.shows("owner_context_changed: "));
    reconnected();
    assert_eq!(
        (count("operation.plan"), count("operation.execute")),
        (1, 0)
    );

    // The next change works. It reports that the session is outdated.
    fixture.set("follow-up", "");
    fixture.execute();
    fixture.set("requests", "");
    fixture.set("release", "3");
    fixture.set("finish", "");
    fixture.wait("the outcome", || fixture.shows("completed: "));
    reconnected();
    assert_eq!(
        (count("operation.plan"), count("operation.execute")),
        (0, 0)
    );
    fixture.plan("Stop");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_review_ends_with_its_renewed_or_lost_session() {
    let fixture = Fixture::open(&["default"]);
    for lost in [false, true] {
        fixture.plan("Stop");
        fixture.set("requests", "");
        if lost {
            fixture.set("exit", "");
        } else {
            // Another request learns that Subyard was updated.
            fixture.set("release", "2");
            fixture.click("Shell");
        }
        fixture.wait("the dropped review", || {
            fixture.shows("Plan discarded.") && fixture.shows("lost or renewed")
        });
        assert!(fixture.button("Execute reviewed plan").is_none());
        fixture.wait("the new session", || {
            fixture
                .button("Stop")
                .is_some_and(|stop| stop.is_sensitive())
                && fixture.shows("Connected")
        });
        let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
        assert!(requests.contains("rpc.negotiate") && !requests.contains("operation."));
    }
    fixture.plan("Stop");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_plan_takes_focus_only_if_it_did_not_move_and_never_on_a_button() {
    let fixture = Fixture::open(&["default"]);
    fixture.plan("Stop");
    let focus = fixture.focus().expect("the review has focus");
    let review = focus.downcast::<gtk::Label>().expect("focus is on a text");
    assert!(review.text().contains("Confirmation:"));
    assert!(review.selection_bounds().is_none());
    fixture.click("Discard plan");
    fixture.wait("the discard", || fixture.shows("Plan discarded."));

    fixture.set("hold-plan", "");
    fixture.click("Stop");
    let refresh = fixture.button("Refresh").unwrap();
    refresh.grab_focus();
    fixture.unset("hold-plan");
    fixture.wait("the review", || fixture.shows("Confirmation:"));
    fixture.pump(Duration::from_millis(100));
    assert_eq!(fixture.focus().as_ref(), Some(refresh.upcast_ref()));

    // Execute had focus when a change disabled it: the review takes over.
    fixture
        .button("Execute reviewed plan")
        .unwrap()
        .grab_focus();
    fixture.owner_changes("Execute reviewed plan");
    fixture.wait("focus back on the review", || {
        fixture.focus().as_ref() == Some(review.upcast_ref())
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn closing_during_an_operation_asks_and_records_the_real_outcome() {
    const QUESTION: &str = "An owner operation is still running";
    let fixture = Fixture::open(&["default"]);
    fixture.execute();
    fixture.window().close();
    fixture.wait("the question", || fixture.shows(QUESTION));
    fixture.click("Keep window open");
    fixture.wait("the window", || !fixture.shows(QUESTION));
    assert!(fixture.button("Cancel operation").unwrap().is_sensitive());

    // An outcome that arrives first withdraws the question and stays readable.
    fixture.window().close();
    fixture.wait("the question", || fixture.shows(QUESTION));
    fixture.set("finish", "");
    fixture.wait("the outcome", || {
        !fixture.shows(QUESTION) && fixture.shows("completed:")
    });
    fixture.unset("finish");

    fixture.execute();
    fixture.window().close();
    fixture.click("Cancel operation and close");
    fixture.wait("the closed window", || fixture.app.windows().is_empty());
    assert!(fixture.root.join("unwound").exists());
    let state = fixture.stored("desktop");
    assert!(
        state.contains("cancelled") && !state.contains("unknown"),
        "{state}"
    );
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn unknown_outcomes_wait_for_dismissal_and_a_removed_remote_is_forgotten() {
    let fixture = Fixture::open(&["default"]);
    fixture.execute();
    fixture.set("crash", "");
    fixture.wait("an unknown outcome", || fixture.shows("Outcome unknown"));
    fixture.unset("crash");
    fixture.wait("the reconnected owner", || {
        fixture.shows("Connected")
            && fixture
                .button("Stop")
                .is_some_and(|stop| stop.is_sensitive())
    });
    fixture.plan("Stop");
    assert!(fixture.shows("Outcome unknown"));
    fixture.click("Dismiss");
    fixture.wait("the dismissal", || !fixture.shows("Outcome unknown"));
    fixture.click("Discard plan");
    fixture.wait("the discard", || fixture.shows("Plan discarded."));
    fixture.wait("the saved dismissal", || {
        !fixture.stored("desktop").contains("unknown")
    });

    fixture.click("Connect remote host");
    let destination = fixture
        .widgets()
        .into_iter()
        .find_map(|widget| widget.downcast::<gtk::Entry>().ok())
        .unwrap();
    destination.set_text("user@owner.test");
    fixture.click("Review host key");
    fixture.click("Accept and connect");
    fixture.wait("the remote owner", || {
        fixture.shows("Owner: remote-owner") && fixture.shows("Connected")
    });
    // F6 leaves the navigator for the control last used in the page, and a reply that
    // arrives afterwards does not move the focus.
    let used = fixture.button("Resources (htop)").unwrap();
    assert!(used.grab_focus());
    // Tab leaves the page, which is when the panes note the control.
    assert!(fixture.window().child_focus(gtk::DirectionType::TabForward));
    fixture.set("hold-reads", "");
    fixture.click("Refresh");
    fixture.wait("a pending read", || !fixture.shows("Connected"));
    assert!(fixture.navigation().selected_row().unwrap().grab_focus());
    let panes = fixture
        .widgets()
        .into_iter()
        .find_map(|widget| widget.downcast::<gtk::Paned>().ok())
        .unwrap();
    assert!(panes.emit_by_name::<bool>("cycle-child-focus", &[&false]));
    assert_eq!(fixture.focus().as_ref(), Some(used.upcast_ref()));
    fixture.unset("hold-reads");
    fixture.wait("the late reply", || fixture.shows("Connected"));
    assert_eq!(fixture.focus().as_ref(), Some(used.upcast_ref()));
    // A removal waits behind a blocked read; no other trust request may replace it.
    fixture.set("hold-reads", "");
    fixture.click("Refresh");
    fixture.pump(Duration::from_millis(100));
    fixture.click("Remove connection");
    let add = fixture.button("Connect remote host").unwrap();
    assert!(!add.is_sensitive());
    add.emit_clicked();
    assert!(fixture.button("Review host key").is_none());
    fixture.unset("hold-reads");
    fixture.wait("the question", || fixture.shows("Remove user@owner.test?"));
    fixture.click("Keep connection");
    fixture.wait("the kept connection", || add.is_sensitive());
    fixture.set(
        "ssh-failure",
        "private-marker\nHost key verification failed.\n",
    );
    fixture.wait("the reason and the next action", || {
        fixture.shows("ssh_host_key_changed: ") && fixture.shows("choose Repair host key")
    });
    assert!(!fixture.shows("private-marker"));
    let repair = fixture.button("Repair host key").unwrap();
    assert!(repair.is_sensitive() && repair.has_css_class("suggested-action"));
    fixture.click("Remove connection");
    fixture.wait("the question", || fixture.shows("Remove user@owner.test?"));
    assert!(fixture.shows("The remote host and its yards are unchanged."));
    fixture.click("Keep connection");
    fixture.wait("the kept connection", || {
        fixture
            .button("Remove connection")
            .is_some_and(|remove| remove.is_sensitive())
    });
    assert!(fixture.stored("connections").contains("owner.test"));
    fixture.click("Remove connection");
    fixture.click("Remove");
    fixture.wait("the local owner", || {
        !fixture.shows("owner.test") && fixture.shows("Local owner / default")
    });
    assert!(!fixture.stored("connections").contains("owner.test"));
    // The crashed owner runs nothing any more, so closing does not ask.
    fixture.window().close();
    fixture.wait("the closed window", || fixture.app.windows().is_empty());
}

#[cfg(feature = "measurement")]
impl Fixture {
    /// Milliseconds of every measured latency of a kind, and how many are unknown.
    fn measured(&self, kind: &str) -> (Vec<u64>, u64) {
        self.probe.write(true);
        let trace: serde_json::Value =
            serde_json::from_slice(&fs::read(self.root.join("trace")).unwrap()).unwrap();
        self.unset("trace");
        let latencies = trace["latencies"].as_array().unwrap().iter();
        (
            latencies
                .filter(|latency| latency["kind"] == kind)
                .map(|latency| latency["micros"].as_u64().unwrap() / 1000)
                .collect(),
            trace["unknown"][kind].as_u64().unwrap(),
        )
    }
    fn inventories(&self) -> usize {
        let requests = fs::read_to_string(self.root.join("requests")).unwrap();
        requests
            .lines()
            .filter(|line| *line == "owner.inventory")
            .count()
    }
}

#[cfg(feature = "measurement")]
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_refresh_is_measured_to_its_own_answer() {
    let fixture = Fixture::open(&["default"]);
    fixture.refresh();
    let (first, unknown) = fixture.measured("local_request");
    assert_eq!((first.len(), unknown), (1, 0));

    // An event leads to a read of the client, to one of the window that this overtakes, and
    // to a second one. The user refreshes while that one waits for the owner.
    fixture.set("requests", "");
    fixture.set("hold-reads", "");
    fixture.set("change", "");
    for read in 1..3 {
        fixture.wait("the read", || fixture.inventories() == read);
        fixture.pump(Duration::from_millis(100));
        fixture.set("release-read", "");
    }
    fixture.wait("the automatic read", || fixture.inventories() == 3);
    fixture.button("Refresh").unwrap().emit_clicked();
    fixture.wait("the pending read", || !fixture.shows("Connected"));
    fixture.set("release-read", "");
    fixture.wait("the automatic answer", || fixture.shows("Connected"));
    fixture.pump(Duration::from_millis(300));
    assert_eq!(fixture.inventories(), 4, "the owner has the refresh");
    assert_eq!(
        fixture.measured("local_request"),
        (first.clone(), 1),
        "it still waits"
    );
    fixture.unset("hold-reads");
    fixture.wait("its latency", || {
        fixture.measured("local_request").0.len() == 2
    });
    let (both, unknown) = fixture.measured("local_request");
    assert!(both[1] >= 300 && unknown == 0, "{both:?} {unknown}");
}

#[cfg(feature = "measurement")]
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn nothing_is_measured_for_a_view_that_was_hidden_or_replaced() {
    let fixture = Fixture::open(&["default", "work"]);
    fixture.select(2);
    fixture.wait("a frame", || fixture.measured("selection").0.len() == 1);
    // Hidden in the same turn, before a frame showed the selection.
    fixture.select(1);
    fixture.click("Connect remote host");
    fixture.click("Cancel");
    fixture.wait("the workspace", || fixture.shows("Local owner / default"));
    fixture.pump(Duration::from_millis(300));
    let (selections, unknown) = fixture.measured("selection");
    assert_eq!((selections.len(), unknown), (1, 1));

    // The answer to the refresh puts another yard in the place of the selected one.
    fixture.select(2);
    fixture.wait("the yard", || fixture.shows("Local owner / work"));
    fixture.yards("yards", &["default"]);
    fixture.refresh();
    assert!(fixture.shows("Local owner / default"));
    assert_eq!(fixture.measured("local_request"), (vec![], 1));
    fixture.refresh();
    let (requests, unknown) = fixture.measured("local_request");
    assert_eq!((requests.len(), unknown), (1, 1));
}
