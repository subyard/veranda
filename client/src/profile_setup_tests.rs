use super::*;
use crate::vocabulary::{Capability, CONTRACT_REVISION};
use serde_json::{json, Value};

fn subyard(revision: u32, without: &str) -> Subyard {
    let has = Capability::ALL.iter().map(|has| has.as_str().to_string());
    Subyard::new(
        "0.42.1",
        revision,
        has.filter(|has| has != without).collect(),
    )
}
/// As a released engine describes it.
fn setup() -> Value {
    json!({
        "title": "Connect GitHub",
        "instructions": ["Create an <b>App</b>."],
        "fields": [
            {"name":"app_id","label":"App ID","kind":"numeric-string"},
            {"name":"installation_id","label":"Installation ID","kind":"positive-integer"},
        ],
    })
}
fn profile(change: Value) -> Profile {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contract/yard-rpc/v1/fixtures/profile-list.json"
    );
    let list: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut profile = list["result"]["profiles"][0].clone();
    for (name, value) in change.as_object().unwrap() {
        profile[name] = value.clone();
    }
    serde_json::from_value(profile).unwrap()
}

#[test]
fn the_form_is_the_one_of_the_host() {
    let current = subyard(CONTRACT_REVISION, "");
    let form = Form::of(&current, &profile(json!({"setup": setup()})));
    let form = form.unwrap().unwrap();
    assert_eq!(form.title(), "Connect GitHub");
    assert_eq!(form.instructions(), ["Create an <b>App</b>."], "plain text");
    let labels: Vec<_> = form.fields().iter().map(Field::label).collect();
    assert_eq!(labels, ["App ID", "Installation ID"]);
    let arguments = |values: [&str; 2]| form.arguments(&values.map(String::from));
    assert_eq!(
        arguments(["007", "42"]).unwrap(),
        [
            "setup",
            "sample",
            "--field",
            "app_id=007",
            "--field",
            "installation_id=42"
        ]
    );
    let too_big = "9223372036854775808";
    for bad in [
        ["", "42"],
        ["7x", "42"],
        ["7", ""],
        ["7", "0"],
        ["7", "-1"],
        ["7", "+1"],
        ["7", too_big],
    ] {
        assert!(arguments(bad).is_err(), "{bad:?}");
    }
    assert!(form.arguments(&["7".into()]).is_err(), "every field");
    assert_eq!(Form::of(&current, &profile(json!({}))), Ok(None));
}

#[test]
fn a_form_that_veranda_does_not_understand_says_so_and_is_not_guessed() {
    let mut forms = vec![json!("text"), json!({"title":"T"})];
    for (place, value) in [
        ("/fields/0/kind", json!("password")),
        ("/fields/0/name", json!("installation_id")),
        ("/fields/0/name", json!("a=b")),
        ("/fields/0/label", json!("a\u{1b}[2J")),
        ("/title", json!("")),
    ] {
        let mut form = setup();
        *form.pointer_mut(place).unwrap() = value;
        forms.push(form);
    }
    // Any other member can say that the value is a secret.
    for member in ["secret", "made-up"] {
        let mut form = setup();
        form["fields"][0][member] = json!(true);
        forms.push(form);
    }
    let mut form = setup();
    let field = |n| json!({"name":format!("f{n}"),"label":"L","kind":"numeric-string"});
    form["fields"] = (0..65).map(field).collect();
    forms.push(form);
    for form in forms {
        // The rest of the profile stays readable.
        let profile = profile(json!({"setup": form}));
        let answer = Form::of(&subyard(CONTRACT_REVISION, ""), &profile);
        assert_eq!(answer, Err(Unavailable::update_veranda()), "{form}");
    }
    let older = subyard(CONTRACT_REVISION - 1, "profile-setup-input-v1");
    assert_eq!(
        Form::of(&older, &profile(json!({}))).unwrap_err().text,
        "Needs Subyard 0.44.0 or newer. This server has 0.42.1."
    );
}

#[test]
fn a_selected_profile_counts_as_enabled_only_when_the_host_found_it_installed() {
    for (selected, convergence, step) in [
        (false, "unknown", Step::NotDone),
        (true, "unknown", Step::Unknown(None)),
        (true, "changes-required", Step::NotDone),
        (true, "invented", Step::Unknown(None)),
        (true, "current", Step::Done),
    ] {
        let profile = profile(json!({"selected":selected,"convergence":convergence}));
        assert_eq!(enabled(&profile, false), step, "{selected} {convergence}");
    }
}

/// As both released engines describe it.
fn mode(change: Value) -> Setting {
    let mut setting = json!({
        "name":"GITHUB_GIT_MODE", "kind":"scalar", "type":"string", "default":"off",
        "value":"off", "valueAvailable":true, "aliases":[], "scopes":["shipped","yard","command"],
        "syncable":true, "merge":"replace", "application":"yard init", "owner":"profile:github",
        "enum":["off","broker-first","broker-last"], "minimum":0, "maximum":0, "optional":false,
        "editable":true, "provenance":[
            {"scope":"default","role":"shipped defaults","status":"effective","value":"off"},
            {"scope":"command","role":"command override","status":"unset"},
        ],
    });
    for (name, value) in change.as_object().unwrap() {
        setting[name] = value.clone();
    }
    serde_json::from_value(setting).unwrap()
}

#[test]
fn the_choice_for_git_comes_from_the_values_and_the_state_of_the_host() {
    let git = |change: Value| Git::of(Some(&mode(change)), Step::Done);
    let set = |value| {
        operation(
            "config",
            &["set", GIT_MODE, value, "--scope", "yard", "--local"],
        )
    };
    let offered = git(json!({}));
    assert_eq!(offered.saved, Step::NotDone);
    assert_eq!(offered.turn_on, Ok(set("broker-first")));
    assert_eq!(offered.turn_off, Ok(set("off")));
    assert_eq!(offered.apply, Some(operation("init", &[])));
    for (value, saved) in [
        ("broker-first", Step::Done),
        ("broker-last", Step::Done),
        ("made-up", Step::Unknown(None)),
    ] {
        assert_eq!(git(json!({ "value": value })).saved, saved, "{value}");
    }
    let missing = git(json!({"enum":["off","made-up"]}));
    assert!(missing.turn_on.is_err() && missing.turn_off.is_ok());
    let fixed = json!([{"scope":"command","role":"r","status":"effective","value":"off"}]);
    for change in [
        json!({"editable":false}),
        json!({"scopes":["host"]}),
        json!({"provenance":fixed}),
    ] {
        let refused = git(change.clone());
        assert!(
            refused.turn_on.is_err() && refused.turn_off.is_err(),
            "{change}"
        );
    }
    let unknown = git(json!({"application":"made-up"}));
    assert_eq!((unknown.turn_on, unknown.apply), (Err(UNKNOWN), None));
    let next_command = git(json!({"application":"next command"}));
    assert_eq!(next_command.apply, None);
    let absent = Git::of(None, Step::Done);
    assert_eq!(absent.saved, Step::Unknown(None));
    assert_eq!(absent.applied, Step::Unknown(None));
    let strange = git(json!({"value":"made-up"}));
    assert_eq!(
        strange.applied,
        Step::Unknown(None),
        "nobody knows the choice"
    );
    assert!(absent.turn_on.is_err());
}

#[test]
fn only_a_step_that_is_known_to_be_open_is_offered() {
    let steps = || [Step::Done, Step::NotDone, Step::Unknown(None)];
    for connected in steps() {
        for enabled in steps() {
            for saved in steps() {
                for applied in steps() {
                    let progress = Progress {
                        connected: connected.clone(),
                        enabled: enabled.clone(),
                        git: Some(Git {
                            saved: saved.clone(),
                            applied: applied.clone(),
                            chosen: saved == Step::Done,
                            ..Git::unread(None)
                        }),
                    };
                    let facts = [&connected, &enabled, &saved, &applied];
                    let first = facts.iter().position(|step| **step != Step::Done);
                    let offers = [Next::Connect, Next::Enable, Next::SaveGit, Next::ApplyGit];
                    let expected = match first {
                        None => Next::Nothing,
                        Some(open) if *facts[open] == Step::NotDone => offers[open],
                        Some(_) => Next::CheckAgain,
                    };
                    assert_eq!(progress.next(), expected, "{progress:?}");
                    let again = progress.text().contains("Check again");
                    assert_eq!(again, expected == Next::CheckAgain, "{progress:?}");
                }
            }
        }
    }
}

/// Subyard 0.45.0 refuses the question about the connection from the moment a choice is saved until
/// it is applied.
#[test]
fn a_saved_choice_leads_on_although_the_host_refuses_every_other_plan() {
    let refused = |codes: &[&str]| {
        let refusal = |code: &&str| {
            json!({"source":"release-gate","code":code,"text":"T",
                "repair":{"command":"migrate","arguments":[]}})
        };
        let refusals: Vec<_> = codes.iter().map(refusal).collect();
        let data = json!({"schemaVersion":1,"refusals":refusals});
        let mut error = NativeError::new("owner_repair_required", "T");
        error.refusals = Some(Box::new(crate::refusals::parse(&data).ok().unwrap()));
        Step::Unknown(Some(error))
    };
    let gated = || refused(&["transition-required"]);
    let next = |connected, enabled, value: &str, scope: &str, applied| {
        let setting = mode(json!({"value":value,"provenance":[
            {"scope":scope,"role":"r","status":"effective","value":value}]}));
        let git = Some(Git::of(Some(&setting), applied));
        let progress = Progress {
            connected,
            enabled,
            git,
        };
        (progress.next(), progress.text())
    };
    for value in ["broker-first", "off"] {
        let (found, text) = next(gated(), Step::Done, value, "yard", Step::NotDone);
        assert_eq!(found, Next::ApplyGit, "{value}");
        assert!(!text.contains("connection"), "nobody knows it: {text}");
    }
    for (connected, enabled, scope, applied) in [
        (gated(), Step::Done, "default", Step::NotDone),
        (gated(), Step::Done, "yard", Step::Done),
        (gated(), Step::Done, "yard", Step::Unknown(None)),
        (gated(), Step::NotDone, "yard", Step::NotDone),
        (
            refused(&["transition-required", "recovery-pending"]),
            Step::Done,
            "yard",
            Step::NotDone,
        ),
        (Step::Unknown(None), Step::Done, "yard", Step::NotDone),
    ] {
        let (found, _) = next(connected, enabled, "off", scope, applied);
        assert_eq!(found, Next::CheckAgain, "{scope}");
    }
}
