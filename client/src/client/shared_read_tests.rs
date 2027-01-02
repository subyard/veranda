use super::*;

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../contract/yard-rpc/v1/fixtures"
);

fn result(name: &str) -> Value {
    let bytes = std::fs::read(format!("{FIXTURES}/{name}.json")).unwrap();
    serde_json::from_slice::<Value>(&bytes).unwrap()["result"].take()
}
fn history(change: impl FnOnce(&mut Value)) -> Result<Server, NativeError> {
    let mut answer = result("host-sync-history");
    answer["fetch"] = json!("fresh");
    answer["commits"][0]["settings"][0]["scope"] = json!("shared");
    change(&mut answer);
    serde_json::from_value::<History>(answer)
        .unwrap()
        .incoming("example-owner", &Files::default())
}
fn news(change: impl FnOnce(&mut Value)) -> News {
    match history(change).unwrap() {
        Server::Answered(news) => news,
        other => panic!("{other:?}"),
    }
}
fn status(change: impl FnOnce(&mut Value)) -> Option<Link> {
    let mut answer = result("host-sync-status");
    let git = &mut answer["git"];
    for count in [
        "staged",
        "unstaged",
        "untracked",
        "conflicts",
        "ahead",
        "behind",
    ] {
        git[count] = json!(0);
    }
    git["relation"] = json!("current");
    git["worktree"] = json!("clean");
    change(&mut answer);
    link(&serde_json::from_value(answer).unwrap())
}

#[test]
fn only_a_fresh_answer_of_the_server_counts() {
    assert_eq!(news(|_| {}).behind, 1);
    for (reason, cause) in [
        ("network", Cause::Network),
        ("auth", Cause::SignIn),
        ("host-key", Cause::HostKey),
        ("later", Cause::Other),
    ] {
        let answer = history(|answer| {
            answer["fetch"] = json!("failed");
            answer["fetchFailure"] = json!(reason);
        });
        assert!(
            matches!(answer, Ok(Server::Failed(is)) if is == cause),
            "{reason}"
        );
    }
    for other in ["none", "unavailable", "later"] {
        let answer = history(|answer| answer["fetch"] = json!(other));
        assert!(
            matches!(answer, Ok(Server::Failed(Cause::Other))),
            "{other}"
        );
    }
}

#[test]
fn a_waiting_change_names_only_shared_values_that_are_whole() {
    let value = |change: fn(&mut Value)| {
        let news = news(|answer| change(&mut answer["commits"][0]["settings"][0]));
        news.changes[0].shared.get("YARD_IMAGE").cloned()
    };
    assert_eq!(
        value(|_| {}),
        Some(Some(SettingValue::Text("images:debian/13".into())))
    );
    assert_eq!(value(|it| it["scope"] = json!("host")), None);
    assert_eq!(value(|it| it["change"] = json!("deleted")), Some(None));
    assert_eq!(
        value(|it| it["valueTruncated"] = json!(true)),
        Some(Some(SettingValue::Hidden))
    );
    assert_eq!(
        value(|it| it["valueAvailable"] = json!(false)),
        Some(Some(SettingValue::Hidden))
    );
}

#[test]
fn a_cut_history_is_not_complete() {
    assert!(news(|_| {}).complete);
    assert!(!news(|answer| answer["more"] = json!(true)).complete);
    assert!(!news(|answer| answer["truncated"] = json!(true)).complete);
    assert!(!news(|answer| answer["behind"] = json!(2)).complete);
    assert!(!news(|answer| answer["commits"][0]["settingsOmitted"] = json!(1)).complete);
    assert!(history(|answer| answer["schemaVersion"] = json!(2)).is_err());
    let long = "x".repeat(300);
    assert!(history(|answer| answer["commits"][0]["writerHostId"] = json!(long)).is_err());
}

#[test]
fn the_copy_of_a_host_is_judged_by_its_git_state() {
    let copy = |change: fn(&mut Value)| match status(change) {
        Some(Link::Connected(copy)) => copy,
        other => panic!("{other:?}"),
    };
    let clean = copy(|_| {});
    assert_eq!((clean.unsent, clean.stuck), (false, None));
    assert!(copy(|answer| answer["git"]["ahead"] = json!(1)).unsent);
    assert_eq!(
        copy(|answer| answer["git"]["relation"] = json!("diverged")).stuck,
        Some(Stuck::Diverged)
    );
    let most = copy(|answer| {
        answer["git"]["staged"] = json!(u64::MAX);
        answer["git"]["unstaged"] = json!(1);
    });
    assert_eq!(most.stuck, Some(Stuck::Changed));
    assert_eq!(
        copy(|answer| answer["git"]["untracked"] = json!(1)).stuck,
        Some(Stuck::Changed)
    );
    assert!(matches!(
        status(|answer| answer["registration"] = json!("not-configured")),
        Some(Link::NotConnected)
    ));
    // A copy with changes and without a repository is not repaired by connecting it again.
    for (change, why) in [
        (
            (|answer| answer["recoveryRequired"] = json!(true)) as fn(&mut Value),
            Broken::Interrupted,
        ),
        (
            |answer| answer["git"]["available"] = json!(false),
            Broken::Unlinked,
        ),
        (
            |answer| {
                answer["git"]["available"] = json!(false);
                answer["git"]["head"] = json!("");
            },
            Broken::Unreadable,
        ),
        (|answer| answer["git"] = Value::Null, Broken::Unreadable),
        (
            |answer| answer["registration"] = json!("broken"),
            Broken::Unreadable,
        ),
    ] {
        assert_eq!(status(change), Some(Link::Broken(why)));
    }
    assert!(status(|answer| answer["registration"] = json!("later")).is_none());
}

#[test]
fn applied_follows_the_contract_and_not_the_silence_of_a_host() {
    let read = |change: fn(&mut Value)| {
        let mut answer = result("settings-applied");
        change(&mut answer);
        serde_json::from_value::<WireApplied>(answer)
            .unwrap()
            .accept()
    };
    let AppliedRead::Read {
        yards,
        tracked,
        complete: true,
    } = read(|_| {}).unwrap()
    else {
        panic!()
    };
    assert!(tracked.contains("DEV_SUDO") && !tracked.contains("E2E_VM_CPU"));
    assert_eq!(yards["build"].state, YardState::Stopped);
    assert!(yards["work"].differences.contains("DEV_SUDO"));
    assert!(yards["work"].differences.contains("AGENT_claude_CONFIG"));
    assert!(yards["research"].unknown.contains("DEV_SUDO"));
    let AppliedRead::Read { yards, .. } =
        read(|answer| answer["yards"][0]["state"] = json!("later")).unwrap()
    else {
        panic!()
    };
    assert_eq!(yards["default"].state, YardState::Unread);
    assert!(read(|answer| answer["schemaVersion"] = json!(2)).is_err());
    assert!(matches!(
        read(|answer| answer["inventoryValid"] = json!(false)),
        Ok(AppliedRead::Read {
            complete: false,
            ..
        })
    ));
}

#[test]
fn the_contents_of_a_file_never_get_past_the_reader() {
    let mut answer = result("settings-list");
    let setting = &mut answer["settings"][0];
    setting["kind"] = json!("file");
    setting["valueAvailable"] = json!(true);
    setting["value"] = json!("contents");
    for level in setting["provenance"].as_array_mut().unwrap() {
        level["valueAvailable"] = json!(true);
        level["value"] = json!("contents");
    }
    let list: SettingsList = serde_json::from_value(answer).unwrap();
    let (_, read) = reading(&list.settings[0]);
    assert!(read.file && read.value == Some(SettingValue::Hidden));
    let hidden = |layer: &Layer| layer.value == SettingValue::Hidden;
    assert!(read.layers.iter().all(hidden));
}

/// Whether a waiting change is for this host decides if its exception still protects it.
#[test]
fn a_waiting_change_is_its_own_unless_it_names_another_host() {
    let own = |change: fn(&mut Value)| {
        let news = news(|answer| {
            let setting = &mut answer["commits"][0]["settings"][0];
            setting["scope"] = json!("yard");
            change(setting);
        });
        news.changes[0].own.contains("YARD_IMAGE")
    };
    assert!(own(|_| {}));
    assert!(own(|it| it["scope"] = json!("host")));
    assert!(own(|it| it["scope"] = json!("later")));
    assert!(!own(|it| it["hostId"] = json!("another")));
    assert!(!own(|it| it["scope"] = json!("shared")));
    // Without a clear host or yard it counts as its own.
    assert!(own(|it| {
        it["hostId"] = json!("another");
        it.as_object_mut().unwrap().remove("yard");
    }));
    assert!(own(|it| {
        it.as_object_mut().unwrap().remove("hostId");
    }));
}

/// The list of the settings knows a file, whatever the history says.
#[test]
fn a_file_is_hidden_in_the_history_too() {
    let files = Files(BTreeSet::from(["YARD_IMAGE".to_owned()]));
    let mut answer = result("host-sync-history");
    answer["fetch"] = json!("fresh");
    answer["commits"][0]["settings"][0]["scope"] = json!("shared");
    let shown = |files: &Files| {
        let history = serde_json::from_value::<History>(answer.clone()).unwrap();
        let Server::Answered(news) = history.incoming("example-owner", files).unwrap() else {
            panic!()
        };
        news.changes[0].shared["YARD_IMAGE"].clone()
    };
    assert_ne!(shown(&Files::default()), Some(SettingValue::Hidden));
    assert_eq!(shown(&files), Some(SettingValue::Hidden));
}

/// Only a full and fresh list says which settings a host has not sent.
#[test]
fn what_is_not_sent_is_listed_in_full_or_not_at_all() {
    let listed = |change: &dyn Fn(&mut Value), ahead| {
        let mut answer = result("host-sync-history");
        answer["fetch"] = json!("fresh");
        answer["more"] = json!(false);
        answer["truncated"] = json!(false);
        let commit = &mut answer["commits"][0];
        commit["settingsOmitted"] = json!(0);
        commit["settings"][0]["scope"] = json!("shared");
        let mut older = commit.clone();
        older["settings"][0]["after"] = json!("older");
        answer["commits"] = json!([commit.clone(), older]);
        change(&mut answer);
        let history = serde_json::from_value::<History>(answer).unwrap();
        let host = "example-owner";
        history.outgoing(host, &Files::default(), ahead).unwrap()
    };
    let all = listed(&|_| {}, 2);
    let newest = all.values().next().unwrap().as_ref().unwrap();
    assert!(all.len() == 1 && newest.text() != Some("older"), "{all:?}");
    assert!(listed(&|_| {}, 3).is_empty());
    let parts: [&dyn Fn(&mut Value); 3] = [
        &|it| it["more"] = json!(true),
        &|it| it["fetch"] = json!("failed"),
        &|it| it["commits"][1]["settingsOmitted"] = json!(1),
    ];
    for part in parts {
        assert!(listed(part, 2).is_empty());
    }
}

#[test]
fn the_history_never_shows_the_contents_of_a_file() {
    let mut answer = result("host-sync-history");
    let setting = &mut answer["commits"][0]["settings"][0];
    setting["kind"] = json!("file");
    setting["scope"] = json!("shared");
    setting["valueAvailable"] = json!(true);
    setting["after"] = json!("contents");
    answer["fetch"] = json!("fresh");
    let history = serde_json::from_value::<History>(answer).unwrap();
    let news = history.incoming("example-owner", &Files::default());
    let shown = format!("{:?}", news.unwrap());
    let hides = !shown.contains("contents") && shown.contains("Hidden");
    assert!(hides, "{shown}");
}

#[test]
fn a_reading_keeps_only_places_with_a_value() {
    let mut answer = result("settings-list");
    let list: SettingsList = serde_json::from_value(answer.clone()).unwrap();
    for setting in &list.settings {
        let (name, read) = reading(setting);
        assert!(read.layers.is_sorted_by_key(|layer| layer.place), "{name}");
        let unset = |status: &ProvenanceStatus| *status == ProvenanceStatus::Unset;
        let set = setting.provenance.iter().filter(|it| !unset(&it.status));
        assert_eq!(read.layers.len(), set.count(), "{name}");
    }
    answer["settings"][0]["kind"] = json!("later");
    answer["settings"][0]["merge"] = json!("union");
    let list: SettingsList = serde_json::from_value(answer).unwrap();
    let (_, read) = reading(&list.settings[0]);
    assert!(read.adds_up && !read.editable);
}

/// "Keep this host's value" saves one of its own there.
#[test]
fn a_reading_knows_whether_the_host_can_have_its_own() {
    let own = |change: fn(&mut Value)| {
        let mut answer = result("settings-list");
        let setting = &mut answer["settings"][0];
        for (name, value) in [("editable", json!(true)), ("kind", json!("scalar"))] {
            setting[name] = value;
        }
        setting["type"] = json!("string");
        setting["scopes"] = json!(["shared", "host"]);
        change(setting);
        let list: SettingsList = serde_json::from_value(answer).unwrap();
        reading(&list.settings[0]).1.own
    };
    assert!(own(|_| {}));
    assert!(!own(|it| it["scopes"] = json!(["shared", "yard"])));
    assert!(!own(|it| it["editable"] = json!(false)));
    assert!(!own(|it| it["type"] = json!("absolute-path")));
    assert!(!own(|it| it["type"] = json!("regular-file")));
    assert!(!own(|it| it["type"] = json!("executable")));
}

#[test]
fn a_page_shows_a_setting_with_its_title_and_agrees_only_with_the_same_places() {
    let list: SettingsList = serde_json::from_value(result("settings-list")).unwrap();
    let setting = &list.settings[0];
    let (name, shown) = reading(setting);
    assert_eq!(shown.title, crate::words::title(&name).0);
    let mut read = HostRead {
        kept: false,
        host_id: "a".into(),
        subyard: Subyard::default(),
        yards: vec![YardRead {
            name: "default".into(),
            running: Running::Yes,
            settings: Ok([(name.clone(), shown)].into()),
        }],
        link: Ok(Link::NotConnected),
        server: Server::NotAsked,
        applied: AppliedRead::NotAsked,
    };
    assert!(read.agrees(setting));
    let settings = read.yards[0].settings.as_mut().unwrap();
    settings.get_mut(&name).unwrap().layers.pop();
    assert!(!read.agrees(setting));
}

/// What the host remembers of the server can be older than the answer, in both directions.
#[test]
fn a_fresh_answer_decides_how_the_copy_stands() {
    let judged = |unsent, stuck, ahead, behind| {
        let mut copy = Copy {
            address: String::new(),
            behind: 0,
            unsent,
            stuck,
        };
        let news = News {
            ahead,
            behind,
            ..News::default()
        };
        copy.settle(&news);
        assert_eq!(copy.behind, behind);
        (copy.unsent, copy.stuck)
    };
    let (diverged, changed) = (Some(Stuck::Diverged), Some(Stuck::Changed));
    assert_eq!(judged(true, None, 1, 1), (true, diverged));
    assert_eq!(judged(true, diverged, 0, 1), (false, None));
    assert_eq!(judged(true, None, 0, 0), (false, None));
    assert_eq!(judged(false, None, 1, 0), (true, None));
    assert_eq!(judged(true, changed, 0, 1), (false, changed));
    // Files that were changed by hand are named first: no answer of the server changes that.
    let both = status(|answer| {
        answer["git"]["relation"] = json!("diverged");
        answer["git"]["unstaged"] = json!(1);
    });
    let Some(Link::Connected(copy)) = both else {
        panic!()
    };
    assert_eq!(copy.stuck, changed);
}

/// Two hosts with released engines and one repository, all in a temporary directory. The setting
/// takes effect with the next command, so no yard is needed.
#[cfg(target_os = "linux")]
mod engines {
    use super::*;
    use crate::shared::joining::{connect, joins, Repository};
    use crate::shared::plan::{ended, save_for_all, take_shared, way_out, Action, Keep, Request};
    use crate::shared::state::{cell, next, still, Host, HostKey, State, Still};
    use crate::transport::transport_tests::OwnerFixture;
    use std::path::Path;

    const SETTING: &str = "E2E_VM_BOOT_TIMEOUT";

    /// A client of its own for each host, so both use the path of this computer.
    struct Machine {
        client: Arc<Client>,
        events: mpsc::Receiver<VerandaEvent>,
        _store: OwnerFixture,
    }
    struct Trial {
        root: PathBuf,
        _root: OwnerFixture,
        machines: Vec<Machine>,
    }
    fn key(at: usize) -> HostKey {
        HostKey((at == 1).then(|| "b".into()))
    }
    fn ask(words: &[&str]) -> Request {
        Request {
            yard: None,
            command: "config".into(),
            arguments: words.iter().map(|it| (*it).to_owned()).collect(),
        }
    }
    /// What the plan says about its changes.
    fn says(plan: &OperationPlan) -> Vec<String> {
        let steps = plan.steps.iter().filter(|step| step.decision != "skip");
        steps.filter_map(|step| step.consequence.clone()).collect()
    }
    fn has(said: &[String], parts: &[&str]) -> bool {
        let has = |line: &String| parts.iter().all(|part| line.contains(part));
        said.iter().any(has)
    }
    fn private(path: &Path) {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(path).unwrap();
    }
    /// Never the settings, Git identity or keys of this machine.
    fn isolated(root: &Path, mut command: Command, at: usize) -> Command {
        let root = root.join(format!("host-{at}"));
        let home = root.join("home");
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C")
            .env("HOME", &home)
            .env("SUBYARD_OPERATOR_HOME", &home)
            .env("SUBYARD_CONFIG_HOME", root.join("config"))
            .env("SUBYARD_HOME", root.join("data"))
            .env("SUBYARD_NO_AUDIT", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
            .env("GIT_SSH_COMMAND", "/bin/false");
        command
    }
    fn machines(root: &Path, engines: [&str; 2]) -> Vec<Machine> {
        let machine = |(at, engine): (usize, &str)| {
            let store = OwnerFixture::new();
            let (send, events) = mpsc::channel();
            let send = Mutex::new(send);
            let emit = move |event| {
                let _ = send.lock().unwrap().send(event);
            };
            let client = Client::new(store.store_root(), Arc::new(emit));
            let (engine, root) = (engine.to_owned(), root.to_owned());
            let owner = move |yard: Option<&str>| {
                let mut command = isolated(&root, Command::new(&engine), at);
                command.args(yard.iter().flat_map(|yard| ["-Y", yard]));
                command.args(["rpc", "--stdio"]);
                command
            };
            assert!(client.owner.set(Box::new(owner)).is_ok());
            Machine {
                client,
                events,
                _store: store,
            }
        };
        engines.into_iter().enumerate().map(machine).collect()
    }
    impl Trial {
        fn new(engines: [&str; 2]) -> Self {
            let mut trial = Self::apart(engines);
            let address = trial.address();
            trial.make(
                0,
                &["sync", "connect", &address, "--init", "--host-id", "alpha"],
            );
            trial.make(1, &["sync", "connect", &address, "--host-id", "beta"]);
            trial.reopen(engines);
            trial
        }
        /// An empty repository, and two hosts that are not connected to it. Each has a value of its own.
        fn apart(engines: [&str; 2]) -> Self {
            let store = OwnerFixture::new();
            let root: PathBuf = store.store_root().parent().unwrap().into();
            for at in 0..2 {
                private(&root.join(format!("host-{at}")));
                let home = root.join(format!("host-{at}/home"));
                private(&home);
                let identity = "[user]\n\tname = Sample\n\temail = sample@example.invalid\n";
                std::fs::write(home.join(".gitconfig"), identity).unwrap();
            }
            let mut trial = Self {
                machines: machines(&root, engines),
                root,
                _root: store,
            };
            let made = trial
                .isolated(Command::new("git"), 0)
                .args(["init", "-q", "--bare", "-b", "main"])
                .arg(trial.root.join("repo.git"))
                .status();
            assert!(made.unwrap().success());
            // A session that made the first change of a new installation can make no other one.
            for at in 0..2 {
                trial.make(
                    at,
                    &["set", "E2E_VM_CPU", "2", "--scope", "host", "--local"],
                );
            }
            trial.reopen(engines);
            trial
        }
        fn add_yard(&self, at: usize, name: &str, settings: &str) {
            let yards = self.root.join(format!("host-{at}/config/yards"));
            if !yards.exists() {
                private(&yards);
            }
            private(&yards.join(name));
            let file = yards.join(name).join("config.env");
            std::fs::write(&file, settings).unwrap();
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o600);
            std::fs::set_permissions(&file, mode).unwrap();
        }
        fn address(&self) -> String {
            format!("file://{}", self.root.join("repo.git").display())
        }
        /// The name that a host got is another identity for a session.
        fn reopen(&mut self, engines: [&str; 2]) {
            self.machines = machines(&self.root, engines);
        }
        /// What is in force in each yard.
        fn in_force(&self, at: usize) -> BTreeMap<(String, String), Option<SettingValue>> {
            let read = self.read(at).unwrap();
            let yards = read.yards.iter().flat_map(|yard| {
                let settings = yard.settings.as_ref().unwrap().iter();
                settings.map(|(name, is)| ((yard.name.clone(), name.clone()), is.value.clone()))
            });
            yards.collect()
        }
        fn isolated(&self, command: Command, at: usize) -> Command {
            isolated(&self.root, command, at)
        }
        fn read(&self, at: usize) -> Result<HostRead, String> {
            let ask = AlsoAsk {
                server: true,
                unsent: true,
                ..AlsoAsk::default()
            };
            let read = self.machines[at].client.shared_host(None, ask);
            read.map_err(|error| error.message)
        }
        fn row(&self, at: usize) -> (State, String, Option<Action>) {
            let mut host = Host::new(key(at), "sample");
            let number = host.ask();
            host.answered(number, self.read(at));
            let cell = cell(SETTING, &host).unwrap();
            let value = cell.value.as_ref().and_then(SettingValue::text);
            (cell.state, value.unwrap_or_default().into(), cell.action)
        }
        /// Takes the one action of the row, which has to be this one.
        fn act(&self, at: usize, words: &str) {
            let action = self.row(at).2.unwrap();
            let request = action.request(SETTING).unwrap();
            assert_eq!(request.arguments.join(" "), words);
            let plan = self.plan(at, &request).unwrap();
            assert_eq!(self.execute(at, &plan), "done");
        }
        fn plan(&self, at: usize, request: &Request) -> Result<OperationPlan, NativeError> {
            let (yard, command) = (request.yard.clone(), request.command.clone());
            let client = &self.machines[at].client;
            client.plan(None, yard, command, request.arguments.clone())
        }
        /// "done", or the code of the failure.
        fn execute(&self, at: usize, plan: &OperationPlan) -> String {
            let Machine { client, events, .. } = &self.machines[at];
            let started = match client.execute(&plan.plan_id, &plan.digest, true) {
                Ok(started) => started,
                Err(error) => return error.code,
            };
            loop {
                let event = events.recv_timeout(Duration::from_secs(60)).unwrap();
                if event.operation_id.as_ref() != Some(&started.operation_id) {
                    continue;
                }
                match event.state.as_str() {
                    "completed" => return "done".into(),
                    "failed" | "cancelled" | "unknown" => {
                        return event.error.map_or_else(String::new, |error| error.code)
                    }
                    _ => {}
                }
            }
        }
        fn make(&self, at: usize, arguments: &[&str]) {
            let plan = self.plan(at, &ask(arguments)).unwrap();
            assert_eq!(self.execute(at, &plan), "done", "{arguments:?}");
        }
        fn git(&self, at: usize, arguments: &[&str]) -> String {
            let checkout = format!("host-{at}/home/.local/share/subyard-config");
            let mut git = self.isolated(Command::new("git"), at);
            let git = git.arg("-C").arg(self.root.join(checkout));
            String::from_utf8(git.args(arguments).output().unwrap().stdout).unwrap()
        }
        /// A save that the server refuses, so its commit waits on the host.
        fn save_unsent(&self, at: usize) {
            self.refuse_changes(true);
            let save = ["set", SETTING, "600", "--scope", "shared", "--git"];
            let plan = self.plan(at, &ask(&save)).unwrap();
            assert_eq!(self.execute(at, &plan), "owner_request_failed");
            self.refuse_changes(false);
        }
        /// The server takes nothing meanwhile.
        fn refuse_changes(&self, refuse: bool) {
            let hook = self.root.join("repo.git/hooks/pre-receive");
            if !refuse {
                return std::fs::remove_file(&hook).unwrap();
            }
            std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
            std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(&hook, mode).unwrap();
        }
    }
    /// The minimum release and the current one.
    fn released() -> [String; 2] {
        let engines = std::env::var("VERANDA_TEST_ENGINES").expect(
            "VERANDA_TEST_ENGINES lists VERSION=PATH engines; run python3 dev/check-veranda.py",
        );
        let find = |minimum: bool| {
            let mut pairs = engines.split(',').filter_map(|pair| pair.split_once('='));
            let is = |version| version == crate::compatibility::MINIMUM_RELEASE;
            let found = pairs.find(|(version, _)| is(*version) == minimum);
            found.expect("both locked engines").1.to_owned()
        };
        [find(true), find(false)]
    }
    /// The steps of the user for one setting on two hosts, each as the page offers it.
    #[test]
    fn released_engines_make_a_setting_the_same_host_by_host() {
        let [previous, current] = released();
        for version in [&current, &previous] {
            let trial = Trial::new([&current, version]);
            trial.make(1, &["set", SETTING, "500", "--scope", "host", "--local"]);
            let mut hosts = [0, 1].map(|at| Host::new(key(at), "sample"));
            for (at, host) in hosts.iter_mut().enumerate() {
                let number = host.ask();
                assert!(host.answered(number, trial.read(at)));
            }
            let does = |hosts: &mut [Host], at: usize, request: &Request| {
                hosts[at].changing();
                let plan = trial.plan(at, request).unwrap();
                assert_eq!(trial.execute(at, &plan), "done", "{request:?}");
                for (host, number) in ended(&key(at), request, true, hosts) {
                    let at = usize::from(host == key(1));
                    assert!(hosts[at].answered(number, trial.read(at)));
                }
            };
            // What is offered until nothing is, each time by the other host.
            let follow = |hosts: &mut [Host], steps: &[String]| {
                for step in steps {
                    let row = next(SETTING, hosts).unwrap();
                    let request = row.action.unwrap().request(SETTING).unwrap();
                    assert_eq!((row.host, &request.arguments.join(" ")), (key(1), step));
                    does(hosts, 1, &request);
                }
                assert!(next(SETTING, hosts).is_none());
            };
            let shows = |host: &Host| {
                let cell = cell(SETTING, host).unwrap();
                let value = cell.value.as_ref().and_then(SettingValue::text);
                (cell.state, value.unwrap_or_default().to_owned())
            };
            does(&mut hosts, 0, &save_for_all(SETTING, Some("600")));
            let receive = "sync pull".to_owned();
            let remove = format!("unset {SETTING} --scope host --local");
            follow(&mut hosts, &[receive.clone(), remove]);
            for host in &hosts {
                assert_eq!(shows(host), (State::Shared, "600".into()));
            }

            // Not shared any more; one host keeps the value.
            does(&mut hosts, 0, &save_for_all(SETTING, None));
            assert_eq!(shows(&hosts[0]), (State::Default, "300".into()));
            let Keep::Offered(keeps) = cell(SETTING, &hosts[1]).unwrap().keep else {
                panic!()
            };
            does(&mut hosts, 1, &keeps);
            // Its own answer or its missing one says that something waits.
            does(&mut hosts, 1, &ask(&["sync", "pull"]));
            assert_eq!(shows(&hosts[1]), (State::NotShared, "600".into()));
            assert!(next(SETTING, &hosts).is_none());
        }
    }

    /// Two hosts and an empty repository: what the user does on the page "Shared settings".
    #[test]
    fn released_engines_start_the_list_in_an_empty_repository_and_a_second_host_joins() {
        let [previous, current] = released();
        for engines in [[&*current, &*previous], [&*previous, &*current]] {
            // The list is empty, or has a value that the second host has not and one that it hides.
            for shared in [
                &[][..],
                &[
                    (SETTING, "600"),
                    ("E2E_VM_CPU", "4"),
                    ("E2E_VM_DISK", "40GiB"),
                ],
            ] {
                let mut trial = Trial::apart(engines);
                // The second yard has a template and a value of its own.
                let yard = "YARD_KIND=container\nYARD_TEMPLATE=test-vms\nSSH_PORT=64001\nE2E_VM_DISK=30GiB\n";
                for at in 0..2 {
                    trial.add_yard(at, "lab", yard);
                }
                let before = [0, 1].map(|at| trial.in_force(at));
                let mut start = connect(&trial.address(), Repository::Empty);
                // Both hosts are this computer, so one of them needs another name.
                let id = |at| trial.read(at).unwrap().host_id;
                assert_eq!(id(0), id(1));
                start
                    .arguments
                    .extend(["--host-id", "alpha"].map(Into::into));
                let plan = trial.plan(0, &start).unwrap();
                assert_eq!(trial.execute(0, &plan), "done");
                trial.reopen(engines);
                assert_eq!(trial.in_force(0), before[0]);
                let first = trial.read(0).unwrap();
                assert!(first.is_fresh() && !first.copy().unwrap().unsent);

                for (name, value) in shared {
                    trial.make(0, &["set", name, value, "--scope", "shared", "--git"]);
                }
                let told = joins(&trial.read(1).unwrap(), &trial.read(0).unwrap()).unwrap();
                let join = connect(&trial.address(), Repository::HasList);
                let plan = trial.plan(1, &join).unwrap();
                assert_eq!(trial.execute(1, &plan), "done");
                // Exactly the values that were named before the plan are others now.
                let mut expected = before[1].clone();
                for change in &told.changes {
                    for yard in &change.yards {
                        let at = (yard.clone(), change.name.clone());
                        assert!(expected.insert(at, Some(change.after.clone())).is_some());
                    }
                }
                assert_eq!(trial.in_force(1), expected);
                assert!(told.unknown.is_empty() && told.unclear.is_empty());
                let texts: Vec<_> = told.changes.iter().map(|it| &*it.text).collect();
                if shared.is_empty() {
                    assert_eq!((texts.len(), told.hides.len()), (0, 0));
                } else {
                    assert_eq!(
                        texts,
                        [
                            "20GiB now, 40GiB afterwards (yard default)",
                            "300 now, 600 afterwards"
                        ]
                    );
                    assert_eq!(told.hides.len(), 2);
                }
                for at in 0..2 {
                    let read = trial.read(at).unwrap();
                    assert!(read.is_fresh() && read.copy().unwrap().behind == 0);
                }
            }
        }
    }

    /// Each of these refusals has the same code and no typed reason, so the user is asked which case it
    /// is, and every likely cause is named.
    #[test]
    fn released_engines_name_no_reason_for_a_connection_that_does_not_fit() {
        for engine in released() {
            let trial = Trial::apart([&engine, &engine]);
            let refused = |at, repository| {
                let request = connect(&trial.address(), repository);
                let error = trial.plan(at, &request).map(drop).unwrap_err();
                assert_eq!(error.code, "plan_failed");
                assert!(error.refusals.is_none());
            };
            refused(0, Repository::HasList);
            let identity = trial.root.join("host-0/home/.gitconfig");
            let saved = std::fs::read(&identity).unwrap();
            std::fs::write(&identity, "").unwrap();
            refused(0, Repository::Empty);
            std::fs::write(&identity, saved).unwrap();
            let start = connect(&trial.address(), Repository::Empty);
            let plan = trial.plan(0, &start).unwrap();
            assert_eq!(trial.execute(0, &plan), "done");
            refused(1, Repository::Empty);
            // A host that joins needs no name for Git.
            std::fs::write(trial.root.join("host-1/home/.gitconfig"), "").unwrap();
            let join = connect(&trial.address(), Repository::HasList);
            assert!(trial.plan(1, &join).is_ok());
        }
    }

    /// The server takes no first change. Subyard has no way out for that host, but another one can start
    /// the list in the repository, which is still empty.
    #[test]
    fn a_first_change_that_the_server_refuses_leaves_the_repository_to_another_host() {
        for engine in released() {
            let trial = Trial::apart([&engine, &engine]);
            let before = trial.in_force(0);
            let start = connect(&trial.address(), Repository::Empty);
            let plan = trial.plan(0, &start).unwrap();
            trial.refuse_changes(true);
            assert_eq!(trial.execute(0, &plan), "owner_request_failed");
            trial.refuse_changes(false);
            let broken = || trial.read(0).unwrap().link == Ok(Link::Broken(Broken::Unlinked));
            assert!(broken() && trial.in_force(0) == before);
            assert!(trial.plan(0, &start).is_err());
            let plan = trial.plan(1, &start).unwrap();
            assert_eq!(trial.execute(1, &plan), "done");
            trial.make(0, &["sync", "connect", &trial.address()]);
            assert!(broken(), "connecting it again does not repair it");
        }
    }

    #[test]
    fn a_copy_that_is_gone_comes_back_by_connecting_the_same_repository() {
        for engine in released() {
            let trial = Trial::new([&engine, &engine]);
            let copy = trial.root.join("host-1/home/.local/share/subyard-config");
            std::fs::rename(&copy, trial.root.join("moved")).unwrap();
            let link = || trial.read(1).unwrap().link;
            assert_eq!(link(), Ok(Link::Broken(Broken::Unreadable)));
            trial.make(1, &["sync", "connect", &trial.address()]);
            assert!(matches!(link(), Ok(Link::Connected(_))));
        }
    }

    /// Nobody but the plan tells of it, and the plan names only the file.
    #[test]
    fn a_host_that_joins_again_gets_its_old_exceptions_back() {
        let [_, current] = released();
        let mut trial = Trial::new([&current, &current]);
        trial.make(1, &["set", SETTING, "700", "--scope", "host", "--git"]);
        // As on a computer that was set up anew with the same name.
        for part in ["host-1/config", "host-1/data", "host-1/home/.local"] {
            let _ = std::fs::remove_dir_all(trial.root.join(part));
        }
        trial.reopen([&current, &current]);
        let address = trial.address();
        let join = ask(&["sync", "connect", &address, "--host-id", "beta"]);
        let said = says(&trial.plan(1, &join).unwrap());
        assert!(has(&said, &["add .sync/settings/config.env"]), "{said:?}");
        assert!(!has(&said, &["700"]), "{said:?}");
    }

    /// A value in each of the six places. The value in force stays until the last removal.
    #[test]
    fn a_released_engine_empties_the_places_from_the_weakest() {
        let [_, current] = released();
        let trial = Trial::new([&current, &current]);
        let places = [
            ("shared", "--git", "400"),
            ("host", "--git", "500"),
            ("yard", "--git", "600"),
            ("shared", "--local", "700"),
            ("host", "--local", "800"),
            ("yard", "--local", "900"),
        ];
        for (scope, target, value) in places {
            let mut save = ask(&["set", SETTING, value, "--scope", scope, target]);
            save.yard = (scope == "yard").then(|| "default".into());
            let plan = trial.plan(0, &save).unwrap();
            assert_eq!(trial.execute(0, &plan), "done", "{scope} {target}");
        }
        for (scope, target, _) in &places[1..] {
            let read = trial.read(0).unwrap();
            let value = read.any(SETTING).unwrap().value.clone();
            assert_eq!(value, Some(SettingValue::Text("900".into())));
            let pull = if *target == "--git" { " --pull" } else { "" };
            trial.act(
                0,
                &format!("unset {SETTING} --scope {scope} {target}{pull}"),
            );
        }
        assert_eq!(trial.row(0), (State::Shared, "400".into(), None));
    }

    /// The plan is the only place where the user sees what arrives and what is replaced.
    #[test]
    fn released_engines_list_what_arrives_and_what_is_replaced() {
        let [_, current] = released();
        let trial = Trial::new([&current, &current]);
        trial.make(1, &["set", SETTING, "600", "--scope", "shared", "--git"]);
        let other = ["set", "E2E_VM_CPU", "5", "--scope", "shared", "--git"];
        trial.make(1, &other);
        let said = says(&trial.plan(0, &ask(&["sync", "pull"])).unwrap());
        assert!(has(&said, &[SETTING, "not set -> \"600\""]), "{said:?}");
        assert!(has(&said, &["E2E_VM_CPU", "not set -> \"5\""]), "{said:?}");
        let save = save_for_all(SETTING, Some("900"));
        let said = says(&trial.plan(0, &save).unwrap());
        assert!(
            has(&said, &["replace", SETTING, "\"600\"", "\"900\""]),
            "{said:?}"
        );
        assert!(has(&said, &["receive", "E2E_VM_CPU", "\"5\""]), "{said:?}");
        // Without `--pull` a host that is behind cannot save.
        assert!(trial
            .plan(
                0,
                &ask(&["set", SETTING, "900", "--scope", "shared", "--git"])
            )
            .is_err());
    }

    /// Whatever changes after the plan, on the server or on the host, nothing is written. What changed before
    /// it is not noticed, so a dialog compares its value with a new answer first.
    #[test]
    fn released_engines_refuse_a_plan_that_is_out_of_date() {
        let [previous, current] = released();
        for version in [&current, &previous] {
            let trial = Trial::new([version, &current]);
            let newer = |value| {
                trial.make(1, &["sync", "pull"]);
                trial.make(1, &["set", SETTING, value, "--scope", "shared", "--git"]);
            };
            newer("600");
            let requests = [ask(&["sync", "pull"]), save_for_all(SETTING, Some("900"))];
            for (request, value) in requests.iter().zip(["700", "800"]) {
                let plan = trial.plan(0, request).unwrap();
                newer(value);
                assert_eq!(trial.execute(0, &plan), "plan_stale", "{request:?}");
                assert_eq!(trial.row(0).1, "300");
            }
            trial.make(0, &["sync", "pull"]);
            for (at, words) in [
                &["set", SETTING, "900", "--scope", "shared", "--git"][..],
                &["set", SETTING, "900", "--scope", "host", "--local"],
                &["unset", SETTING, "--scope", "host", "--local"],
            ]
            .into_iter()
            .enumerate()
            {
                let shown = trial.read(0).unwrap();
                let plan = trial.plan(0, &ask(words)).unwrap();
                assert_eq!(
                    still(SETTING, &shown, &trial.read(0).unwrap()),
                    Still::Unchanged
                );
                let value = (500 + at).to_string();
                trial.make(0, &["set", SETTING, &value, "--scope", "host", "--local"]);
                assert_eq!(trial.execute(0, &plan), "plan_stale", "{words:?}");
                assert_eq!(trial.row(0).1, value);
                assert_eq!(
                    still(SETTING, &shown, &trial.read(0).unwrap()),
                    Still::Changed
                );
            }
        }
    }

    #[test]
    fn released_engines_change_nothing_in_git_while_a_commit_waits() {
        let [previous, current] = released();
        for version in [&current, &previous] {
            let trial = Trial::new([version, &current]);
            trial.save_unsent(0);
            let row = (State::NotSent, "600".into(), Some(Action::Send));
            assert_eq!(trial.row(0), row);
            let read = trial.read(0).unwrap();
            let unsent = match &read.server {
                Server::Answered(news) => {
                    let list = news.unsent.as_ref().unwrap();
                    list.get(SETTING).cloned().flatten()
                }
                _ => None,
            };
            assert_eq!(unsent, Some(SettingValue::Text("600".into())));
            // The list costs one more look at the server, so it comes only when asked for.
            let short = AlsoAsk {
                server: true,
                ..AlsoAsk::default()
            };
            let read = trial.machines[0].client.shared_host(None, short).unwrap();
            assert!(read.copy().unwrap().unsent);
            assert!(!matches!(&read.server, Server::Answered(news) if news.unsent.is_some()));
            let save = ["set", "E2E_VM_CPU", "7", "--scope", "shared", "--git"];
            assert!(trial.plan(0, &ask(&save)).is_err());
            assert!(trial.plan(0, &save_for_all(SETTING, None)).is_err());
            // On the host itself it can be changed.
            assert!(trial
                .plan(
                    0,
                    &ask(&["set", SETTING, "500", "--scope", "host", "--local"])
                )
                .is_ok());
            trial.make(0, &["sync", "push"]);
            assert_eq!(trial.row(0).0, State::Shared);
        }
    }

    /// Nothing is deleted or sent.
    #[test]
    fn released_engines_set_aside_what_a_diverged_host_has() {
        let [previous, current] = released();
        for version in [&current, &previous] {
            let trial = Trial::new([version, &current]);
            trial.save_unsent(0);
            let own = trial.git(0, &["rev-parse", "HEAD"]);
            trial.make(1, &["set", "E2E_VM_CPU", "9", "--scope", "shared", "--git"]);
            let by_hand = "host-0/home/.local/share/subyard-config/by-hand.txt";
            std::fs::write(trial.root.join(by_hand), "Sample").unwrap();
            assert_eq!(trial.row(0).0, State::Stuck);
            assert_eq!(trial.row(0).2, Some(Action::TakeShared));
            // Subyard refuses to receive and offers the other step.
            let refused = trial.plan(0, &take_shared()).map(drop).unwrap_err();
            let plan = trial.plan(0, &way_out(&refused).unwrap()).unwrap();
            let said = says(&plan);
            assert!(
                has(&said, &["set aside 1 local commit and 1 uncommitted file"]),
                "{said:?}"
            );
            assert!(has(&said, &[SETTING, "\"600\" -> not set"]), "{said:?}");
            assert_eq!(trial.execute(0, &plan), "done");
            assert_eq!(trial.row(0), (State::Default, "300".into(), None));
            let kept = trial.git(0, &["log", "--all", "--format=%H", "--name-only"]);
            assert!(
                kept.contains(own.trim()) && kept.contains("by-hand.txt"),
                "{kept}"
            );
            let server = trial.git(0, &["ls-remote", "origin"]);
            assert!(
                server.lines().count() == 2 && !server.contains(own.trim()),
                "{server}"
            );
        }
    }

    /// The server has the save, and the host did not see that it arrived. Its own Git counts it until
    /// the next save or receive, and Subyard plans on what the server has.
    #[test]
    fn released_engines_save_with_an_old_view_of_the_server() {
        let [_, current] = released();
        for newer in [false, true] {
            let trial = Trial::new([&current, &current]);
            trial.make(0, &["set", SETTING, "600", "--scope", "shared", "--git"]);
            trial.make(1, &["sync", "pull"]);
            if newer {
                let other = ["set", "E2E_VM_CPU", "5", "--scope", "shared", "--git"];
                trial.make(1, &other);
            }
            let upstream = trial.git(0, &["rev-parse", "--symbolic-full-name", "@{u}"]);
            trial.git(0, &["update-ref", upstream.trim(), "HEAD~1"]);
            let counts = || trial.git(0, &["rev-list", "--left-right", "--count", "HEAD...@{u}"]);
            assert_eq!(counts(), "1\t0\n");
            // Neither sending nor receiving nothing brings its view up to date.
            if !newer {
                for word in ["push", "pull"] {
                    trial.make(0, &["sync", word]);
                    assert_eq!(counts(), "1\t0\n", "{word}");
                }
            }
            let read = trial.read(0).unwrap();
            let copy = read.copy().unwrap();
            let is = (copy.unsent, copy.behind, copy.stuck);
            assert_eq!(is, (false, u64::from(newer), None));
            assert_eq!(trial.row(0).0, State::Shared);
            let plan = trial.plan(0, &save_for_all(SETTING, Some("900"))).unwrap();
            assert_eq!(trial.execute(0, &plan), "done");
            assert_eq!(counts(), "0\t0\n");
        }
    }
}
