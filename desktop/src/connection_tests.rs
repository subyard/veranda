use super::*;
use serde_json::{json, Value};
use veranda_lib::client::Setting;
use veranda_lib::local_fleet::NativeError;
use veranda_lib::vocabulary::{Capability, CONTRACT_REVISION};

fn subyard(revision: u32) -> Subyard {
    let all = Capability::ALL.iter().map(|has| has.as_str().to_owned());
    Subyard::new("0.44.0", revision, all.collect())
}
fn profile(change: Value) -> Profile {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contract/yard-rpc/v1/fixtures/profile-list.json"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let list: Value = serde_json::from_str(&text).unwrap();
    let mut profile = list["result"]["profiles"][0].clone();
    for (name, value) in change.as_object().unwrap() {
        profile[name] = value.clone();
    }
    serde_json::from_value(profile).unwrap()
}
fn github() -> Profile {
    profile(json!({"name":"github","setup":{
        "title":"GitHub App","instructions":["Create an app."],
        "fields":[{"name":"app_id","label":"App ID","kind":"numeric-string"}],
    }}))
}
fn form() -> Result<Form, String> {
    Ok(Form::of(&subyard(CONTRACT_REVISION), &github())
        .unwrap()
        .unwrap())
}
/// The switch as the host has it: its value, and whether somebody chose that.
fn git(value: &str, chosen: bool, applied: Step) -> Git {
    let status = if chosen { "effective" } else { "unset" };
    let setting: Setting = serde_json::from_value(json!({
        "name":"GITHUB_GIT_MODE", "kind":"scalar", "type":"string", "default":"off",
        "value":value, "valueAvailable":true, "aliases":[], "scopes":["shipped","yard"],
        "syncable":true, "merge":"replace", "application":"yard init", "owner":"profile:github",
        "enum":["off","broker-first"], "minimum":0, "maximum":0, "optional":false,
        "editable":true, "provenance":[{"scope":"yard","role":"yard","status":status}],
    }))
    .unwrap();
    Git::of(Some(&setting), applied)
}
fn progress(connected: Step, enabled: Step, git: Git) -> Progress {
    Progress {
        connected,
        enabled,
        git: Some(git),
    }
}
fn refused() -> Step {
    Step::Unknown(Some(NativeError::new("plan_failed", "Made up.")))
}
fn see(progress: &Progress) -> Shown {
    shown("github", &form(), Some(progress))
}
fn label(shown: &Shown) -> Option<&str> {
    shown.button.as_ref().map(|lead| match lead {
        Lead::Connect(label) => label.as_str(),
        Lead::Plan(label, _) => label,
    })
}

#[test]
fn a_host_that_is_too_old_says_so_only_for_what_veranda_knows() {
    let old = Subyard::new("0.42.1", CONTRACT_REVISION - 1, vec![]);
    let plain = profile(json!({"name":"github"}));
    let found = forms(&old, &[profile(json!({"name":"android"})), plain]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "github");
    let text = found[0].1.as_ref().unwrap_err();
    assert!(text.starts_with("Needs Subyard"), "{text}");
    let shown = shown("github", &found[0].1, None);
    assert_eq!((&shown.text, &shown.button), (text, &None));
    let current = forms(&subyard(CONTRACT_REVISION), &[profile(json!({})), github()]);
    assert_eq!(current.len(), 1);
    assert!(current[0].1.is_ok());
}

#[test]
fn before_the_first_answer_nothing_can_be_pressed() {
    let shown = shown("github", &form(), None);
    assert!(shown.button.is_none() && shown.switch.is_none() && !shown.again);
}

#[test]
fn a_host_that_shows_no_connection_offers_the_form_and_another_look() {
    let shown = see(&progress(
        refused(),
        Step::NotDone,
        git("off", false, Step::Unknown(None)),
    ));
    assert_eq!(label(&shown), Some("Connect GitHub…"));
    assert!(shown.again);
    let switch = shown.switch.unwrap();
    assert!(!switch.on);
    assert_eq!(switch.change, Err("Connect it first.".into()));
}

#[test]
fn a_connected_host_leads_through_the_steps_of_the_yard() {
    let fresh = git("off", false, Step::Unknown(None));
    let shown = see(&progress(Step::Done, Step::NotDone, fresh));
    // Nobody has asked for it, so the switch is the only way on.
    assert_eq!(label(&shown), None);
    assert_eq!(shown.switch.unwrap().change, Ok(enable("github")));

    let wanted = git("broker-first", true, Step::Unknown(None));
    let shown = see(&progress(Step::Done, Step::NotDone, wanted));
    assert_eq!(label(&shown), Some("Set up this yard…"));

    let shown = see(&progress(
        Step::Done,
        Step::Done,
        git("off", false, Step::Done),
    ));
    assert_eq!(label(&shown), Some("Use it for Git…"));
    let (command, arguments) = shown.switch.unwrap().change.unwrap();
    assert_eq!((&*command, &*arguments[2]), ("config", "broker-first"));

    let saved = git("broker-first", true, Step::NotDone);
    let shown = see(&progress(Step::Done, Step::Done, saved));
    assert_eq!(
        shown.button,
        Some(Lead::Plan("Update this yard…", ("init".into(), vec![])))
    );

    let done = git("broker-first", true, Step::Done);
    let shown = see(&progress(Step::Done, Step::Done, done));
    assert_eq!(label(&shown), None);
    assert!(matches!(shown.icon, Icon::Ok));
    // The host told what it has saved and applied, and not that a repository opens.
    assert!(shown.text.contains("Git in this yard is set to use it"));
    assert!(!shown.text.contains("Everything"));
}

#[test]
fn only_a_current_answer_without_a_connection_offers_one() {
    let of = |connected| progress(connected, Step::NotDone, git("off", false, Step::Done));
    assert!(!missing(None, true), "the host was not asked yet");
    assert!(!missing(Some(&of(Step::Unknown(None))), true));
    assert!(!missing(Some(&of(Step::Done)), true));
    for none in [Step::NotDone, refused()] {
        assert!(missing(Some(&of(none.clone())), true));
        assert!(!missing(Some(&of(none)), false), "it can be old");
    }
}

#[test]
fn turning_off_needs_no_connection_and_a_chosen_off_is_left_alone() {
    let on = git("broker-first", true, Step::Done);
    let switch = see(&progress(refused(), Step::Done, on)).switch.unwrap();
    assert!(switch.on);
    assert_eq!(switch.change.unwrap().1[2], "off");
    let off = git("off", true, Step::Done);
    let shown = see(&progress(Step::Done, Step::Done, off));
    assert_eq!(label(&shown), None);
}

#[test]
fn what_cannot_be_read_is_no_reason_to_switch() {
    let lost = || Step::Unknown(Some(NativeError::new("session_lost", "Made up.")));
    for progress in [
        progress(lost(), Step::Done, git("off", false, Step::Done)),
        progress(Step::Done, lost(), git("off", false, Step::Done)),
        progress(Step::Done, Step::Done, git("made-up", true, Step::Done)),
    ] {
        let shown = see(&progress);
        assert!(shown.again && shown.button.is_none());
        assert!(shown.switch.unwrap().change.is_err());
    }
}

#[test]
fn a_saved_choice_is_applied_before_the_host_tells_of_the_connection_again() {
    let data = json!({"schemaVersion":1,"refusals":[{"source":"release-gate","code":"transition-required","text":"T"}]});
    let mut error = NativeError::new("owner_repair_required", "Made up.");
    error.refusals = veranda_lib::refusals::parse(&data).ok().map(Box::new);
    let gated = || Step::Unknown(Some(error.clone()));
    for (value, change) in [
        ("broker-first", None),
        ("off", Some("Update this yard first.")),
    ] {
        let git = git(value, true, Step::NotDone);
        let shown = see(&progress(gated(), Step::Done, git));
        assert_eq!(label(&shown), Some("Update this yard…"), "{value}");
        assert!(!shown.again, "{value}");
        let blocked = shown.switch.unwrap().change.err();
        assert_eq!(blocked.as_deref(), change, "{value}");
    }
}
