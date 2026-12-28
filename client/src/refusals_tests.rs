use super::*;
use serde_json::json;

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../contract/yard-rpc/v1/fixtures/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn golden_gate_refusals_render_every_cause_and_typed_next_step() {
    let frame = fixture("error-gate-refusal");
    let refusals = parse(&frame["error"]["data"]).unwrap();
    assert_eq!(refusals.items.len(), 2);
    assert_eq!(refusals.items[0].code, "precondition-blocked");
    assert_eq!(
        refusals.items[0].command.as_deref(),
        Some("yard -Y default start")
    );
    assert_eq!(
        refusals.lines(),
        vec![
            "• yard default has a pending configuration change",
            "  Next: start the yard, then run yard -Y default start",
            "• profile route-client runtime is unavailable",
            "  Next: run yard migrate",
        ]
    );
}

#[test]
fn golden_config_refusals_never_show_the_owner_message() {
    let frame = fixture("error-config-refusal");
    let mut error = crate::local_fleet::NativeError::new("owner_request_failed", "Fixed text.");
    error.refusals = Some(parse(&frame["error"]["data"]).unwrap());
    let summary = error.summary();
    assert!(summary.starts_with("owner_request_failed: Fixed text.\n• profile \"route-client\""));
    assert!(summary.contains("• selected yard role forbids non-empty HOST_LINKS\n  Next: "));
    assert!(!summary.contains(frame["error"]["message"].as_str().unwrap()));
}

#[test]
fn every_golden_refusal_has_a_known_source_and_a_host_refusal_names_no_command() {
    let fixtures = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contract/yard-rpc/v1/fixtures"
    );
    let mut steps = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(fixtures).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let Some(name) = name
            .strip_suffix(".json")
            .filter(|name| name.starts_with("error-"))
        else {
            continue;
        };
        let refusals = parse(&fixture(name)["error"]["data"]).unwrap();
        let lines = refusals.lines();
        assert!(!lines.join("\n").contains("unknown source"), "{name}");
        if refusals.items[0].source == RefusalSource::Host {
            steps.insert(name.to_owned(), lines.get(1).cloned());
        }
    }
    // Only the advanced details have the step of a refusal that Veranda does not know.
    let shown = |name: &str| steps[name].as_deref().unwrap_or("");
    assert_eq!(
        shown("error-root-refusal"),
        "  Next: run yard init in an operator terminal on this host"
    );
    let plain = |name: &str| parse(&fixture(name)["error"]["data"]).unwrap().plain();
    for name in [
        "error-config-checkout-diverged",
        "error-incus-access-new-login",
    ] {
        assert!(plain(name).iter().any(|line| line == NO_STEP), "{name}");
    }
    assert_eq!(
        plain("error-root-refusal"),
        [
            "Subyard says: “a step needs root on the host, and this session cannot ask for it”",
            "What helps, as Subyard says: “run yard init in an operator terminal on this host”",
            NEEDS_ROOT,
        ]
    );
    assert!(plain("error-yard-ssh-active")[1].contains("close remote clients and shells"));
    assert!(plain("error-config-git-auth")[1].contains("Check Git credentials"));
}

#[test]
fn a_command_beside_the_words_of_a_host_is_only_an_advanced_detail() {
    let mut data = valid();
    data["refusals"][0]["source"] = json!("host");
    data["refusals"][0]["next"] = json!("Run git pull on the owner host");
    let refusals = parse(&data).unwrap();
    let help = "What helps, as Subyard says: “Run git pull on the owner host”";
    assert_eq!(refusals.plain(), ["Subyard says: “t”", help, NO_STEP]);
    assert_eq!(
        refusals.lines(),
        ["• t", "  Next: Run git pull on the owner host"]
    );

    data["refusals"][0]["action"] = json!({"verb": "init", "command": "yard init"});
    data["refusals"][0]["code"] = json!("yard-ssh-active");
    data["refusals"][0]["next"] = json!("close remote clients");
    let refusals = parse(&data).unwrap();
    assert!(!refusals.plain().concat().contains("yard init"));
    assert!(refusals.plain()[1].contains("close remote clients"));
    assert_eq!(refusals.plain()[2], NO_STEP);
    assert_eq!(
        refusals.lines(),
        ["• t", "  Next: close remote clients, then run yard init"]
    );
}

fn valid() -> Value {
    json!({"schemaVersion": 1, "future": {"ignored": true}, "refusals": [
        {"source": "config", "code": "role-forbids-setting", "text": "t", "future": 1}
    ]})
}

#[test]
fn unknown_fields_are_ignored_and_markers_are_rendered() {
    let mut data = valid();
    data["omitted"] = json!(3);
    data["incomplete"] = json!(true);
    let refusals = parse(&data).unwrap();
    assert_eq!(refusals.items.len(), 1);
    let lines = refusals.lines();
    assert_eq!(lines[1], "3 more causes that the host did not name.");
    assert_eq!(
        lines[2],
        "There are other causes that the host did not name."
    );
}

#[test]
fn the_words_of_subyard_are_marked_and_never_changed() {
    let mut data = valid();
    data["refusals"] = json!([
        {"source": "config", "code": "a", "text": "the role “x” forbids HOST_LINKS", "next": "change SSH_PORT",
         "action": {"verb": "migrate", "command": "yard migrate"}},
        {"source": "config", "code": "b", "text": "t",
         "action": {"verb": "migrate", "command": "yard migrate"}},
        {"source": "host", "code": "other", "text": "u", "next": "do it by hand"},
        {"source": "config", "code": "c", "text": "v"},
    ]);
    data["omitted"] = json!(2);
    let refusals = parse(&data).unwrap();
    assert_eq!(
        refusals.plain(),
        [
            "Subyard says: “the role \"x\" forbids HOST_LINKS”",
            "What helps, as Subyard says: “change SSH_PORT”",
            NO_STEP,
            "Subyard says: “t”",
            NO_STEP,
            "Subyard says: “u”",
            "What helps, as Subyard says: “do it by hand”",
            NO_STEP,
            "Subyard says: “v”",
            "2 more causes that the host did not name.",
        ]
    );
    assert!(refusals.lines().join("\n").contains("yard migrate"));
}

#[test]
fn a_refusal_from_an_unknown_source_keeps_its_text_and_shows_unknown() {
    let mut data = valid();
    data["refusals"][0]["source"] = json!("future-source");
    let refusals = parse(&data).unwrap();
    assert_eq!(
        refusals.items[0].source,
        RefusalSource::Unknown("future-source".into())
    );
    assert_eq!(refusals.items[0].source.label(), "unknown");
    assert_eq!(refusals.lines(), ["• unknown source · t"]);
}

#[test]
fn format_characters_are_detected_and_ordinary_text_is_accepted() {
    for number in [
        0xAD, 0x34F, 0x61C, 0x200B, 0x200E, 0x2028, 0x202E, 0x2060, 0x2066, 0x206A, 0x206F, 0xFEFF,
        0xE0001,
    ] {
        let c = char::from_u32(number).unwrap();
        assert!(!text(&format!("a{c}b"), MAX_TEXT), "U+{number:04X}");
    }
    assert!(text("café — می\u{200c}خواهم", MAX_TEXT));
    assert!(!text("a\u{2069}b", MAX_TEXT));
}

#[test]
fn data_outside_the_contract_is_rejected_whole() {
    type Mutation = Box<dyn Fn(&mut Value)>;
    let cases: Vec<(&str, Mutation, Rejected)> = vec![
        (
            "not an object",
            Box::new(|v| *v = json!("text")),
            Rejected::Shape,
        ),
        (
            "schema",
            Box::new(|v| v["schemaVersion"] = json!(2)),
            Rejected::Schema,
        ),
        (
            "empty",
            Box::new(|v| v["refusals"] = json!([])),
            Rejected::Bounds,
        ),
        (
            "too many",
            Box::new(|v| {
                let one = v["refusals"][0].clone();
                v["refusals"] = Value::Array(vec![one; MAX_ARRAY_ITEMS + 1]);
            }),
            Rejected::Bounds,
        ),
        (
            "source type",
            Box::new(|v| v["refusals"][0]["source"] = json!(7)),
            Rejected::Shape,
        ),
        (
            "code",
            Box::new(|v| v["refusals"][0]["code"] = json!("../x")),
            Rejected::Text,
        ),
        (
            "control",
            Box::new(|v| v["refusals"][0]["text"] = json!("a\u{1b}[31m")),
            Rejected::Text,
        ),
        (
            "bidi override",
            Box::new(|v| v["refusals"][0]["text"] = json!("safe\u{202e}txt.exe")),
            Rejected::Text,
        ),
        (
            "zero width",
            Box::new(|v| v["refusals"][0]["next"] = json!("run\u{200b} yard")),
            Rejected::Text,
        ),
        (
            "blank",
            Box::new(|v| v["refusals"][0]["text"] = json!("")),
            Rejected::Text,
        ),
        (
            "long",
            Box::new(|v| v["refusals"][0]["next"] = json!("x".repeat(MAX_TEXT + 1))),
            Rejected::Text,
        ),
        (
            "command",
            Box::new(|v| {
                v["refusals"][0]["action"] = json!({"verb": "start", "command": "rm -rf /"})
            }),
            Rejected::Text,
        ),
        (
            "type",
            Box::new(|v| v["refusals"][0]["text"] = json!(7)),
            Rejected::Shape,
        ),
    ];
    for (name, mutate, want) in cases {
        let mut data = valid();
        mutate(&mut data);
        assert_eq!(parse(&data), Err(want), "{name}");
    }
}

#[test]
fn refusals_accept_the_contract_array_bound() {
    let mut data = valid();
    let refusal = data["refusals"][0].clone();
    data["refusals"] = Value::Array(vec![refusal; MAX_ARRAY_ITEMS]);
    assert_eq!(parse(&data).unwrap().items.len(), MAX_ARRAY_ITEMS);
}

#[test]
fn refused_administrator_rights_are_typed_only_as_the_whole_cause() {
    let golden = fixture("error-root-refusal")["error"]["data"].clone();
    let root = |data: &Value| parse(data).unwrap().root();
    assert_eq!(root(&golden), Some(RootRefusal::Unavailable));
    for (code, expected) in [
        ("root-authorization-failed", Some(RootRefusal::Failed)),
        ("root-authorization-timed-out", Some(RootRefusal::TimedOut)),
        (
            "root-authorization-not-session-wide",
            Some(RootRefusal::NotSessionWide),
        ),
        ("root-authorization-later", None),
    ] {
        let mut data = golden.clone();
        data["refusals"][0]["code"] = json!(code);
        assert_eq!(root(&data), expected, "{code}");
        data["refusals"][0]["source"] = json!("config");
        assert_eq!(root(&data), None, "{code} of another source");
    }
    for (key, value) in [("omitted", json!(1)), ("incomplete", json!(true))] {
        let mut data = golden.clone();
        data[key] = value;
        assert_eq!(root(&data), None, "{key}");
    }
    let mut data = golden.clone();
    let second = data["refusals"][0].clone();
    data["refusals"].as_array_mut().unwrap().push(second);
    assert_eq!(root(&data), None);
}
