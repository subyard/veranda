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
fn golden_gate_refusals_show_every_cause_and_no_command() {
    let frame = fixture("error-gate-refusal");
    let refusals = parse(&frame["error"]["data"]).unwrap();
    assert_eq!(refusals.items.len(), 2);
    assert_eq!(
        refusals.plain(),
        [
            "Something on this host must be done before Subyard accepts changes.",
            "A part of the installed Subyard is not ready yet.",
        ]
    );
    let advanced = refusals.advanced().join("\n");
    assert!(advanced.contains("precondition-blocked (release-gate)"));
    assert!(advanced.contains("yard -Y default start"));
    assert!(advanced.contains("yard default has a pending configuration change"));
}

#[test]
fn no_golden_refusal_shows_a_step_for_a_terminal_or_the_owner_message() {
    let mut seen = 0;
    let fixtures = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contract/yard-rpc/v1/fixtures"
    );
    for entry in std::fs::read_dir(fixtures).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let Some(name) = name
            .strip_suffix(".json")
            .filter(|name| name.starts_with("error-"))
        else {
            continue;
        };
        let frame = fixture(name);
        let refusals = parse(&frame["error"]["data"]).unwrap();
        let mut error = crate::local_fleet::NativeError::new("owner_request_failed", "Fixed text.");
        error.refusals = Some(Box::new(refusals.clone()));
        let summary = error.plain();
        assert!(!summary.contains(frame["error"]["message"].as_str().unwrap()));
        for item in &refusals.items {
            seen += 1;
            // The next step of a code without own words is a quotation.
            let next = item.next.as_ref().filter(|_| item.help().is_none());
            for hidden in [next, item.command.as_ref()].into_iter().flatten() {
                assert!(!summary.contains(hidden.as_str()), "{name}: {summary}");
                assert!(refusals.advanced().contains(hidden), "{name}");
            }
        }
    }
    assert!(seen > 0);
}

/// A new code of the contract needs a text here, or a reason to have none.
#[test]
fn every_code_of_the_contract_has_words_of_veranda() {
    let vocabulary: Value =
        serde_json::from_str(include_str!("../../contract/yard-rpc/v1/vocabulary.json")).unwrap();
    let keys = |codes: &Value| -> Vec<String> {
        // One list, or codes with their own first revision.
        match codes {
            Value::Array(codes) => codes
                .iter()
                .map(|code| code.as_str().unwrap().into())
                .collect(),
            codes => codes.as_object().unwrap().keys().cloned().collect(),
        }
    };
    let gate: serde_json::Map<_, _> = vocabulary["errorCodes"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, code)| code["group"] == "release-gate")
        .map(|(name, code)| (name.clone(), code.clone()))
        .collect();
    for (source, codes) in [
        (
            RefusalSource::Config,
            &vocabulary["refusalCodes"]["config"]["codes"],
        ),
        (
            RefusalSource::Host,
            &vocabulary["refusalCodes"]["host"]["codes"],
        ),
        (RefusalSource::ReleaseGate, &Value::Object(gate)),
    ] {
        let mut listed = refusal_texts::listed(&source);
        listed.sort_unstable();
        let mut expected = keys(codes);
        // Their words depend on how the password was asked for.
        expected.retain(|code| !code.starts_with("root-authorization-"));
        expected.sort_unstable();
        assert_eq!(listed, expected, "{}", source.as_str());
    }
    for source in [
        RefusalSource::Config,
        RefusalSource::Host,
        RefusalSource::ReleaseGate,
    ] {
        for code in refusal_texts::listed(&source) {
            let shown = refusal_texts::text(&source, code, &[]).unwrap();
            assert!(
                shown.ends_with('.') && !shown.contains("{}"),
                "{code}: {shown}"
            );
            assert!(
                !shown.contains("yard ") || !shown.contains(" yard -"),
                "{shown}"
            );
        }
    }
    let plain = |name: &str| parse(&fixture(name)["error"]["data"]).unwrap().plain();
    assert_eq!(
        plain("error-root-refusal"),
        [
            "Subyard says: “a step needs root on the host, and this session cannot ask for it”",
            "What helps, as Subyard says: “run yard init in an operator terminal on this host”",
            NEEDS_ROOT,
        ]
    );
}

#[test]
fn names_are_shown_except_those_of_settings() {
    let mut data = valid();
    data["refusals"][0]["code"] = json!("unknown-integration");
    data["refusals"][0]["names"] = json!(["later-tool"]);
    assert_eq!(
        parse(&data).unwrap().plain(),
        ["“later-tool” is not known to this Subyard. Turn it off, or update Subyard."]
    );
    data["refusals"][0]["code"] = json!("role-forbids-setting");
    data["refusals"][0]["names"] = json!(["HOST_LINKS"]);
    let refusals = parse(&data).unwrap();
    assert_eq!(
        refusals.plain(),
        ["A setting is not allowed in this kind of yard. Reset it."]
    );
    assert!(refusals.advanced().contains(&"HOST_LINKS".to_owned()));
    data["refusals"][0]["names"] = json!(["a b"]);
    assert_eq!(parse(&data), Err(Rejected::Text));
}

#[test]
fn a_repair_outside_the_contract_drops_the_repair_and_keeps_the_refusal() {
    let mut data = valid();
    data["refusals"][0]["repair"] = json!({"command": "start", "arguments": [], "yard": "default"});
    assert!(parse(&data).unwrap().items[0].repair.is_some());
    data["refusals"][0]["repair"]["future"] = json!(true);
    let refusals = parse(&data).unwrap();
    assert_eq!(
        (refusals.items.len(), &refusals.items[0].repair),
        (1, &None)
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
    let lines = refusals.plain();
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
    assert!(refusals.advanced().join("\n").contains("yard migrate"));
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
    assert_eq!(refusals.plain(), ["Subyard says: “t”"]);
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
            "array",
            Box::new(|v| *v = json!([1, v["refusals"]])),
            Rejected::Shape,
        ),
        (
            "refusal as an array",
            Box::new(|v| {
                v["refusals"][0] = json!(["config", "x", null, "t", null, null, [], null])
            }),
            Rejected::Shape,
        ),
        (
            "action as an array",
            Box::new(|v| v["refusals"][0]["action"] = json!(["start", "yard start"])),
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
