//! Changes with an invented secret on scripted streams, with the list that the owner's session
//! answers. No secret stands in the source, where a secret scanner would find it.
use super::client_tests::ManagerFixture;
use super::*;
use crate::credentials::{self, Change, Finished, NewCredential, Seen};
use crate::profile_setup::{self, Form, Next, Progress, Step};
use crate::protected::protected_tests::{contains, files, StreamOwner};
use crate::protected::{Kind, Secret};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// The credential of the public fixture.
const ID: &str = "cred-0123456789abcdef0123456789abcdef";

fn value() -> String {
    ["INVENTED", "secret", "91"].join("-")
}
fn secret() -> Secret {
    crate::secret_input::typed(value(), 100).unwrap()
}
/// A stream whose plan names a reader.
fn stream(kind: Kind, then: &[&str]) -> StreamOwner {
    let planned = json!({"consequences": ["host example-owner can read the value"]});
    StreamOwner::new(kind, then).with("planned", planned)
}
/// Puts an answer of the session beside the owner.
fn answers(fixture: &ManagerFixture, method: &str, answer: &Value) {
    let name = format!("answer-{method}");
    let path = fixture.owner.store_root().with_file_name(name);
    std::fs::write(path, answer.to_string()).unwrap();
}
fn ledger() -> Value {
    tests::fixture("credential-status")
}
/// The list with one more credential.
fn with(label: &str, id: &str) -> Value {
    let mut list = ledger();
    let mut new = list["credentials"][0].clone();
    new["label"] = json!(label);
    new["credentialId"] = json!(id);
    list["credentials"].as_array_mut().unwrap().push(new);
    list
}
fn with_heads(head: &str) -> Value {
    let mut list = ledger();
    list["credentials"][0]["heads"] = json!([head]);
    list
}
fn add(label: &str) -> Change {
    Change::Add(NewCredential::new(label, Some("token")).unwrap())
}
fn planned(
    fixture: &ManagerFixture,
    owner: &StreamOwner,
    change: Change,
) -> Result<credentials::Review, NativeError> {
    let origin = credentials::prepare(&fixture.client, None, change)?;
    let stream = fixture.client.plan_on_stream(
        fixture.session.clone(),
        owner.command(),
        origin.request(),
        None,
        &Default::default(),
    )?;
    origin.review(stream)
}

#[test]
fn a_change_reads_the_list_first_and_shows_who_can_read_the_secret() {
    let fixture = ManagerFixture::new("manager-offers-all");
    let readers = ["host example-owner can read the value", "host b can read"];
    let owner = stream(Kind::Credential, &["ready", "take", "ok"])
        .with("planned", json!({"consequences": readers}));
    let review = planned(&fixture, &owner, add("example-token")).unwrap();
    assert_eq!(review.plan().consequences(), readers);
    let same: Vec<_> = review.same_name().iter().map(|same| same.id()).collect();
    assert_eq!(same, [ID], "another one would be stored beside it");
    assert!(matches!(review.confirm(secret()), Finished::Done));
    assert_eq!(owner.file("received"), value().as_bytes());
    assert_eq!(
        owner.frames()[0]["params"]["arguments"],
        json!(["add", "example-token", "--kind", "token"])
    );

    let owner = stream(Kind::Credential, &["ready", "take", "ok"]);
    let review = planned(&fixture, &owner, Change::Replace(ID.into())).unwrap();
    assert!(review.same_name().is_empty());
    assert!(matches!(review.confirm(secret()), Finished::Done));
    assert_eq!(
        owner.frames()[0]["params"]["arguments"],
        json!(["rotate", ID])
    );

    // Nobody named: the plan is not offered.
    let owner = stream(Kind::Credential, &["ready", "take", "ok"])
        .with("planned", json!({"consequences": []}));
    let refused = planned(&fixture, &owner, add("new")).err().unwrap();
    assert_eq!(refused.code, "readers_unknown");
    owner.assert_ends();
    assert_eq!(owner.frames().len(), 1);
}

#[test]
fn after_an_unknown_outcome_the_list_is_read_and_nothing_is_sent_again() {
    for (change, now, changed) in [
        (add("example-token"), with("example-token", "cred-2"), true),
        (add("example-token"), ledger(), false),
        (add("example-token"), with("another", "cred-2"), false),
        // A new version of an old credential is no addition.
        (add("example-token"), with_heads("host-2"), false),
        (Change::Replace(ID.into()), with_heads("host-2"), true),
        (Change::Replace(ID.into()), ledger(), false),
        (
            Change::Replace(ID.into()),
            with("example-token", "cred-2"),
            false,
        ),
    ] {
        let fixture = ManagerFixture::new("manager-offers-all");
        let owner = stream(Kind::Credential, &["ready", "take", "exit"]);
        let review = planned(&fixture, &owner, change).unwrap();
        answers(&fixture, "credential.status", &now);
        let Finished::Unknown(mut open) = review.confirm(secret()) else {
            panic!("the answer was lost");
        };
        assert_eq!(matches!(open.seen(), Seen::Changed(_)), changed, "{now}");
        assert!(open.text().contains("answer of the server was lost"));
        assert_eq!(owner.frames().len(), 2, "one plan and one execution");
        assert_eq!(owner.file("received"), value().as_bytes(), "sent once");

        answers(&fixture, "credential.status", &json!({"error":"internal"}));
        open.look_again();
        assert!(matches!(open.seen(), Seen::Unread(_)));
        answers(&fixture, "credential.status", &now);
        open.look_again();
        assert_eq!(matches!(open.seen(), Seen::Changed(_)), changed, "{now}");
        assert_eq!(owner.frames().len(), 2);
    }
}

#[test]
fn only_one_active_version_is_replaced_and_a_bad_name_is_not_sent() {
    let fixture = ManagerFixture::new("manager-offers-all");
    for (name, wrong) in [
        ("state", json!("revoked")),
        ("conflict", json!(true)),
        ("needsMerge", json!(true)),
        ("credentialId", json!("cred-other")),
    ] {
        let mut list = ledger();
        list["credentials"][0][name] = wrong;
        answers(&fixture, "credential.status", &list);
        let owner = stream(Kind::Credential, &[]);
        let refused = planned(&fixture, &owner, Change::Replace(ID.into()));
        assert_eq!(refused.err().unwrap().code, "credential_not_replaceable");
        assert!(owner.frames().is_empty(), "{name}");
    }
    let long = "a".repeat(129);
    for label in ["", " ", " a", "-a", "a\nb", &long] {
        assert!(NewCredential::new(label, None).is_err(), "{label:?}");
    }
    for kind in ["", "a b", "a/b", "-a"] {
        assert!(NewCredential::new("a", Some(kind)).is_err(), "{kind:?}");
    }
    assert!(NewCredential::new("My token, 2", Some("ssh-key")).is_ok());
}

/// A session of the yard `default` too: the client must not open a real one.
fn with_yard(fixture: &ManagerFixture) {
    let key = SessionKey {
        connection: None,
        yard: Some("default".into()),
    };
    let mut sessions = fixture.client.sessions.lock().unwrap();
    sessions.insert(key, fixture.session.clone());
}
fn github() -> Value {
    json!({
        "title":"Connect GitHub", "instructions":[],
        "fields":[{"name":"app_id","label":"App ID","kind":"numeric-string"}],
    })
}
fn connecting(
    fixture: &ManagerFixture,
    owner: &StreamOwner,
) -> Result<profile_setup::Review, NativeError> {
    let read = fixture.client.profiles(None, "default".into())?;
    let list = read.value().unwrap();
    let form = Form::of(&fixture.session.rpc.subyard, &list.profiles[0]);
    let origin = profile_setup::Origin {
        client: fixture.client.clone(),
        connection: None,
        yard: "default".into(),
        profile: "sample".into(),
    };
    let request = origin.request(&form.unwrap().unwrap(), &["7".into()])?;
    let stream = fixture.client.plan_on_stream(
        fixture.session.clone(),
        owner.command(),
        request,
        None,
        &Default::default(),
    )?;
    origin.review(stream)
}

#[test]
fn a_profile_is_connected_and_enabled_in_two_steps() {
    let step = |decision: &str| {
        let mut steps = tests::fixture("operation-exact")["plan"]["steps"].clone();
        for step in steps.as_array_mut().unwrap() {
            step["decision"] = json!(decision);
        }
        json!({"steps":steps})
    };
    for (plan, convergence, connected, enabled, next) in [
        (step("skip"), "current", true, Some(true), Next::Nothing),
        (
            step("skip"),
            "changes-required",
            true,
            Some(false),
            Next::Enable,
        ),
        (step("skip"), "unknown", true, None, Next::Enable),
        (step("apply"), "current", false, Some(true), Next::Connect),
        (
            json!({"error":"plan_failed"}),
            "current",
            false,
            Some(true),
            Next::Connect,
        ),
    ] {
        let fixture = ManagerFixture::new("manager-offers-all");
        with_yard(&fixture);
        let mut list = tests::fixture("profile-list");
        list["profiles"][0]["setup"] = github();
        list["profiles"][0]["convergence"] = json!(convergence);
        answers(&fixture, "profile.list", &list);
        answers(&fixture, "operation.plan", &plan);
        let owner = stream(Kind::ProfileSetup, &["ready", "take", "exit"]);
        let review = connecting(&fixture, &owner).unwrap();
        let profile_setup::Finished::Unknown(_, progress) = review.confirm(secret()) else {
            panic!("the answer was lost");
        };
        assert_eq!(progress.connected == Step::Done, connected, "{plan}");
        let known = match &progress.enabled {
            Step::Done => Some(true),
            Step::NotDone => Some(false),
            Step::Unknown(_) => None,
        };
        assert_eq!((known, progress.next()), (enabled, next), "{plan}");
        assert_eq!(owner.frames().len(), 2, "nothing is sent again");
        let stats =
            fixture
                .session
                .rpc
                .call("synthetic.stats", "", json!({}), Duration::from_secs(2));
        assert_eq!(stats.unwrap()["executes"], 0, "asking changes nothing");
    }
    let (command, arguments) = profile_setup::enable("sample");
    assert_eq!((command.as_str(), arguments.len()), ("profile", 2));
    assert_eq!(arguments, ["enable", "sample"]);
    let nothing_known = Progress {
        connected: Step::Unknown(None),
        enabled: Step::Unknown(None),
        git: None,
    };
    assert_eq!(nothing_known.next(), Next::Connect);
}

/// The third step of GitHub, for every state that somebody can have left behind.
#[test]
fn git_uses_github_only_after_the_choice_is_saved_and_applied() {
    let fixture = ManagerFixture::new("manager-offers-all");
    with_yard(&fixture);
    let mut steps = tests::fixture("operation-exact")["plan"]["steps"].clone();
    for step in steps.as_array_mut().unwrap() {
        step["decision"] = json!("skip");
    }
    let connected = json!({ "steps": steps });
    let refused = json!({"error":"plan_failed"});
    let state = |plan: &Value, selected: bool, convergence: &str, mode: Option<&str>| {
        let mut list = tests::fixture("profile-list");
        list["profiles"][0]["name"] = json!("github");
        list["profiles"][0]["selected"] = json!(selected);
        list["profiles"][0]["convergence"] = json!(convergence);
        let mut settings = tests::fixture("settings-list");
        if let Some(mode) = mode {
            let mut setting = settings["settings"][0].clone();
            setting["name"] = json!("GITHUB_GIT_MODE");
            setting["type"] = json!("string");
            setting["application"] = json!("yard init");
            // "chosen off": saved by somebody, not the default.
            let value = mode.trim_start_matches("chosen ");
            setting["value"] = json!(value);
            let level = if mode == "off" { "default" } else { "yard" };
            setting["provenance"] =
                json!([{"scope":level,"role":"r","status":"effective","value":value}]);
            setting["enum"] = json!(["off", "broker-first"]);
            settings["settings"].as_array_mut().unwrap().push(setting);
        }
        answers(&fixture, "operation.plan", plan);
        answers(&fixture, "profile.list", &list);
        answers(&fixture, "settings.list", &settings);
        profile_setup::progress(&fixture.client, None, "default".into(), "github")
    };
    let on = Some("broker-first");
    let off = Some("off");
    let back = Some("chosen off");
    for (plan, selected, convergence, mode, next) in [
        (&refused, true, "current", on, Next::Connect),
        (&connected, false, "unknown", on, Next::Enable),
        (&connected, true, "changes-required", off, Next::Enable),
        (&connected, true, "unknown", off, Next::Enable),
        (&connected, true, "current", off, Next::SaveGit),
        // Offered with the reason why it cannot be done here.
        (&connected, true, "current", None, Next::SaveGit),
        (&connected, true, "current", Some("made-up"), Next::SaveGit),
        // Saved, but the yard still has the old choice, or is stopped.
        (&connected, true, "changes-required", on, Next::ApplyGit),
        (&connected, true, "unknown", on, Next::ApplyGit),
        (&connected, true, "current", on, Next::Nothing),
        // The way back is a choice that has to reach the yard too.
        (&connected, true, "changes-required", back, Next::ApplyGit),
        (&connected, true, "current", back, Next::SaveGit),
    ] {
        let progress = state(plan, selected, convergence, mode);
        assert_eq!(progress.next(), next, "{selected} {convergence} {mode:?}");
        let git = progress.git.as_ref().unwrap();
        assert_eq!(git.turn_on.is_ok(), mode.is_some());
        assert_eq!(git.applied == Step::Done, convergence == "current");
        // A later step that is open leaves the earlier ones.
        let text = progress.text();
        let stored = text.starts_with("The connection");
        assert_eq!(stored, !matches!(next, Next::Connect | Next::Nothing));
    }

    // A difference can be only the mode, which nobody can read here.
    state(&connected, true, "changes-required", on);
    answers(&fixture, "settings.list", &json!({"error":"internal"}));
    let read = profile_setup::progress(&fixture.client, None, "default".into(), "github");
    assert!(matches!(
        read.git.as_ref().unwrap().saved,
        Step::Unknown(Some(_))
    ));
    assert_eq!(
        (&read.enabled, read.next()),
        (&Step::Unknown(None), Next::Enable)
    );
    let other = profile_setup::progress(&fixture.client, None, "default".into(), "sample");
    assert_eq!(other.git, None, "only GitHub has this step");
}

/// Looks for the bytes everywhere outside the pipe: what both owners received, the logs and state
/// files of the client, its events, the errors and the text of a panic.
#[test]
fn a_secret_reaches_no_parameter_log_state_file_error_or_panic() {
    let mut logs = 0;
    for (kind, then) in [
        (Kind::Credential, ["ready", "take", "ok"]),
        (Kind::Credential, ["ready", "take", "error:invalid_params"]),
        (Kind::Credential, ["ready", "take", "garbage"]),
        (Kind::ProfileSetup, ["ready", "take", "error:internal"]),
        (Kind::ProfileSetup, ["ready", "take-half", "exit"]),
    ] {
        let fixture = ManagerFixture::new("manager-offers-all");
        with_yard(&fixture);
        let mut list = tests::fixture("profile-list");
        list["profiles"][0]["setup"] = github();
        answers(&fixture, "profile.list", &list);
        let file = fixture.owner.store_root().with_file_name("value-to-read");
        std::fs::write(&file, value()).unwrap();
        let from_file = crate::secret_input::from_file(&file, 100).unwrap();
        std::fs::remove_file(&file).unwrap();
        let owner = stream(kind, &then);
        let failed = |error: NativeError| Err::<(), _>(error);
        // What a caller that expects success would print.
        let ended = catch_unwind(AssertUnwindSafe(|| {
            if kind == Kind::Credential {
                let review = planned(&fixture, &owner, add("new")).unwrap();
                match review.confirm(from_file) {
                    Finished::Done => Ok(()),
                    Finished::Unchanged(error) => failed(error),
                    Finished::Unknown(open) => failed(open.error().clone()),
                }
            } else {
                match connecting(&fixture, &owner).unwrap().confirm(from_file) {
                    profile_setup::Finished::Connected => Ok(()),
                    profile_setup::Finished::Unchanged(error) => failed(error),
                    profile_setup::Finished::Unknown(error, progress) => {
                        panic!("{error:?} {progress:?}")
                    }
                }
            }
            .unwrap();
        }));
        owner.assert_ends();
        let mut places = vec![];
        if let Err(panic) = ended {
            let text = panic.downcast_ref::<String>().expect("a formatted panic");
            places.push(("panic".to_string(), text.clone().into_bytes()));
        }
        assert_eq!(places.is_empty(), then[2] == "ok", "{then:?}");
        for event in fixture.events.try_iter() {
            places.push(("event".into(), serde_json::to_vec(&event).unwrap()));
        }
        let session = fixture.owner.store_root().parent().unwrap().to_owned();
        for path in [files(&owner.root()), files(&session)].concat() {
            // The record of what the pipe carried is the only place.
            if !path.ends_with("received") {
                logs += usize::from(path.ends_with(crate::diagnostics::FILE));
                places.push((path.display().to_string(), std::fs::read(&path).unwrap()));
            }
        }
        assert!(places.len() > 4, "{places:?}");
        let half = &value()[..value().len() / 2];
        for (place, bytes) in places {
            assert!(!contains(&bytes, half), "{then:?}: {place}");
        }
        assert_eq!(owner.file("process"), b"clean");
        assert!(contains(&owner.file("received"), half), "it was sent");
    }
    assert!(logs > 0, "failures are logged");
}

#[test]
fn hosts_show_their_fingerprints_trust_and_the_cause_of_an_error() {
    let fixture = ManagerFixture::new("manager-offers-all");
    let mut list = ledger();
    let read = |list: &Value| {
        answers(&fixture, "credential.status", list);
        fixture.client.credentials(None).unwrap()
    };
    for (class, text, details) in [
        (
            json!("unreachable"),
            "This host could not be reached.",
            None,
        ),
        (
            json!("busy"),
            "This host was busy with another change.",
            None,
        ),
        (
            json!("unverified-history"),
            "The credential history of this host could not be verified.",
            None,
        ),
        (
            json!("other"),
            "The last synchronization with this host failed.",
            None,
        ),
        (
            json!("made-up"),
            "The last synchronization with this host failed.",
            Some("Cause: made-up"),
        ),
        (
            json!(null),
            "The last synchronization with this host failed.",
            None,
        ),
    ] {
        list["peers"][0]["errorClass"] = class;
        let details_read = read(&list);
        let ledger = details_read.ledger().value().unwrap();
        let host = &ledger.hosts()[0];
        assert!(host.trusted() && host.host_id() == Some("example-build"));
        let print = host.identity().signing_fingerprint().unwrap();
        assert!(print.starts_with("SHA256:"));
        let problem = host.problem().unwrap();
        assert_eq!((problem.text, problem.details.as_deref()), (text, details));
        assert!(ledger.hosts()[1].problem().is_none(), "it did not fail");
        assert!(ledger.own().unwrap().age_fingerprint().is_some());
        assert_eq!(details_read.trust(), Ok(()));
    }
    // An empty Go list is null, and a host without a list of credentials has no keys yet.
    let empty = read(&json!({"credentials":null,"peers":null}));
    let ledger = empty.ledger().value().unwrap();
    assert!(ledger.credentials().is_empty() && ledger.own().is_none());
    list["self"]["signingFingerprint"] = json!("SHA256:a b");
    assert!(read(&list).ledger().value().is_err());

    let older = ManagerFixture::new("manager-revision-6-complete");
    let details = older.client.credentials(None).unwrap();
    assert!(details.ledger().value().is_ok(), "the list stays");
    assert_eq!(
        details.trust().unwrap_err().text,
        "Needs Subyard 0.43.0 or newer. This server has 0.1.0-dev."
    );
}

/// The form of the released GitHub profile is one that Veranda understands, and an engine without
/// it gets the answer of the function table.
#[cfg(target_os = "linux")]
#[test]
fn a_released_engine_describes_a_known_form_or_does_not_offer_it() {
    use crate::transport::transport_tests::OwnerFixture;
    let engines = std::env::var("VERANDA_TEST_ENGINES").expect(
        "VERANDA_TEST_ENGINES lists VERSION=PATH engines; run python3 dev/check-veranda.py",
    );
    let mut forms = 0;
    for (version, engine) in engines.split(',').filter_map(|pair| pair.split_once('=')) {
        let fixture = OwnerFixture::new();
        let root = fixture.store_root().parent().unwrap().to_owned();
        std::fs::create_dir(root.join("home")).unwrap();
        let mut command = Command::new(engine);
        command
            .args(["rpc", "--stdio"])
            .env("HOME", root.join("home"))
            .env("SUBYARD_OPERATOR_HOME", root.join("home"))
            .env("SUBYARD_CONFIG_HOME", root.join("config"))
            .env("SUBYARD_HOME", root.join("data"))
            .env("SUBYARD_NO_AUDIT", "1")
            .env_remove("SUBYARD_REPOSITORY_ROOT")
            .env_remove("YARD_ENGINE_PATH");
        let rpc = RpcClient::open(command, "0.1.0-dev", Arc::new(|_| {})).unwrap();
        let answer = |method| rpc.call(method, "", json!({}), QUERY_TIMEOUT).unwrap();
        let list = decode::<ProfileList>(answer("profile.list")).unwrap();
        let ledger = decode::<credentials::Ledger>(answer("credential.status")).unwrap();
        assert!(ledger.accept().unwrap().own().is_none(), "no list yet");
        let github = list.profiles.iter().find(|entry| entry.name() == "github");
        let settings = decode::<SettingsList>(answer("settings.list")).unwrap();
        let mode = settings.settings.iter();
        let mode = mode.filter(|setting| setting.name() == "GITHUB_GIT_MODE");
        let [mode] = mode.collect::<Vec<_>>()[..] else {
            panic!("{version}: no mode of Git");
        };
        assert!(mode.choices().iter().any(|value| value == "broker-first"));
        assert_eq!(
            (mode.value(), mode.application()),
            (Some("off"), "yard init")
        );
        match Form::of(&rpc.subyard, github.unwrap()) {
            Ok(form) => {
                assert_eq!(form.unwrap().fields().len(), 2, "{version}");
                forms += 1;
            }
            Err(unavailable) => assert_eq!(
                unavailable.text,
                format!("Needs Subyard 0.43.0 or newer. This server has {version}.")
            ),
        }
        rpc.close();
    }
    assert!(forms > 0, "no locked engine describes the form");
}
