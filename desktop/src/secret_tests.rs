use super::*;
use crate::operation::{Ask, Asked, Button, Operation, Outcome, Phase, Value};
use crate::state::{Scope, StateKey};
use crate::task::{self, Task};
use serde_json::{json, Value as Json};
use std::time::Duration;

const KEY: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.into()).collect()
}
fn sheet(hosts: &[(&str, &str)], warning: Option<&str>, again: bool) -> Sheet {
    let hosts = Hosts {
        named: hosts.iter().map(|(id, who)| (*id, (*who).into())).collect(),
        warning,
    };
    Sheet::new("API_TOKEN", hosts, again, Place::Server("atlas"))
}

#[test]
fn only_a_request_that_needs_a_value_asks_for_one() {
    let kind = |command: &str, arguments: &[&str]| {
        Request::of(command, &words(arguments)).map(|request| match request {
            Request::Credential(_) => "credential",
            Request::Connection(_) => "connection",
        })
    };
    assert_eq!(kind("keys", &["add", "API_TOKEN"]), Some("credential"));
    assert_eq!(kind("keys", &["rotate", "cred-1"]), Some("credential"));
    let setup = ["setup", "github", "--field", "app_id=7"];
    assert_eq!(kind("profile", &setup), Some("connection"));
    // This one only asks whether it is connected.
    assert_eq!(kind("profile", &["setup", "github"]), None);
    assert_eq!(kind("profile", &["enable", "github"]), None);
    assert_eq!(kind("keys", &["sync"]), None);
}

#[test]
fn the_dialog_says_where_the_value_goes_and_who_can_read_it() {
    let sheet = sheet(
        &[("host-1", credentials::OWN), ("host-2", "nova")],
        None,
        false,
    );
    assert!(!sheet.guarded && sheet.warnings.is_empty());
    let expires = Instant::now() + Duration::from_secs(60);
    let dialog = sheet.dialog(Place::Server("atlas"), "operation-1", expires);
    assert!(dialog.stored);
    assert_eq!(dialog.intro, "API_TOKEN, to be stored on atlas.");
    assert_eq!(
        dialog.steps,
        ["atlas can read the value.", "nova can read the value."]
    );
    assert!(!dialog.note.contains("password"));
    // The plan of the host gets the same names in its own lines.
    let raw = wording::consequence("host host-2 can read the value");
    assert_eq!(sheet.reader(&raw), Some("nova can read the value."));
    assert_eq!(sheet.reader("Something else."), None);
}

#[test]
fn this_computer_is_no_server() {
    let hosts = Hosts {
        named: vec![("host-1", credentials::OWN.into())],
        warning: None,
    };
    let sheet = Sheet::new("API_TOKEN", hosts, false, Place::Here);
    let dialog = sheet.dialog(Place::Here, "operation-1", Instant::now());
    assert_eq!(dialog.steps, ["This computer can read the value."]);
    assert_eq!(dialog.intro, "API_TOKEN, to be stored on this computer.");
}

#[test]
fn unclear_readers_and_a_second_secret_of_one_name_are_warned_about() {
    let unclear = sheet(&[], Some("Nobody knows who can read it."), false);
    assert!(unclear.guarded);
    assert_eq!(unclear.warnings, ["Nobody knows who can read it."]);
    let twice = sheet(&[("host-1", "nova")], None, true);
    assert!(!twice.guarded);
    assert!(twice.warnings[0].starts_with("There is a secret with the name API_TOKEN already."));
}

#[test]
fn an_unproven_end_sends_the_user_to_the_host_and_a_proven_one_to_a_new_plan() {
    let error = |code: &str| NativeError::new(code, "Made up.");
    for code in ["cancelled", "plan_stale", "protected_value_refused"] {
        let told = ended(&error(code), true);
        assert_eq!(told.next, Next::PlanAgain, "{code}");
        assert!(told.text.ends_with("Nothing was changed."), "{code}");
        let told = ended(&error(code), false);
        assert_eq!(told.next, Next::Refresh, "{code}");
        assert!(!told.text.contains("Nothing was changed"), "{code}");
    }
    assert!(cancelled().text.ends_with("Nothing was changed."));
}

fn storing() -> Operation<()> {
    let arguments = words(&["rotate", "cred-1"]);
    let place = task::Place {
        host: "atlas",
        yard: None,
        new: false,
    };
    let task = Task::new("keys", &arguments, place);
    let key = StateKey {
        connection: Some("server".into()),
        host: "atlas".into(),
        yard: None,
    };
    let scope = Scope {
        connection: Some("server".into()),
        yard: None,
    };
    let ask = Ask {
        request: 1,
        scope,
        key,
        from: (1, None),
        command: "keys".into(),
        arguments,
        enter: false,
        place: Asked::Object,
        take: false,
        basis: None,
        project: None,
    };
    let mut op = Operation::planning(ask, task);
    op.takes_value(Value {
        sheet: sheet(&[("host-1", "nova")], None, false),
        purpose: None,
        source: Some(Source::new("downloads/token.txt".into())),
    });
    op
}
fn look(finding: Finding) -> Look {
    Look {
        finding,
        unconfirmed: "The change is unconfirmed.".into(),
    }
}

#[test]
fn a_replaced_secret_is_called_by_its_name() {
    assert_eq!(storing().task.title, "Replace secret API_TOKEN on atlas");
}

#[test]
fn the_file_is_offered_for_deletion_only_when_the_host_shows_the_value() {
    for (outcome, finding, offered) in [
        (Outcome::Completed, Finding::Confirmed, true),
        (Outcome::Completed, Finding::Denied, false),
        (Outcome::Completed, Finding::Unread, false),
        (Outcome::Unknown, Finding::Confirmed, false),
    ] {
        let mut op = storing();
        op.phase = Phase::Finished;
        op.outcome = Some(outcome);
        assert!(!op.looked(2, look(Finding::Confirmed)), "another request");
        assert!(op.looked(1, look(finding.clone())));
        assert!(!op.looked(1, look(Finding::Confirmed)), "answered once");
        assert_eq!(op.source().is_some(), offered, "{finding:?}");
        let bar = op.bar(false).unwrap();
        let delete = bar
            .buttons
            .iter()
            .any(|(one, _)| *one == Button::DeleteFile);
        assert_eq!(delete, offered, "{finding:?}");
        if offered {
            assert!(bar.detail.contains("token.txt"));
            assert!(!bar.detail.contains("downloads"));
            op.forget_source();
            assert!(op.source().is_none());
        }
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_not_offered_because_the_file_behind_it_would_stay() {
    let folder = std::env::temp_dir().join(format!("veranda-link-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let (file, link) = (folder.join("token.txt"), folder.join("link.txt"));
    std::fs::write(&file, "invented").unwrap();
    std::os::unix::fs::symlink(&file, &link).unwrap();
    for (path, offered) in [(file, true), (link, false)] {
        let mut op = storing();
        op.root.secret.as_mut().unwrap().source = Some(Source::new(path));
        op.phase = Phase::Finished;
        op.outcome = Some(Outcome::Completed);
        assert!(op.looked(1, look(Finding::Confirmed)));
        assert_eq!(op.source().is_some(), offered);
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_unknown_outcome_stays_unknown_whatever_the_host_shows() {
    let mut op = storing();
    op.phase = Phase::Finished;
    op.outcome = Some(Outcome::Unknown);
    assert!(op.looked(1, look(Finding::Confirmed)));
    assert_eq!(op.outcome, Some(Outcome::Unknown));
    let bar = op.bar(false).unwrap();
    assert!(bar.detail.contains("unconfirmed"), "{}", bar.detail);
    assert!(bar.buttons.iter().any(|(one, _)| *one == Button::Refresh));
}

fn ledger() -> Json {
    json!({
        "credentials": [{
            "credentialId":"cred-1", "label":"API_TOKEN", "kind":"token", "zone":"staging",
            "consumer":"none", "state":"active", "heads":["head-1"], "needsMerge":false,
            "conflict":false,
        }],
        "self": {"actorId":"host-1","signingFingerprint":KEY,"ageFingerprint":format!("pq:{KEY}"),"pq":"yes"},
        "peers": [{
            "name":"nova", "role":"active", "manualOnly":false, "trusted":true, "lastAttempt":0,
            "lastSuccess":0, "consecutiveFailures":0, "nextRetry":0, "failed":false,
            "actorId":"host-2", "signingFingerprint":KEY, "ageFingerprint":format!("x25519:{KEY}"),
            "pq":"no",
        }],
    })
}

#[test]
fn a_secret_that_cannot_be_replaced_says_why() {
    let row = |change: &[(&str, Json)]| {
        let mut ledger = ledger();
        for (name, value) in change {
            ledger["credentials"][0][*name] = value.clone();
        }
        let ledger: Ledger = serde_json::from_value(ledger).unwrap();
        secret_row(&ledger.credentials()[0])
    };
    let (shown, replaceable) = row(&[]);
    assert_eq!(
        (&*shown.title, &*shown.detail),
        ("API_TOKEN", "token · in use")
    );
    assert_eq!(replaceable, Ok(()));
    let (shown, replaceable) = row(&[("conflict", json!(true))]);
    assert!(matches!(shown.icon, Icon::Attention));
    assert!(replaceable.is_err());
    let (shown, replaceable) = row(&[("state", json!("revoked")), ("consumer", json!("ci"))]);
    assert_eq!(shown.detail, "token · revoked · used by ci");
    assert!(replaceable.is_err());
}

#[test]
fn fingerprints_stand_beside_the_trust_of_the_same_host_only() {
    let ledger: Ledger = serde_json::from_value(ledger()).unwrap();
    let row = || key_row(Icon::Ok, "nova", "trusted");
    let found = with_identity(row(), "nova", Some(&ledger), false);
    assert_eq!(
        found.detail,
        format!("trusted\nSigning key {KEY}\nEncryption key x25519:{KEY}")
    );
    assert_eq!(
        with_identity(row(), "vega", Some(&ledger), false).detail,
        "trusted"
    );
    assert_eq!(with_identity(row(), "nova", None, false).detail, "trusted");
    let own = own_row(&ledger).unwrap();
    assert!(own.detail.contains("safe against quantum computers"));
}

#[test]
fn only_a_one_line_file_is_asked_about_its_line_break() {
    let said = |text: &str| line_break(&protected::Secret::new(text.into())).is_some();
    assert!(said("invented\n"));
    assert!(!said("invented"));
    assert!(!said("-----BEGIN-----\ninvented\n-----END-----\n"));
}
