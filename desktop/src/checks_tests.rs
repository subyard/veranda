use super::*;
use crate::model::tests::fleet;
use serde_json::{json, Value};
use veranda_lib::functions::Function;
use veranda_lib::local_fleet::NativeError;
use veranda_lib::vocabulary::CONTRACT_REVISION;

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../contract/yard-rpc/v1/fixtures/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["result"].clone()
}
fn read<T: serde::de::DeserializeOwned>(value: Value) -> Part<T> {
    Part::Read(serde_json::from_value(value).unwrap())
}
fn parsed<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}
fn unavailable<T>(function: Function) -> Part<T> {
    let old = Subyard::new("0.42.1", CONTRACT_REVISION - 1, vec![]);
    Part::Unavailable(old.offers(function).unwrap_err())
}
/// Offers what a repair needs.
fn complete() -> Subyard {
    let functions = [Function::Changes, Function::YardChecks];
    let needs = functions.iter().flat_map(|function| function.needs());
    let needs = needs.map(|need| need.as_str().to_owned()).collect();
    Subyard::new("0.43.0", CONTRACT_REVISION, needs)
}
fn yard(readiness: Option<Value>) -> LocalYard {
    let mut yard = fleet(None).owner.yards.remove(0);
    yard.readiness = readiness.map(|value| serde_json::from_value(value).unwrap());
    yard
}
/// An answer of now, or one that is not there and was not asked for.
fn now<T>(part: Option<&Part<T>>) -> Known<'_, T> {
    Known {
        part,
        current: true,
        asked: false,
    }
}
fn profiles(value: &Value) -> Part<Profiles> {
    Part::Read(Profiles {
        profiles: serde_json::from_value(value["profiles"].clone()).unwrap(),
        selection: serde_json::from_value(value["selection"].clone()).unwrap(),
    })
}
fn problems_of(yard: &LocalYard, readiness: Option<&Part<Readiness>>) -> Vec<Check> {
    problems(&YardFacts {
        fresh: true,
        host: "atlas",
        subyard: &complete(),
        yard,
        yards: 1,
        readiness: now(readiness),
        settings: now(None),
        profiles: now(None),
        network: now(None),
    })
}
fn brief(checks: &[Check]) -> Vec<(CheckState, &str)> {
    checks
        .iter()
        .map(|check| (check.state, &*check.sentence))
        .collect()
}

#[test]
fn each_problem_has_its_row_and_a_security_problem_has_no_details() {
    let mut value = fixture("yard-readiness");
    let rows = problems_of(&yard(None), Some(&read(value.clone())));
    assert_eq!(
        brief(&rows),
        [
            (CheckState::Attention, "Problems: 1 found"),
            (CheckState::Attention, "sample is not running"),
        ]
    );
    assert_eq!(rows[0].detail.as_deref(), Some("1 check gave no answer"));
    assert_eq!(
        rows[0].time,
        Some(("Checked", When::Text("2026-01-02T03:04:05Z".into())))
    );
    // What the yard says of itself is only for the advanced details.
    let raw = rows[1].raw.as_deref().unwrap();
    assert!(raw.ends_with("the yard says: “The service is not running”"));
    assert!(rows[1].nested && !rows[1].detail.as_ref().unwrap().contains("The service"));

    value["records"][0]["state"] = json!("drift");
    value["records"][0]["findings"] = json!([{"id": "open-port", "reason": "secret detail"}]);
    let rows = problems_of(&yard(None), Some(&read(value)));
    assert_eq!(
        rows[0].sentence,
        "Problems: 2 found, 1 of them about security"
    );
    assert_eq!(rows[1].state, CheckState::Problem);
    assert_eq!(
        rows[1].sentence,
        "A security check of this yard did not pass"
    );
    let text = format!("{rows:?}");
    assert!(!text.contains("secret detail") && !text.contains("open-port"));
}

#[test]
fn only_a_current_check_without_unknown_answers_is_in_order() {
    let mut value = fixture("yard-readiness");
    value["records"] = json!([{"kind": "security", "state": "ready", "findings": []}]);
    let rows = problems_of(&yard(None), Some(&read(value.clone())));
    assert_eq!(brief(&rows), [(CheckState::Ok, "Problems: none found")]);
    for state in ["unknown", "a-later-state"] {
        value["records"][0]["state"] = json!(state);
        let rows = problems_of(&yard(None), Some(&read(value.clone())));
        assert_eq!(
            brief(&rows),
            [(CheckState::Unknown, "Problems: 1 check gave no answer")]
        );
    }
    // Old findings are no conclusion about the yard of today.
    for freshness in ["stale", "outdated", "a-later-word"] {
        let mut value = fixture("yard-readiness");
        value["freshness"] = json!(freshness);
        let rows = problems_of(&yard(None), Some(&read(value)));
        assert_eq!(
            brief(&rows),
            [(CheckState::Unknown, "Problems: checked earlier")]
        );
        let old = yard(Some(
            json!({"freshness":freshness,"findings":3,"unknown":0}),
        ));
        assert_eq!(problem_count(&old), 0);
    }
    let mut value = fixture("yard-readiness");
    value["freshness"] = json!("absent");
    let rows = problems_of(&yard(None), Some(&read(value)));
    assert_eq!(
        brief(&rows),
        [(CheckState::Unknown, "Problems: not checked yet")]
    );
}

#[test]
fn an_older_subyard_still_gives_the_number_of_problems() {
    let part = unavailable(Function::YardChecks);
    let known = yard(Some(
        json!({"freshness":"current","observedAt":"T","findings":2,"unknown":0,"securityFail":true}),
    ));
    let rows = problems_of(&known, Some(&part));
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0].sentence,
        "Problems: 3 found, 1 of them about security"
    );
    assert_eq!(
        rows[0].detail.as_deref(),
        Some("To see them: Needs Subyard 0.43.0 or newer. This server has 0.42.1.")
    );
    assert_eq!(problem_count(&known), 3);
    // Without a number of its own, the row says what is missing.
    let rows = problems_of(&yard(None), Some(&part));
    assert_eq!(
        brief(&rows),
        [(CheckState::Info, "Problems: not available")]
    );
    let failed = Part::Failed(NativeError::new("deadline", "No answer in time."));
    let rows = problems_of(&yard(None), Some(&failed));
    assert_eq!(
        brief(&rows),
        [(CheckState::Unknown, "Problems: could not be read")]
    );
    assert!(problems_of(&yard(None), None).is_empty());
}

#[test]
fn shared_settings_never_look_in_order_unless_they_are() {
    let of = |change: Value| {
        let mut value = fixture("host-sync-status");
        let clean = json!({"relation":"up-to-date","worktree":"clean","staged":0,"unstaged":0,"untracked":0,
            "conflicts":0,"ahead":0,"behind":0});
        for from in [&clean, &change] {
            for (key, new) in from.as_object().unwrap() {
                value["git"][key] = new.clone();
            }
        }
        let sync: HostSyncStatus = serde_json::from_value(value).unwrap();
        let check = shared_settings(&sync, None);
        (check.state, check.sentence)
    };
    for (change, state, text) in [
        (json!({}), CheckState::Ok, "up to date"),
        (
            json!({"behind":2}),
            CheckState::Attention,
            "2 newer changes are waiting",
        ),
        (
            json!({"behind":1}),
            CheckState::Attention,
            "1 newer change is waiting",
        ),
        (
            json!({"ahead":1,"behind":1}),
            CheckState::Problem,
            "this host differs from the shared copy",
        ),
        (
            json!({"untracked":1}),
            CheckState::Attention,
            "changes of this host are not shared",
        ),
        (
            json!({"conflicts":1}),
            CheckState::Problem,
            "a change is not finished",
        ),
        (
            json!({"upstream":""}),
            CheckState::Unknown,
            "not compared with the shared copy",
        ),
        (
            json!({"lastFetch":""}),
            CheckState::Unknown,
            "not compared with the shared copy",
        ),
        (
            json!({"relation":"unknown"}),
            CheckState::Unknown,
            "not compared with the shared copy",
        ),
        (
            json!({"relation":"a-later-word"}),
            CheckState::Unknown,
            "not compared with the shared copy",
        ),
        (
            json!({"worktree":"a-later-word"}),
            CheckState::Unknown,
            "not compared with the shared copy",
        ),
        (
            json!({"relation":"behind"}),
            CheckState::Attention,
            "newer changes are waiting",
        ),
        (
            json!({"available":false}),
            CheckState::Problem,
            "their copy on this host does not work",
        ),
    ] {
        assert_eq!(of(change), (state, format!("Shared settings: {text}")));
    }
}

#[test]
fn secrets_name_a_conflict_before_a_failed_exchange() {
    let of = |credentials: Value| {
        let mut value = fixture("host-sync-status");
        value["credentials"] = credentials;
        let check = secrets(&serde_json::from_value(value).unwrap());
        (check.state, check.sentence)
    };
    let peer = |failed: bool| {
        json!({"name":"harbor","role":"active","manualOnly":false,"trusted":true,"lastAttempt":2,
            "lastSuccess":2,"consecutiveFailures":u8::from(failed),"nextRetry":0,"failed":failed})
    };
    let with_times = |attempt: i64, success: i64| {
        let mut peer = peer(false);
        peer["lastAttempt"] = json!(attempt);
        peer["lastSuccess"] = json!(success);
        peer
    };
    let with = |conflicts, peers: Vec<Value>| json!({"state":"available","records":2,"conflicts":conflicts,"peers":peers});
    for (value, state, text) in [
        (
            json!({"state":"available","records":0,"conflicts":0,"peers":[]}),
            CheckState::Info,
            "nothing shared yet",
        ),
        (
            with(0, vec![peer(false)]),
            CheckState::Ok,
            "the last exchange succeeded",
        ),
        (
            with(0, vec![peer(false), with_times(0, 0)]),
            CheckState::Unknown,
            "no exchange with harbor yet",
        ),
        (
            with(0, vec![with_times(3, 2)]),
            CheckState::Unknown,
            "no result of the last exchange with harbor",
        ),
        (
            with(0, vec![peer(true)]),
            CheckState::Attention,
            "the last exchange with harbor failed",
        ),
        (
            with(1, vec![peer(true)]),
            CheckState::Attention,
            "1 conflict to resolve",
        ),
        (with(0, vec![]), CheckState::Info, "kept on this host only"),
        (
            json!({"state":"unavailable","records":0,"conflicts":0,"peers":[]}),
            CheckState::Unknown,
            "their state is unknown",
        ),
    ] {
        assert_eq!(of(value), (state, format!("Secrets: {text}")));
    }
}

#[test]
fn the_network_is_described_only_if_it_is_applied() {
    let mut value = fixture("network-status");
    let host = host_network(&parsed(value.clone()));
    assert_eq!(host.state, CheckState::Unknown);
    assert_eq!(host.detail.as_deref(), Some("beta could not be read"));
    value["convergence"] = json!("converged");
    let sentence = |value: &Value, yard: &str| yard_network(&parsed(value.clone()), yard).sentence;
    assert_eq!(
        host_network(&parsed(value.clone())).sentence,
        "Network: yards are separated, 1 link"
    );
    assert_eq!(
        sentence(&value, "alpha"),
        "Network: separated from other yards, linked with default, with 3 exceptions"
    );
    assert_eq!(
        sentence(&value, "beta"),
        "Network: separated from other yards"
    );
    // A port is open in one direction, and each of its two yards says which.
    let detail = |yard: &str| yard_network(&parsed(value.clone()), yard).detail.unwrap();
    assert_eq!(
        detail("alpha"),
        "Reaches port 22 of pool · default reaches port 53 here · Reaches 2 ports outside the yards"
    );
    assert_eq!(detail("pool"), "alpha reaches port 22 here");
    assert_eq!(detail("default"), "Reaches port 53 of alpha");
    value["isolation"]["applied"] = json!(false);
    assert_eq!(sentence(&value, "beta"), "Network: reaches the other yards");
    for (word, state) in [
        ("drifted", CheckState::Attention),
        ("later", CheckState::Unknown),
    ] {
        value["convergence"] = json!(word);
        assert_eq!(host_network(&parsed(value.clone())).state, state);
        assert_eq!(yard_network(&parsed(value.clone()), "alpha").state, state);
    }
    let missing = unavailable::<Network>(Function::Network);
    let missing = now(Some(&missing))
        .check(("network", "Network"), host_network)
        .unwrap();
    assert_eq!(missing.sentence, "Network: not available");
}

#[test]
fn environments_that_need_setup_are_named() {
    let of = |convergence: &str| {
        let mut value = fixture("profile-list");
        for profile in value["profiles"].as_array_mut().unwrap() {
            profile["convergence"] = json!(convergence);
        }
        let profiles = Profiles {
            profiles: serde_json::from_value(value["profiles"].clone()).unwrap(),
            selection: serde_json::from_value(value["selection"].clone()).unwrap(),
        };
        environments(&profiles).state
    };
    assert_eq!(of("current"), CheckState::Ok);
    assert_eq!(of("changes-required"), CheckState::Attention);
    assert_eq!(of("unknown"), CheckState::Unknown);
    assert_eq!(of("a-later-word"), CheckState::Unknown);
    // A profile without a setup has no check that could pass.
    assert_eq!(of("not-applicable"), CheckState::Info);
}

/// What the unmodified examples of the contract say. Nothing in them is a passed check but the
/// one profile that the host reports as current.
#[test]
fn the_examples_of_the_contract_are_told_as_they_are() {
    let settings = read(fixture("settings-list")["settings"].clone());
    let readiness = read(fixture("yard-readiness"));
    let network = read(fixture("network-status"));
    let sync = read(fixture("host-sync-status"));
    let profiles = profiles(&fixture("profile-list"));
    let yard = yard(None);
    let checks = yard_checks(&YardFacts {
        fresh: true,
        host: "atlas",
        subyard: &complete(),
        yard: &yard,
        yards: 2,
        readiness: now(Some(&readiness)),
        settings: now(Some(&settings)),
        profiles: now(Some(&profiles)),
        network: now(Some(&network)),
    });
    assert_eq!(
        brief(&checks),
        [
            (CheckState::Info, "Projects: 1 in this yard"),
            (CheckState::Attention, "Problems: 1 found"),
            (CheckState::Attention, "sample is not running"),
            (CheckState::Info, "Settings: all at their defaults"),
            (CheckState::Ok, "Environments: 1 ready"),
            (CheckState::Unknown, "Network: could not be compared"),
        ]
    );
    let subyard = Subyard::new("0.43.0", CONTRACT_REVISION, vec![]);
    let checks = host_checks(&HostFacts {
        look: None,
        fresh: true,
        local: true,
        subyard: &subyard,
        yards: &[yard.clone(), yard.clone()],
        release: now(None),
        sync: now(Some(&sync)),
        network: now(Some(&network)),
    });
    assert_eq!(
        brief(&checks[2..]),
        [
            (
                CheckState::Problem,
                "Shared settings: a change is not finished"
            ),
            (CheckState::Info, "Secrets: nothing shared yet"),
            (CheckState::Unknown, "Network: could not be compared"),
        ]
    );
    let time = Some(("As of", When::Text("2026-01-02T03:04:05Z".into())));
    assert_eq!(checks[2].time, time);
}

#[test]
fn a_difference_without_a_finding_is_a_problem_without_details() {
    let mut value = fixture("yard-readiness");
    value["records"][1]["findings"] = json!([]);
    let answer: Readiness = parsed(value.clone());
    let rows = problems_of(&yard(None), Some(&read(value)));
    assert_eq!(rows[0].sentence, "Problems: 1 found");
    assert_eq!(rows[1].sentence, "demo is not as it should be");
    assert_eq!(rows[1].detail.as_deref(), Some("The host sent no details"));
    // The lists count the same.
    let mut listed = yard(Some(json!({"freshness":"stale","findings":0,"unknown":0})));
    count_problems(&mut listed, &answer);
    assert_eq!(problem_count(&listed), 1);
}

#[test]
fn a_setting_without_a_known_source_is_neither_changed_nor_at_its_default() {
    let mut value = fixture("settings-list")["settings"].clone();
    value[0]["provenance"] = json!([]);
    let settings: Vec<Setting> = parsed(value.clone());
    let check = changed_settings(&settings);
    assert_eq!(check.state, CheckState::Unknown);
    assert_eq!(check.sentence, "Settings: the source of 1 value is unknown");
    value[0]["provenance"] = json!([{"scope":"yard","role":"local","status":"effective"}]);
    let settings: Vec<Setting> = parsed(value);
    let check = changed_settings(&settings);
    assert_eq!(check.sentence, "Settings: 1 changed from the defaults");
}

#[test]
fn a_host_lists_the_network_from_two_yards_on_and_names_a_newer_subyard() {
    let network = read(fixture("network-status"));
    let checks = |yards: &[LocalYard], revision| {
        let subyard = Subyard::new("0.43.0", revision, vec![]);
        host_checks(&HostFacts {
            look: None,
            fresh: true,
            local: false,
            subyard: &subyard,
            yards,
            release: now(None),
            sync: now(None),
            network: now(Some(&network)),
        })
    };
    let ids = |checks: &[Check]| -> Vec<_> { checks.iter().map(|c| c.id.clone()).collect() };
    let yard = yard(None);
    let alone = checks(std::slice::from_ref(&yard), CONTRACT_REVISION);
    assert_eq!(ids(&alone), ["connection", "subyard"]);
    let two = checks(&[yard.clone(), yard], CONTRACT_REVISION + 1);
    assert_eq!(ids(&two), ["connection", "subyard", "network"]);
    assert_eq!(two[1].state, CheckState::Attention);
}

#[test]
fn what_is_on_its_way_keeps_its_place_and_concludes_nothing() {
    fn part<T>(part: Option<&Part<T>>, current: bool) -> Known<'_, T> {
        Known {
            part,
            current,
            asked: true,
        }
    }
    let old = yard(Some(json!({"freshness":"stale","findings":3,"unknown":0})));
    let readiness = read(fixture("yard-readiness"));
    let settings = read(fixture("settings-list")["settings"].clone());
    let network = read(fixture("network-status"));
    let profiles = profiles(&fixture("profile-list"));
    let checks = |there: bool, current, fresh| {
        yard_checks(&YardFacts {
            fresh,
            host: "atlas",
            subyard: &complete(),
            yard: &old,
            yards: 2,
            readiness: part(there.then_some(&readiness), current),
            settings: part(there.then_some(&settings), current),
            profiles: part(there.then_some(&profiles), current),
            network: part(there.then_some(&network), current),
        })
    };
    let ids = |checks: &[Check]| -> Vec<_> {
        let own = checks.iter().filter(|check| !check.nested);
        own.map(|check| check.id.clone()).collect()
    };
    let pending = |checks: &[Check]| {
        let rest = checks.iter().skip(1);
        rest.clone().count() > 0 && rest.clone().all(|c| c.state == CheckState::Checking)
    };
    let (first, answered) = (checks(false, false, true), checks(true, true, true));
    assert!(pending(&first) && !pending(&answered));
    assert_eq!(ids(&first), ids(&answered), "no row moves");
    // Something changed, or the host is read again: each row stays, also those of the problems.
    for (current, fresh) in [(false, true), (true, false)] {
        let again = checks(true, current, fresh);
        assert!(pending(&again), "{again:?}");
        assert_eq!(again.len(), answered.len());
        assert_eq!(again[1].sentence, "Problems: being checked");
        assert_eq!(
            again[1].detail, answered[1].detail,
            "the row keeps its height"
        );
    }
}

#[test]
fn a_problem_has_the_button_that_the_host_offers_only_while_it_is_current() {
    let repair = |command: &str, arguments: &[&str]| json!({"command": command, "arguments": arguments, "yard": "default"});
    let readiness = |freshness: &str| {
        let mut answer = fixture("yard-readiness");
        answer["freshness"] = freshness.into();
        answer["records"] = json!([
            {"kind": "security", "state": "drift", "findings": [
                {"id": "a", "reason": "r"},
                {"id": "b", "reason": "r", "repair": repair("init", &[])}]},
            {"kind": "resource", "profile": "herdr", "name": "herdr", "state": "drift", "findings": [
                {"id": "core-stopped", "reason": "r", "repair": repair("herdr", &["up"])},
                {"id": "later", "reason": "r", "repair": repair("teardown", &[])}]}
        ]);
        read::<Readiness>(answer)
    };
    let mut yard = yard(None);
    yard.name = "default".into();
    let offers = |checks: Vec<Check>| -> Vec<_> {
        let offers = checks.into_iter().map(|check| check.offer);
        let button = |offer: Box<Offer>| offer.action().button();
        offers.map(|offer| offer.map(button)).collect()
    };
    let current = readiness("current");
    let shown = problems_of(&yard, Some(&current));
    let set_up = Some("Set up and start Herdr".to_owned());
    let apply = Some("Apply settings".to_owned());
    assert_eq!(offers(shown), [None, apply, set_up, None]);
    let old = readiness("stale");
    assert!(offers(problems_of(&yard, Some(&old)))
        .iter()
        .all(Option::is_none));
    // The answer is about what was before the last change.
    let earlier = yard_checks(&YardFacts {
        fresh: true,
        host: "atlas",
        subyard: &complete(),
        yard: &yard,
        yards: 1,
        readiness: Known {
            part: Some(&current),
            current: false,
            asked: true,
        },
        settings: now(None),
        profiles: now(None),
        network: now(None),
    });
    assert!(offers(earlier).iter().all(Option::is_none));
    // Without this function the repair can belong to another host.
    let silent = Subyard::new("0.43.0", CONTRACT_REVISION, vec![]);
    let Part::Read(readiness) = &current else {
        unreachable!()
    };
    let found = Found::in_records(readiness, Some((&silent, "default")));
    assert!(offers(found.problems).iter().all(Option::is_none));
}

#[test]
fn an_unfinished_update_is_said_and_has_its_way_out() {
    let changes = |revision| {
        let needs = Function::Changes.needs().iter();
        let needs = needs.map(|need| need.as_str().to_owned()).collect();
        Subyard::new("0.43.0", revision, needs)
    };
    let row = |subyard: &Subyard, release: Known<Release>| {
        let checks = host_checks(&HostFacts {
            look: None,
            fresh: true,
            local: true,
            subyard,
            yards: &[],
            release,
            sync: now(None),
            network: now(None),
        });
        checks[1].clone()
    };
    let current = changes(CONTRACT_REVISION);
    let state = |status: &str| {
        let release = read(json!({"status": status, "next": "yard migrate"}));
        row(&current, now(Some(&release)))
    };
    // What an older Subyard cannot tell is said, with the way to it.
    let old = changes(CONTRACT_REVISION - 1);
    let answer = unavailable(Function::ReleaseState);
    let unknown = row(&old, now(Some(&answer)));
    assert_eq!(unknown.state, CheckState::Ok);
    let detail = unknown.detail.unwrap();
    assert!(
        detail.contains("cannot be read") && detail.contains("Needs Subyard"),
        "{detail}"
    );
    for (status, shown, text) in [
        ("ready", CheckState::Ok, "works with this Veranda"),
        (
            "recovering",
            CheckState::Problem,
            "its update is not finished",
        ),
        (
            "migration-required",
            CheckState::Problem,
            "its update is not finished",
        ),
        (
            "operator-action-required",
            CheckState::Problem,
            "needs care",
        ),
        ("unknown", CheckState::Unknown, "its state is unknown"),
        ("a-later-word", CheckState::Unknown, "its state is unknown"),
    ] {
        let check = state(status);
        let sentence = format!("Subyard 0.43.0: {text}");
        assert_eq!((check.state, check.sentence), (shown, sentence), "{status}");
        assert_eq!(check.offer.is_some(), shown == CheckState::Problem);
        let detail = check.detail.unwrap_or_default();
        assert!(!detail.contains("migrate"), "only advanced details name it");
        assert_eq!(check.raw.is_some(), status != "ready");
    }
    let button = |check: Check| check.offer.unwrap().action().button();
    assert_eq!(button(state("recovering")), "Finish update");
    // An older Subyard cannot be asked for that alone.
    let release = read(json!({"status": "migration-required"}));
    let old = row(&changes(CONTRACT_REVISION - 1), now(Some(&release)));
    assert_eq!(button(old), "Update Subyard");
    // Nothing is concluded without an answer.
    let waits = Known {
        asked: true,
        ..now(None)
    };
    assert_eq!(row(&current, waits).state, CheckState::Checking);
    let failed = Part::Failed(NativeError::new("rpc_timeout", "No answer."));
    assert_eq!(row(&current, now(Some(&failed))).state, CheckState::Unknown);
}
