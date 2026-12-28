use super::*;
use serde_json::{json, Value};
use veranda_lib::local_fleet::YardKey;

type Level<'a> = (&'a str, &'a str, &'a str);
const YARD_LIST: Level = ("list", "yard", LOCAL_ROLE);
const YARD_EXCLUDED: Level = ("excluded", "yard", LOCAL_ROLE);
const YARD_ADD: Level = ("add", "yard", LOCAL_ROLE);
const YARD_REMOVE: Level = ("remove", "yard", LOCAL_ROLE);
const SHARED_ADD: Level = ("add", "shared", "Git scalar settings");
const SHARED_REMOVE: Level = ("remove", "shared", "Git scalar settings");
const DEFAULT: Level = ("default", "", "");

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../contract/yard-rpc/v1/fixtures/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap()).unwrap()["result"]
        .clone()
}

#[derive(serde::Deserialize)]
struct Yard {
    profiles: Vec<Profile>,
    selection: Selection,
    settings: Vec<Setting>,
}
impl Yard {
    fn form(&self, state: &AppState) -> ProfileForm {
        ProfileForm::new(
            &self.profiles,
            &self.selection,
            &self.settings,
            state,
            &key(),
        )
    }
}

/// A yard as the owner reports it: the levels of each profile and the raw text of the two
/// settings of the yard, where None stands for a value that is not reported.
fn yard(profiles: &[(&str, &[Level])], add: Option<&str>, remove: Option<&str>) -> Yard {
    let list = fixture("profile-list");
    let profiles_template = list["profiles"][0].clone();
    let mut profiles: Vec<_> = profiles
        .iter()
        .map(|(name, levels)| {
            let mut profile = profiles_template.clone();
            profile["name"] = json!(name);
            profile["provenance"] = levels
                .iter()
                .map(
                    |(action, scope, role)| json!({"action": action, "scope": scope, "role": role}),
                )
                .collect();
            profile
        })
        .collect();
    let mut settings = fixture("settings-list")["settings"].clone();
    let template = settings[0].clone();
    for (name, value) in [(ADD, add), (REMOVE, remove)] {
        let mut setting = template.clone();
        setting["name"] = json!(name);
        let mut own = json!({"scope": "yard", "role": LOCAL_ROLE, "status": "effective"});
        match value {
            Some(value) => own["value"] = json!(value),
            None => own["status"] = json!("overridden"),
        }
        setting["provenance"] = json!([
            {"scope": "yard", "role": "Git scalar settings", "status": "effective", "value": "git-level"},
            own
        ]);
        settings.as_array_mut().unwrap().push(setting);
    }
    // The owner always names the level of a default profile.
    let mut other = profiles_template.clone();
    other["name"] = json!("default-profile");
    other["provenance"] = json!([{"action": "default"}]);
    profiles.push(other);
    let mut selection = list["selection"].clone();
    selection["effective"] = json!(["default-profile"]);
    selection["provenance"] = json!([]);
    serde_json::from_value(json!({
        "profiles": profiles, "selection": selection, "settings": settings
    }))
    .unwrap()
}

fn key() -> StateKey {
    StateKey {
        connection: None,
        host: "owner".into(),
        yard: Some(YardKey::Name("default".into())),
    }
}

/// The settings that one switch saves for the yard.
fn switch(details: &Yard, name: &str, active: bool) -> Vec<String> {
    let mut form = details.form(&AppState::default());
    assert_eq!(form.blocked(), None);
    assert_ne!(form.selected(name), active);
    assert_eq!(form.change(), None, "an untouched form changes nothing");
    let draft = form.toggle(name, active);
    assert_eq!(draft, (format!("profile:{name}"), active.to_string()));
    let mut change = form.change().unwrap();
    assert_eq!(change.remove(0), "set");
    let scope = change.split_off(change.len() - 3);
    assert_eq!(scope, ["--scope", "yard", "--local"]);
    change
}

#[test]
fn a_switch_changes_only_its_profile_in_the_yards_own_settings() {
    type Case<'a> = (
        &'a str,
        &'a [Level<'a>],
        &'a str,
        &'a str,
        bool,
        &'a [&'a str],
    );
    let cases: &[Case] = &[
        ("in neither", &[], "", "", true, &[ADD, "x"]),
        ("beside others", &[], "a", "b", true, &[ADD, "a x"]),
        ("a default", &[DEFAULT], "a", "b", false, &[REMOVE, "b x"]),
        (
            "in ADD",
            &[YARD_ADD],
            "a x unlisted",
            "b",
            false,
            &[ADD, "a unlisted"],
        ),
        (
            "in REMOVE",
            &[DEFAULT, YARD_REMOVE],
            "a",
            "x b",
            true,
            &[REMOVE, "b"],
        ),
        (
            "in REMOVE, off below",
            &[YARD_REMOVE],
            "a",
            "b x",
            true,
            &[ADD, "a x", REMOVE, "b"],
        ),
        (
            "in ADD, on below",
            &[SHARED_ADD, YARD_ADD],
            "x",
            "",
            false,
            &[ADD, "", REMOVE, "x"],
        ),
        ("shared on", &[SHARED_ADD], "", "", false, &[REMOVE, "x"]),
        (
            "shared off",
            &[DEFAULT, SHARED_REMOVE],
            "",
            "",
            true,
            &[ADD, "x"],
        ),
        (
            "in a full list",
            &[YARD_LIST],
            "",
            "",
            false,
            &[REMOVE, "x"],
        ),
        (
            "not in a full list",
            &[SHARED_ADD, YARD_EXCLUDED],
            "",
            "",
            true,
            &[ADD, "x"],
        ),
        (
            "beside one in both",
            &[YARD_ADD],
            "a x b",
            "b unlisted a",
            false,
            &[ADD, "a b"],
        ),
        (
            "in both",
            &[YARD_ADD, YARD_REMOVE],
            "x",
            "x",
            true,
            &[REMOVE, ""],
        ),
    ];
    for (name, levels, add, remove, active, expected) in cases {
        let details = yard(
            &[
                ("a", if add.contains('a') { &[YARD_ADD] } else { &[] }),
                (
                    "b",
                    if remove.contains('b') {
                        &[YARD_REMOVE]
                    } else {
                        &[]
                    },
                ),
                ("x", levels),
            ],
            Some(add),
            Some(remove),
        );
        assert_eq!(switch(&details, "x", *active), *expected, "{name}");
    }
}

#[test]
fn an_owner_without_the_two_settings_keeps_the_full_list() {
    let mut details = fixture("profile-list");
    details["settings"] = fixture("settings-list")["settings"].clone();
    let details: Yard = serde_json::from_value(details).unwrap();
    let mut form = details.form(&AppState::default());
    assert_eq!(
        form.toggle("resource-only", true),
        (PROFILE_SELECTION.into(), "sample resource-only".into())
    );
    assert_eq!(
        form.change().unwrap(),
        [
            "set",
            LIST,
            "sample resource-only",
            "--scope",
            "yard",
            "--local"
        ]
    );
}

#[test]
fn choices_that_cannot_be_saved_or_read_disable_the_switches() {
    // An empty value is not reported either, so only the profile levels tell them apart.
    let empty = yard(&[("x", &[])], None, None);
    assert_eq!(switch(&empty, "x", true), [ADD, "x"]);
    let withheld = yard(&[("x", &[YARD_ADD])], None, None);
    let future = yard(&[("x", &[("future", "yard", "new")])], Some(""), Some(""));
    for details in [withheld, future] {
        let form = details.form(&AppState::default());
        assert!(form.blocked().is_some() && form.change().is_none());
    }
}

#[test]
fn missing_information_disables_the_switches() {
    let blocked = |change: &dyn Fn(&mut Value, &mut Value)| {
        let mut list = fixture("profile-list");
        let mut settings = fixture("settings-list")["settings"].clone();
        for name in [ADD, REMOVE] {
            let mut setting = settings[0].clone();
            setting["name"] = json!(name);
            setting["provenance"] = json!([
                {"scope": "yard", "role": LOCAL_ROLE, "status": "overridden"}
            ]);
            settings.as_array_mut().unwrap().push(setting);
        }
        list["selection"]["effective"] = json!(["sample"]);
        list["selection"]["provenance"] = json!([]);
        change(&mut list, &mut settings);
        list["settings"] = settings;
        let details: Yard = serde_json::from_value(list).unwrap();
        let form = details.form(&AppState::default());
        // The switches still show what the owner reports.
        let shown = form.selected("sample");
        assert!(form.blocked().is_none() || shown && form.change().is_none());
        form.blocked().is_some()
    };
    let add = |settings: &Value| settings.as_array().unwrap().len() - 2;
    assert!(!blocked(&|_, _| ()));
    assert!(blocked(&|list, _| {
        for profile in list["profiles"].as_array_mut().unwrap() {
            profile.as_object_mut().unwrap().remove("provenance");
        }
    }));
    // The engine leaves out a value of more than 8,192 bytes, which is in effect.
    assert!(blocked(&|_, settings| {
        let add = add(settings);
        settings[add]["provenance"][0]["status"] = json!("effective");
    }));
    assert!(blocked(&|_, settings| {
        let add = add(settings);
        settings[add]["editable"] = json!(false);
    }));
    assert!(blocked(&|_, settings| {
        settings.as_array_mut().unwrap().pop();
    }));
    assert!(blocked(&|list, _| {
        list["selection"]["provenance"] = json!([
            {"scope": "command", "role": "command override", "status": "effective"}
        ]);
    }));
}

#[test]
fn a_full_list_draft_becomes_switches_once() {
    let mut state = AppState::default();
    let list = "default-profile on gone";
    state
        .remember(key(), PROFILE_SELECTION.into(), list.into())
        .unwrap();
    let mut details = yard(
        &[("on", &[]), ("off", &[SHARED_ADD]), ("same", &[])],
        Some(""),
        Some(""),
    );
    details.selection = serde_json::from_value(json!({
        "value": "", "requested": [], "present": false,
        "effective": ["default-profile", "off"], "provenance": []
    }))
    .unwrap();
    let form = details.form(&state);
    assert_eq!(
        form.convert(&details.selection, &mut state, &key()),
        Some(true)
    );
    assert!(!form.settle(&mut state, &key()));
    assert_eq!(state.value(&key(), PROFILE_SELECTION), None);
    let form = details.form(&state);
    assert_eq!(form.convert(&details.selection, &mut state, &key()), None);
    assert_eq!(form.change().unwrap()[1..5], [ADD, "on", REMOVE, "off"]);
    // The owner does not list this profile, so its draft stays.
    assert_eq!(state.value(&key(), "profile:gone"), Some("true"));
    state
        .remember(key(), "profile:gone".into(), "false".into())
        .unwrap();
    assert!(!form.settle(&mut state, &key()));
}

#[test]
fn an_old_full_list_yields_to_newer_drafts_and_to_the_draft_limit() {
    let details = yard(&[("x", &[]), ("y", &[])], Some(""), Some(""));
    let converted = |others: usize| {
        let mut state = AppState::default();
        let mut remember = |field: &str, value: &str| {
            state.remember(key(), field.into(), value.into()).unwrap();
        };
        remember(PROFILE_SELECTION, "default-profile x y");
        remember("profile:x", "false");
        for index in 0..others {
            remember(&format!("setting:S{index}"), "1");
        }
        let form = details.form(&state);
        let fits = form.convert(&details.selection, &mut state, &key());
        assert_eq!(state.value(&key(), PROFILE_SELECTION), None);
        assert_eq!(state.value(&key(), "profile:x"), Some("false"));
        let y = state.value(&key(), "profile:y").map(str::to_owned);
        (fits, y, state.drafts.len())
    };
    assert_eq!(converted(1), (Some(true), Some("true".into()), 3));
    assert_eq!(converted(126), (Some(true), Some("true".into()), 128));
    // One more list with two switches to add has no room.
    let mut state = AppState::default();
    for index in 0..127 {
        state
            .remember(key(), format!("setting:S{index}"), "1".into())
            .unwrap();
    }
    state
        .remember(
            key(),
            PROFILE_SELECTION.into(),
            "default-profile x y".into(),
        )
        .unwrap();
    let form = details.form(&state);
    assert_eq!(
        form.convert(&details.selection, &mut state, &key()),
        Some(false)
    );
    assert_eq!(state.drafts.len(), 127);
    assert_eq!(state.value(&key(), PROFILE_SELECTION), None);
}

#[test]
fn a_draft_survives_until_the_yard_has_it_and_then_follows_the_owner() {
    let mut state = AppState::default();
    state
        .remember(key(), "profile:x".into(), "true".into())
        .unwrap();
    let off = yard(&[("x", &[]), ("y", &[SHARED_ADD])], Some(""), Some(""));
    let form = off.form(&state);
    assert!(form.selected("x") && form.selected("y"));
    assert!(!form.settle(&mut state, &key()));
    assert_eq!(form.change().unwrap()[1..3], [ADD, "x"]);

    let on = yard(&[("x", &[YARD_ADD]), ("y", &[])], Some("x"), Some(""));
    let form = on.form(&state);
    assert_eq!(form.change(), None, "a shared change is not undone");
    assert!(form.settle(&mut state, &key()));
    assert!(state.drafts.is_empty());
}

#[test]
fn a_full_list_names_the_choices_it_hides() {
    let details = yard(
        &[
            ("listed", &[SHARED_ADD, YARD_LIST]),
            ("excluded", &[DEFAULT, YARD_EXCLUDED]),
            (
                "off",
                &[DEFAULT, ("remove", "host", LOCAL_ROLE), YARD_EXCLUDED],
            ),
            ("own", &[YARD_EXCLUDED, YARD_ADD]),
        ],
        Some("own"),
        Some(""),
    );
    assert_eq!(
        hidden_choices(&details.profiles).unwrap(),
        "A full list saved for this yard hides these choices: listed on for all hosts, off off for this host."
    );
    assert_eq!(
        hidden_choices(&yard(&[("own", &[SHARED_ADD, YARD_ADD])], Some("own"), None).profiles),
        None
    );
}
