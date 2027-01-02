use super::*;
use serde_json::{json, Value};
use veranda_lib::vocabulary::CONTRACT_REVISION;

fn sync(change: impl FnOnce(&mut Value)) -> HostSyncStatus {
    let text = include_str!("../../contract/yard-rpc/v1/fixtures/host-sync-status.json");
    let mut answer = serde_json::from_str::<Value>(text).unwrap()["result"].clone();
    for (field, value) in [
        ("relation", json!("up-to-date")),
        ("worktree", json!("clean")),
    ] {
        answer["git"][field] = value;
    }
    for number in [
        "staged",
        "unstaged",
        "untracked",
        "conflicts",
        "ahead",
        "behind",
    ] {
        answer["git"][number] = json!(0);
    }
    change(&mut answer);
    serde_json::from_value(answer).unwrap()
}
fn commit(change: impl FnOnce(&mut Value)) -> Commit {
    let text = include_str!("../../contract/yard-rpc/v1/fixtures/host-sync-history.json");
    let mut answer = serde_json::from_str::<Value>(text).unwrap()["result"]["commits"][0].clone();
    change(&mut answer);
    serde_json::from_value(answer).unwrap()
}
fn history(fetch: Fetch, ahead: u64, behind: u64) -> History {
    History {
        available: true,
        ahead,
        behind,
        fetch,
        last_fetch: "later".into(),
        incoming: vec![],
        outgoing: vec![],
        saved: vec![],
        more: false,
    }
}
fn clock(time: &str) -> String {
    format!("[{time}]")
}

#[test]
fn an_unknown_state_turns_off_what_depends_on_it_and_names_the_side_to_update() {
    for (place, git, credentials) in [
        ("", None, None),
        ("/automation", Some("how this host"), Some("how this host")),
        ("/registration", Some("its repository"), None),
        ("/credentials/state", None, Some("its secrets")),
    ] {
        for revision in [CONTRACT_REVISION, CONTRACT_REVISION + 1] {
            let answer = sync(|answer| {
                if !place.is_empty() {
                    *answer.pointer_mut(place).unwrap() = json!("future");
                }
            });
            let subyard = Subyard::new("test", revision, vec![]);
            let notes = sync_notes(&answer, &subyard);
            for (note, reason) in [(notes.git, git), (notes.credentials, credentials)] {
                assert_eq!(note.is_some(), reason.is_some(), "{place}");
                if let (Some(note), Some(reason)) = (note, reason) {
                    let own = note.contains(reason) && note != UNKNOWN;
                    assert_eq!(own, !subyard.newer(), "{note}");
                }
            }
        }
    }
}

#[test]
fn a_look_at_the_git_server_corrects_what_the_host_remembers() {
    let same = sync(|_| {});
    assert_eq!(shared(&same, None), Shared::Same);
    let look = history(Fetch::Fresh, 0, 2);
    assert_eq!(shared(&same, Some(&look)), Shared::Waiting(2));
    assert_eq!(last_look(&same, Some(&look)), Some("later"));
    let look = history(Fetch::Fresh, 1, 2);
    let differs = Shared::Differs {
        ahead: 1,
        behind: 2,
    };
    assert_eq!(shared(&same, Some(&look)), differs);
    // The other way round as well.
    let behind = sync(|answer| {
        answer["git"]["relation"] = json!("behind");
        answer["git"]["behind"] = json!(3);
    });
    assert_eq!(shared(&behind, None), Shared::Waiting(3));
    let look = history(Fetch::Fresh, 0, 0);
    assert_eq!(shared(&behind, Some(&look)), Shared::Same);
    // A failed look says nothing new.
    let failed = history(Fetch::Failed(FetchFailure::Network), 0, 0);
    assert_eq!(shared(&behind, Some(&failed)), Shared::Waiting(3));
    assert_ne!(last_look(&behind, Some(&failed)), Some("later"));
}

#[test]
fn only_what_makes_sense_is_offered() {
    let differs = Shared::Differs {
        ahead: 1,
        behind: 2,
    };
    for (state, connect, receive, save) in [
        (Shared::NotSetUp, true, false, false),
        (Shared::Broken(Broken::Unreadable), true, false, false),
        (Shared::Broken(Broken::Unlinked), false, false, false),
        (Shared::Unknown, false, false, false),
        (Shared::Contradicting, false, false, false),
        (Shared::Interrupted, false, true, false),
        (differs, false, false, false),
        (Shared::Waiting(1), false, true, false),
        (Shared::NotShared(0), false, true, false),
        (Shared::NotShared(1), false, true, true),
        (Shared::Same, false, true, false),
        (Shared::NotCompared, false, true, true),
    ] {
        let overall = overall(state);
        assert_eq!(
            (overall.connect, overall.receive, overall.save),
            (connect, receive, save),
            "{state:?}"
        );
        // Two versions that cannot be combined, or files that nobody saved.
        let alone = matches!(state, Shared::Differs { .. } | Shared::NotShared(0));
        assert_eq!(overall.take, alone, "{state:?}");
        assert_eq!(overall.icon == Icon::Ok, state == Shared::Same);
    }
}

#[test]
fn every_failure_of_the_git_server_has_its_sentence() {
    let mut said: Vec<_> = [
        Fetch::Earlier,
        Fetch::Nowhere,
        Fetch::Failed(FetchFailure::Network),
        Fetch::Failed(FetchFailure::SignIn),
        Fetch::Failed(FetchFailure::KeyLocked),
        Fetch::Failed(FetchFailure::ServerKey),
        Fetch::Failed(FetchFailure::Other),
    ]
    .map(|fetch| looked(fetch, Some("today 09:12")))
    .into();
    assert!(said[2].ends_with("the last look at the Git server, today 09:12."));
    said.sort();
    said.dedup();
    assert_eq!(said.len(), 7);
    assert!(looked(Fetch::Earlier, None).starts_with("The Git server was not asked yet."));
}

#[test]
fn a_change_names_its_settings_and_never_a_value_that_the_host_keeps() {
    let row = change_row(&commit(|_| {}), "example-owner", &clock, false);
    assert_eq!(row.title, "Change the build yard image");
    assert_eq!(row.detail, "[2026-01-02T03:00:00Z] · made on example-build");
    let said = |row: &ChangeRow| -> Vec<String> {
        let lines = row.settings.iter();
        lines
            .map(|line| format!("{}: {}", line.name, line.text))
            .collect()
    };
    assert_eq!(
        said(&row),
        [
            "Operating system image for a new yard: yard build · images:debian/12 → images:debian/13",
            "Setting of a newer release (Subyard says: “SETTING_OF_A_NEWER_RELEASE”): yard build · set, its value is not shown",
        ]
    );
    let shown = change_row(&commit(|_| {}), "example-owner", &clock, true);
    assert!(said(&shown)[0]
        .starts_with("Operating system image for a new yard: YARD_IMAGE · yard build · "));
    assert!(shown.detail.ends_with(&shown.id));
    let row = change_row(
        &commit(|commit| {
            commit["subject"] = json!(" ");
            commit["writerHostId"] = json!("example-owner");
            let setting = &mut commit["settings"][0];
            setting["scope"] = json!("host");
            setting["yard"] = Value::Null;
            setting["hostId"] = json!("example-build");
            setting["before"] = Value::Null;
            setting["valueTruncated"] = json!(true);
            commit["settings"][1]["kind"] = json!("file");
            commit["settingsOmitted"] = json!(2);
        }),
        "example-owner",
        &clock,
        false,
    );
    assert_eq!(row.title, "Change without a title");
    assert!(row.detail.ends_with("made on this host"));
    assert_eq!(
        said(&row),
        [
            "Operating system image for a new yard: example-build · not set → images:debian/13…",
            "Setting of a newer release (Subyard says: “SETTING_OF_A_NEWER_RELEASE”): yard build · a file, its contents are not shown",
            "and 2 settings more: ",
        ]
    );
    let row = change_row(
        &commit(|commit| {
            commit["settings"] = json!([]);
            commit["pathsOmitted"] = json!(2);
        }),
        "example-owner",
        &clock,
        false,
    );
    assert!(row.detail.ends_with("changes 3 files, no setting"));
}

#[test]
fn a_change_that_is_not_shared_is_listed_once() {
    let mut history = history(Fetch::Earlier, 25, 0);
    history.outgoing = vec![commit(|_| {})];
    history.saved = vec![
        commit(|_| {}),
        commit(|commit| commit["id"] = json!("older")),
    ];
    history.more = true;
    let saved = List::Saved.of(&history).0;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, "older");
    assert_eq!(
        List::Outgoing.rest(&history, 1).as_deref(),
        Some("and 24 more")
    );
    assert_eq!(List::Incoming.rest(&history, 0), None);
    assert!(List::Saved.rest(&history, 1).is_some());
}

#[test]
fn another_host_is_in_order_only_after_an_exchange_that_succeeded() {
    let peer = |change: Value| {
        let answer = sync(|answer| {
            let mut peer = json!({"name":"harbor","role":"active","manualOnly":false,"trusted":true,
                "lastAttempt":2,"lastSuccess":2,"consecutiveFailures":0,"nextRetry":0,"failed":false});
            for (field, value) in change.as_object().unwrap() {
                peer[field] = value.clone();
            }
            answer["credentials"]["peers"] = json!([peer]);
        });
        let row = peer_row(&answer.credentials().peers()[0], &|time| {
            format!("[{time}]")
        });
        (row.icon, row.detail)
    };
    for (change, icon, text) in [
        (json!({}), Icon::Ok, "syncs by itself · last success [2]"),
        (
            json!({"manualOnly":true,"lastSuccess":0,"lastAttempt":0}),
            Icon::Unknown,
            "syncs only when asked · no exchange yet",
        ),
        (
            json!({"lastAttempt":3}),
            Icon::Unknown,
            "syncs by itself · no result of the last exchange · last success [2]",
        ),
        (
            json!({"failed":true,"consecutiveFailures":2,"nextRetry":9}),
            Icon::Attention,
            "syncs by itself · the last exchange failed · last success [2] · 2 failures · next try [9]",
        ),
        (
            json!({"trusted":false}),
            Icon::Info,
            "not trusted, so no secrets are shared",
        ),
    ] {
        assert_eq!(peer(change), (icon, text.to_owned()));
    }
}

#[test]
fn secrets_are_counted_and_an_unknown_state_is_said() {
    let rows = |state: &str, records: u64, conflicts: u64| {
        let answer = sync(|answer| {
            answer["credentials"]["state"] = json!(state);
            answer["credentials"]["records"] = json!(records);
            answer["credentials"]["conflicts"] = json!(conflicts);
        });
        let rows = secret_rows(answer.credentials());
        rows.into_iter().map(|row| row.title).collect::<Vec<_>>()
    };
    assert_eq!(rows("available", 0, 0), ["No secrets yet"]);
    assert_eq!(
        rows("available", 12, 1),
        [
            "12 secrets are stored on this host",
            "1 secret was changed on two hosts at once"
        ]
    );
    assert_eq!(
        rows("later", 12, 0),
        ["The host does not say which secrets it has"]
    );
}

#[test]
fn a_known_server_shows_whether_its_key_is_confirmed() {
    let text = include_str!("../../contract/yard-rpc/v1/fixtures/host-list.json");
    let answer: Value = serde_json::from_str(text).unwrap();
    let hosts: Vec<KnownHost> = serde_json::from_value(answer["result"]["hosts"].clone()).unwrap();
    let row = known_row(&hosts[0], &clock);
    assert_eq!(row.icon, Icon::Ok);
    assert_eq!(
        row.detail,
        "operator@build.example · 2 yards as of [2026-01-02T03:04:05Z] · its key is known"
    );
    let row = known_row(&hosts[1], &clock);
    assert_eq!(row.icon, Icon::Attention);
    assert!(row.detail.contains("its yards were not read yet"));
}
