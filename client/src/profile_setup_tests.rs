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
    for form in forms {
        // The rest of the profile stays readable.
        let profile = profile(json!({"setup": form}));
        let answer = Form::of(&subyard(CONTRACT_REVISION, ""), &profile);
        assert_eq!(answer, Err(Unavailable::update_veranda()), "{form}");
    }
    let older = subyard(CONTRACT_REVISION - 1, "profile-setup-input-v1");
    assert_eq!(
        Form::of(&older, &profile(json!({}))).unwrap_err().text,
        "Needs Subyard 0.43.0 or newer. This server has 0.42.1."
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
        assert_eq!(enabled(&profile), step, "{selected} {convergence}");
    }
}
