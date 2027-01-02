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
fn named(name: &str) -> Who {
    Who::Named(name.into())
}
fn sheet(hosts: &[(&str, Who)], other: &[&str], warning: Option<&str>, again: bool) -> Sheet {
    at(Place::Server("atlas"), hosts, other, warning, again)
}
fn at(
    place: Place,
    hosts: &[(&str, Who)],
    other: &[&str],
    warning: Option<&str>,
    again: bool,
) -> Sheet {
    let hosts = Hosts {
        known: hosts.iter().map(|(id, who)| (*id, who)).collect(),
        other: &words(other),
        warning,
    };
    Sheet::new("API_TOKEN", hosts, again, place)
}
fn steps(sheet: &Sheet, place: Place) -> Vec<String> {
    sheet.dialog(place, "operation-1", Instant::now()).steps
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
        &[("host-1", Who::Own), ("host-2", named("nova"))],
        &[],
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
    let sheet = at(Place::Here, &[("host-1", Who::Own)], &[], None, false);
    let dialog = sheet.dialog(Place::Here, "operation-1", Instant::now());
    assert_eq!(dialog.steps, ["This computer can read the value."]);
    assert_eq!(dialog.intro, "API_TOKEN, to be stored on this computer.");
}

#[test]
fn hosts_of_one_name_are_told_apart_by_their_ids() {
    let server = Place::Server("atlas");
    let hosts = [
        ("host-1", Who::Own),
        ("host-2", named("atlas")),
        ("host-3", named("nova")),
        ("host-4", named("nova")),
        ("host-5", named("This server")),
        ("host-6", Who::Unknown),
        ("host-7", named("This computer")),
    ];
    assert_eq!(
        steps(&at(server, &hosts, &[], None, false), server),
        [
            "atlas can read the value.",
            "atlas (host-2) can read the value.",
            "nova (host-3) can read the value.",
            "nova (host-4) can read the value.",
            "This server (host-5) can read the value.",
            "Unknown host (host-6) can read the value.",
            "This computer (host-7) can read the value.",
        ]
    );
    // A name does not make another host this computer.
    let hosts = [("host-1", Who::Own), ("host-2", named("This computer"))];
    assert_eq!(
        steps(&at(Place::Here, &hosts, &[], None, false), Place::Here),
        [
            "This computer can read the value.",
            "This computer (host-2) can read the value."
        ]
    );
}

#[test]
fn the_dialog_folds_no_reader_and_repeats_what_the_plan_said() {
    let ids: Vec<_> = (0..9).map(|at| format!("host-{at}")).collect();
    let hosts: Vec<_> = ids.iter().map(|id| (&**id, named(id))).collect();
    let other = "Somebody else can read the value";
    let sheet = sheet(
        &hosts,
        &[other],
        Some("Nobody knows who can read it."),
        true,
    );
    let dialog = sheet.dialog(Place::Server("atlas"), "operation-1", Instant::now());
    let (shown, folded) = dialog.lines();
    assert_eq!((shown.len(), folded.len()), (10, 0));
    assert_eq!(shown[9], wording::consequence(other));
    for warning in &sheet.warnings {
        assert!(dialog.warning.contains(warning.as_str()), "{warning}");
    }
    assert_eq!(sheet.warnings.len(), 2);
}

#[test]
fn unclear_readers_and_a_second_secret_of_one_name_are_warned_about() {
    let unclear = sheet(&[], &[], Some("Nobody knows who can read it."), false);
    assert!(unclear.guarded);
    assert_eq!(unclear.warnings, ["Nobody knows who can read it."]);
    let twice = sheet(&[("host-1", named("nova"))], &[], None, true);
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

/// A file in a folder of its own, which goes at the end of the test.
struct Folder(std::path::PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("veranda-{name}-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("token.txt"), "invented").unwrap();
        Self(folder)
    }
    fn read(&self, name: &str) -> Source {
        let (_, file) = veranda_lib::secret_input::from_file(&self.0.join(name), 100).unwrap();
        Source::new(file)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn storing(source: Option<Source>) -> Operation<()> {
    change(&["rotate", "cred-1"], "API_TOKEN", source)
}
fn change(arguments: &[&str], name: &str, source: Option<Source>) -> Operation<()> {
    let arguments = words(arguments);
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
    let hosts = Hosts {
        known: vec![],
        other: &[],
        warning: None,
    };
    op.takes_value(Value {
        sheet: Sheet::new(name, hosts, false, Place::Server("atlas")),
        purpose: None,
        source,
        looks: 0,
        next: None,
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
    let titles = |op: Operation<()>| [op.task.title, op.task.doing, op.task.done];
    assert_eq!(
        titles(storing(None)),
        [
            "Replace secret API_TOKEN on atlas",
            "Replacing secret API_TOKEN on atlas",
            "Replaced secret API_TOKEN on atlas"
        ]
    );
    // A name is never taken for the words around it.
    for name in ["for a secret store", "x a secret y"] {
        let added = change(&["add", name], name, None);
        assert_eq!(added.task.title, format!("Add secret {name} on atlas"));
        let replaced = change(&["rotate", "cred-1"], name, None);
        assert_eq!(
            replaced.task.title,
            format!("Replace secret {name} on atlas")
        );
    }
}

#[cfg(unix)]
#[test]
fn the_file_is_offered_for_deletion_only_when_the_host_shows_the_value() {
    let folder = Folder::new("offered");
    for (outcome, finding, offered) in [
        (Outcome::Completed, Finding::Confirmed, true),
        (Outcome::Completed, Finding::Denied, false),
        (Outcome::Completed, Finding::Unread, false),
        (Outcome::Unknown, Finding::Confirmed, false),
    ] {
        let mut op = storing(Some(folder.read("token.txt")));
        op.phase = Phase::Finished;
        op.outcome = Some(outcome);
        let number = op.look().unwrap();
        assert!(
            !op.looked(2, number, look(Finding::Confirmed)),
            "another request"
        );
        assert!(op.looked(1, number, look(finding.clone())));
        assert!(
            !op.looked(1, number, look(Finding::Confirmed)),
            "answered once"
        );
        assert_eq!(op.source().is_some(), offered, "{finding:?}");
        let bar = op.bar(false).unwrap();
        let delete = bar
            .buttons
            .iter()
            .any(|(one, _)| *one == Button::DeleteFile);
        assert_eq!(delete, offered, "{finding:?}");
        if offered {
            assert!(bar.detail.contains("token.txt"));
            assert!(!bar.detail.contains("veranda-offered"));
            op.forget_source();
            assert!(op.source().is_none());
        }
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_not_offered_because_the_file_behind_it_would_stay() {
    let folder = Folder::new("link");
    std::os::unix::fs::symlink(folder.0.join("token.txt"), folder.0.join("link.txt")).unwrap();
    for (name, offered) in [("token.txt", true), ("link.txt", false)] {
        let mut op = storing(Some(folder.read(name)));
        op.phase = Phase::Finished;
        op.outcome = Some(Outcome::Completed);
        let number = op.look().unwrap();
        assert!(op.looked(1, number, look(Finding::Confirmed)));
        assert_eq!(op.source().is_some(), offered);
    }
}

#[test]
fn only_the_answer_to_the_newest_look_counts() {
    let mut op = storing(None);
    op.phase = Phase::Finished;
    op.outcome = Some(Outcome::Unknown);
    let first = op.look().unwrap();
    // "Refresh state" was pressed before the host answered.
    op.finding = None;
    let second = op.look().unwrap();
    assert!(!op.looked(1, first, look(Finding::Denied)));
    assert!(op.finding.is_none());
    assert!(op.looked(1, second, look(Finding::Confirmed)));
    assert_eq!(op.finding, Some(Finding::Confirmed));
    assert_eq!(op.look(), None, "it is known");
}

#[test]
fn a_file_that_was_not_deleted_is_not_called_deleted() {
    for (end, text, stays) in [
        (Deletion::Done, "is deleted", false),
        (Deletion::Missing, "not in its folder", false),
        (Deletion::Changed, "was not deleted", false),
        (Deletion::Failed, "could not be deleted", true),
    ] {
        let said = deleted(end);
        assert!(said.0.contains(text), "{}", said.0);
        assert_eq!(said.1, stays);
    }
}

#[test]
fn an_unknown_outcome_stays_unknown_whatever_the_host_shows() {
    let mut op = storing(None);
    op.phase = Phase::Finished;
    op.outcome = Some(Outcome::Unknown);
    let number = op.look().unwrap();
    assert!(op.looked(1, number, look(Finding::Confirmed)));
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
    let (shown, _) = row(&[("consumer", json!("ci"))]);
    assert_eq!(
        shown.detail, "token · stored · used by ci",
        "nobody knows which value it uses"
    );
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

#[test]
fn a_line_break_in_the_field_is_told() {
    let said = |text: &str| typed_line_break(&protected::Secret::new(text.into())).is_some();
    assert!(!said("invented"));
    for text in ["invented\n", "invented\r\n", "inven\nted", "\ninvented"] {
        assert!(said(text), "{text:?}");
    }
}

#[test]
fn a_replaced_secret_leads_on_to_what_uses_it() {
    let next = (
        "keys".to_owned(),
        vec!["materialize".into(), "global".into()],
    );
    for (outcome, finding, offered) in [
        (Outcome::Completed, Finding::Confirmed, true),
        (Outcome::Completed, Finding::Unread, true),
        (Outcome::Unknown, Finding::Confirmed, false),
    ] {
        for next in [None, Some(next.clone())] {
            let mut op = storing(None);
            op.root.secret.as_mut().unwrap().next.clone_from(&next);
            op.phase = Phase::Finished;
            op.outcome = Some(outcome.clone());
            assert_eq!(op.put_in_use(), None, "not read yet");
            let number = op.look().unwrap();
            assert!(op.looked(1, number, look(finding.clone())));
            let offered = offered && next.is_some();
            assert_eq!(op.put_in_use(), next.as_ref().filter(|_| offered));
            let bar = op.bar(false).unwrap();
            let shown = bar.buttons.iter().any(|(one, _)| *one == Button::PutInUse);
            assert_eq!(shown, offered, "{finding:?}");
            assert_eq!(bar.detail.contains("earlier value"), offered);
            assert!(!offered || bar.icon != Icon::Ok);
        }
    }
}
