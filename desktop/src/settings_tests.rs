use super::*;
use serde_json::{json, Value};
use veranda_lib::local_fleet::YardKey;
use veranda_lib::vocabulary::CONTRACT_REVISION;

fn subyard(revision: u32) -> Subyard {
    Subyard::new("0.46.0", revision, vec![])
}
fn yard() -> Scope {
    Scope {
        connection: None,
        yard: Some("web".into()),
    }
}
fn host() -> Scope {
    Scope {
        yard: None,
        ..yard()
    }
}
fn key() -> StateKey {
    StateKey {
        connection: None,
        host: "owner".into(),
        yard: Some(YardKey::Name("web".into())),
    }
}
/// The first setting of the fixture, a port, with other members.
fn setting(change: Value) -> Setting {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../contract/yard-rpc/v1/fixtures/settings-list.json"
    ))
    .unwrap();
    let mut setting = fixture["result"]["settings"][0].clone();
    for (field, value) in change.as_object().unwrap() {
        setting[field] = value.clone();
    }
    serde_json::from_value(setting).unwrap()
}
/// Levels from the lowest to the highest, as the host lists them.
fn levels(levels: &[(&str, &str, &str, &str)]) -> Value {
    let level = |(scope, role, status, value): &(&str, &str, &str, &str)| {
        let mut level = json!({"scope": scope, "role": role, "status": status});
        if *status != "unset" {
            level["value"] = json!(value);
        }
        level
    };
    json!({"provenance": levels.iter().map(level).collect::<Vec<_>>()})
}
const SHIPPED: (&str, &str, &str, &str) = ("default", "shipped", "overridden", "2222");
const IN_FORCE: (&str, &str, &str, &str) = ("default", "shipped", "effective", "2222");

#[test]
fn a_setting_that_is_not_understood_is_read_only_and_names_the_update_of_veranda() {
    let access = |change: Value, revision| {
        let view = view(
            &setting(change),
            &yard(),
            "atlas",
            &subyard(revision),
            false,
        );
        assert_eq!(
            view.editor.is_none(),
            view.locked.is_some() || view.missing.is_some()
        );
        (
            view.editor.is_some(),
            view.locked.as_deref() == Some(UNKNOWN),
        )
    };
    let newer = CONTRACT_REVISION + 1;
    assert_eq!(access(json!({}), newer), (true, false));
    let own = |status| levels(&[("yard", LOCAL_ROLE, status, "1")]);
    assert_eq!(access(own("overridden"), newer), (true, false));
    for unknown in [
        json!({"type": "future"}),
        json!({"kind": "future"}),
        json!({"application": "future"}),
        own("future"),
    ] {
        assert_eq!(access(unknown.clone(), CONTRACT_REVISION), (false, false));
        assert_eq!(access(unknown, newer), (false, true));
    }
    // An update of Veranda does not change what the host keeps to itself.
    for change in [
        json!({"type": "future", "editable": false}),
        json!({"type": "future", "scopes": ["host"]}),
        json!({"type": "executable"}),
        json!({"type": "executable", "application": "future"}),
    ] {
        assert_eq!(access(change, newer), (false, false));
    }
}

#[test]
fn only_a_value_of_a_level_above_the_built_in_one_is_a_change() {
    let host = ("host", LOCAL_ROLE, "effective", "2230");
    for (all, expected) in [
        (levels(&[IN_FORCE]), Some(false)),
        // Later releases call the same level otherwise.
        (
            levels(&[("default", "shipped defaults", "effective", "2222")]),
            Some(false),
        ),
        (levels(&[SHIPPED, host]), Some(true)),
        (levels(&[("host", LOCAL_ROLE, "unset", "")]), Some(false)),
        (levels(&[SHIPPED, ("yard", "x", "future", "1")]), None),
        (levels(&[]), None),
    ] {
        assert_eq!(changed(&setting(all.clone())), expected, "{all}");
    }
}

#[test]
fn a_row_says_what_holds_and_is_found_by_name_words_and_value() {
    let mut state = AppState::default();
    let port = setting(levels(&[
        SHIPPED,
        ("host", LOCAL_ROLE, "effective", "2230"),
    ]));
    let mut raw = json!({"name": "LIMITS_CPU", "owner": "yard-resources", "summary": "",
        "type": "string", "value": "", "application": "yard init"});
    raw["provenance"] = levels(&[("default", "shipped", "unset", "")])["provenance"].clone();
    let list = setting(json!({"name": "ENVIRONMENT_PROFILES_ADD"}));
    let later = setting(json!({"name": "LATER", "owner": "later-part", "application": "later"}));
    let all = [later, setting(raw), port, list];
    let shown = rows(&all, &yard(), &state, &key());
    let names: Vec<_> = shown.iter().map(|row| (&*row.name, row.topic)).collect();
    assert_eq!(
        names,
        [
            ("SSH_PORT", Topic::Network),
            ("LIMITS_CPU", Topic::Yard),
            ("LATER", Topic::Other)
        ]
    );
    assert_eq!(shown[0].title, "Host port for SSH connections to the yard");
    assert_eq!(
        shown[0].detail,
        "Takes effect with the next action of Subyard"
    );
    for row in &shown {
        let own = all.iter().find(|setting| setting.name() == row.name);
        assert_eq!(row.title, wording::setting(own.unwrap()));
    }
    assert!(environments(&[setting(
        json!({"name": "ENVIRONMENT_PROFILES"})
    )]));
    assert!(!environments(&all));
    // The title is the same without a description. A setting that is not known has only its name.
    assert_eq!(shown[1].title, "Number of CPUs the yard may use");
    assert_eq!(shown[2].title, "Later (Subyard says: “LATER”)");
    let mut known = AppState::default();
    known.advanced = true;
    let named = rows(&all, &yard(), &known, &key());
    assert_eq!(named[0].title, shown[0].title);
    assert_eq!(
        named[0].detail,
        "SSH_PORT · takes effect with the next action of Subyard"
    );
    assert_eq!(shown[1].detail, "Takes effect after “Apply settings”");
    assert!(shown[2].detail.contains("does not know when"));
    let changed: Vec<_> = shown
        .iter()
        .map(|row| row.passes(Filter::Changed))
        .collect();
    assert_eq!(changed, [true, false, false]);
    for query in ["ssh_port", "ssh port", " HOST PORT ", ""] {
        assert!(shown[0].found(query), "{query}");
    }
    assert!(!shown[1].found("port") && !shown[0].found("2230"));

    // A draft is listed with the changed ones, as it is not saved yet.
    state
        .remember(key(), format!("{DRAFT}LIMITS_CPU"), "6".into())
        .unwrap();
    let shown = rows(&all, &yard(), &state, &key());
    assert!(shown[1].draft && !shown[1].changed && shown[1].passes(Filter::Changed));

    assert_eq!(
        nothing(&shown, Filter::Changed, "later"),
        "No changed setting matches “later”. All settings have 1 that does."
    );
    assert_eq!(
        nothing(&shown, Filter::All, "zzz"),
        "No setting matches “zzz”."
    );
    assert_eq!(
        nothing(&[], Filter::Changed, ""),
        "All settings are at their defaults."
    );
}

#[test]
fn a_host_lists_what_it_can_set_and_a_yard_everything_that_applies_to_it() {
    for (scopes, on_host) in [
        (json!(["shipped", "host", "yard"]), true),
        (json!(["shared"]), true),
        (json!(["yard"]), false),
    ] {
        let setting = setting(json!({"scopes": scopes}));
        assert!(belongs(&setting, "yard"));
        assert_eq!(belongs(&setting, "host"), on_host, "{scopes}");
    }
}

#[test]
fn the_levels_stand_from_the_winning_one_down_and_only_the_own_one_can_be_reset() {
    let port = setting(levels(&[
        SHIPPED,
        ("host", "Git scalar settings", "overridden", "2230"),
        ("yard", LOCAL_ROLE, "effective", "2231"),
    ]));
    let shown = view(&port, &yard(), "atlas", &subyard(CONTRACT_REVISION), false);
    let places: Vec<_> = shown
        .layers
        .iter()
        .map(|layer| (&*layer.place, &*layer.value, layer.used))
        .collect();
    assert_eq!(
        places,
        [
            ("Yard web · saved on this host", "2231", true),
            ("atlas · shared settings", "2230", false),
            ("Built-in default", "2222", false),
        ]
    );
    let resets: Vec<_> = shown.layers.iter().map(|l| l.reset.as_deref()).collect();
    let back = "Reset goes back to 2230 from: atlas · shared settings";
    assert_eq!(resets, [Some(back), None, None]);
    assert_eq!(shown.range.as_deref(), Some("1 to 65535"));
    assert_eq!(
        shown.effect,
        "Takes effect with the next action of Subyard."
    );
    assert_eq!(shown.origin, "Now for yard web on atlas: 2222");
    // Advanced details stand beside the same words.
    let named = view(&port, &yard(), "atlas", &subyard(CONTRACT_REVISION), true);
    assert_eq!(named.title, shown.title);
    assert_eq!(named.origin, "SSH_PORT · now for yard web on atlas: 2222");
    let places: Vec<_> = named.layers.iter().map(|layer| &*layer.place).collect();
    assert_eq!(
        places,
        [
            "Yard web · saved on this host · yard (scalar settings)",
            "atlas · shared settings · host (Git scalar settings)",
            "Built-in default · default (shipped)",
        ]
    );
    // On the page of the host nothing here is its own.
    let shown = view(&port, &host(), "atlas", &subyard(CONTRACT_REVISION), false);
    assert!(shown.layers.iter().all(|layer| layer.reset.is_none()));
}

#[test]
fn a_shared_level_is_named_as_one_of_those_that_share_also_when_a_reset_leads_there() {
    let port = setting(levels(&[
        SHIPPED,
        ("shared", "Git scalar settings", "overridden", "2230"),
        ("yard", LOCAL_ROLE, "effective", "2231"),
    ]));
    let shown = view(&port, &yard(), "atlas", &subyard(CONTRACT_REVISION), false);
    let shared = "All hosts that share these settings · shared settings";
    assert_eq!(shown.layers[1].place, shared);
    let reset = format!("Reset goes back to 2230 from: {shared}");
    assert_eq!(shown.layers[0].reset, Some(reset));
}

#[test]
fn a_value_with_a_hidden_character_stays_as_it_is_and_is_never_edited_unseen() {
    let mut raw = levels(&[SHIPPED, ("yard", LOCAL_ROLE, "effective", "a\u{202e}b")]);
    raw["value"] = json!("a\u{202e}b");
    raw["type"] = json!("string");
    let shown = view(
        &setting(raw),
        &yard(),
        "atlas",
        &subyard(CONTRACT_REVISION),
        false,
    );
    assert_eq!(shown.layers[0].value, "a\u{202e}b");
    assert!(shown.layers[0].reset.is_some());
    assert!(shown.origin.ends_with("a\u{202e}b"));
    assert!(shown.editor.is_none() && shown.locked.is_some());
    // Joiners belong to names.
    let mut raw = levels(&[SHIPPED, ("yard", LOCAL_ROLE, "effective", "a\u{200c}b")]);
    raw["value"] = json!("a\u{200c}b");
    raw["type"] = json!("string");
    let shown = view(
        &setting(raw),
        &yard(),
        "atlas",
        &subyard(CONTRACT_REVISION),
        false,
    );
    assert_eq!(shown.editor, Some(Editor::Line));
}

#[test]
fn a_value_from_elsewhere_can_be_saved_for_the_yard_but_its_own_one_is_no_change() {
    let elsewhere = setting(levels(&[IN_FORCE]));
    let shown = view(
        &elsewhere,
        &yard(),
        "atlas",
        &subyard(CONTRACT_REVISION),
        false,
    );
    assert!(shown.changes("2222") && shown.changes("2231"));
    let own = setting(levels(&[
        SHIPPED,
        ("yard", LOCAL_ROLE, "effective", "2231"),
    ]));
    let shown = view(&own, &yard(), "atlas", &subyard(CONTRACT_REVISION), false);
    assert!(!shown.changes("2231") && shown.changes("2222"));

    // The draft ends once the yard has it, and not when the same value comes from elsewhere.
    let mut state = AppState::default();
    let field = format!("{DRAFT}SSH_PORT");
    state.remember(key(), field.clone(), "2222".into()).unwrap();
    assert!(!settle(&[elsewhere], &yard(), &mut state, &key()));
    state.remember(key(), field.clone(), "2231".into()).unwrap();
    assert!(settle(&[own], &yard(), &mut state, &key()));
    assert_eq!(state.value(&key(), &field), None);
}

#[test]
fn an_editor_fits_the_type_and_a_yes_or_no_reads_as_words() {
    let editor = |change| {
        let view = view(
            &setting(change),
            &yard(),
            "atlas",
            &subyard(CONTRACT_REVISION),
            false,
        );
        view.editor.unwrap()
    };
    assert_eq!(editor(json!({})), Editor::Line);
    assert_eq!(editor(json!({"type": "mount-list"})), Editor::Text);
    let choice = |pairs: &[(&str, &str)]| {
        let pairs = pairs.iter().map(|(a, b)| ((*a).into(), (*b).into()));
        Editor::Choice(pairs.collect())
    };
    assert_eq!(
        editor(json!({"type": "boolean"})),
        choice(&[("1", "yes"), ("0", "no")])
    );
    assert_eq!(
        editor(json!({"type": "string", "enum": ["a", "b"]})),
        choice(&[("a", "a"), ("b", "b")])
    );
    let yes = setting(json!({"type": "boolean", "value": "1"}));
    assert_eq!(now(&yes), "yes");
    let long = setting(json!({"type": "multiline", "value": "\na\nb\n"}));
    assert_eq!(now(&long), "2 lines");
}

#[test]
fn a_change_names_its_level_and_stays_on_the_host() {
    assert_eq!(
        set_arguments("SSH_PORT", "2231", &yard()),
        ["set", "SSH_PORT", "2231", "--scope", "yard", "--local"]
    );
    assert_eq!(
        unset_arguments("SSH_PORT", &host()),
        ["unset", "SSH_PORT", "--scope", "host", "--local"]
    );
}
