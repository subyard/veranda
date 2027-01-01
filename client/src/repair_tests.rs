use super::*;
use crate::local_fleet::LocalYard;
use crate::protocol::YardKind;
use crate::readiness::Readiness;
use crate::vocabulary::{Capability, CONTRACT_REVISION};
use serde_json::json;

pub(crate) fn yard(name: &str) -> LocalYard {
    LocalYard {
        id: None,
        name: name.into(),
        kind: YardKind::Container,
        role: None,
        state: "stopped".into(),
        start_state: None,
        waiting_for_addresses: vec![],
        projects: vec![],
        readiness: None,
    }
}
pub(crate) fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../contract/yard-rpc/v1/fixtures/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}
fn host() -> LocalOwnerHost {
    LocalOwnerHost {
        id: "example".into(),
        yards: vec![yard("default")],
    }
}
fn subyard(revision: u32, without: Option<Capability>) -> Subyard {
    let all = Capability::ALL.iter().filter(|has| Some(**has) != without);
    Subyard::new(
        "0.46.0",
        revision,
        all.map(|has| has.as_str().into()).collect(),
    )
}
fn offer(value: Value) -> Option<Offer> {
    Repair::decode(&value)?.offer(&subyard(CONTRACT_REVISION, None), &host())
}
fn repair(command: &str, arguments: &[&str]) -> Value {
    json!({"command": command, "arguments": arguments, "yard": "default"})
}

#[test]
fn golden_repairs_become_requests_for_a_plan() {
    let refusal = |name: &str, index: usize| {
        fixture(name)["error"]["data"]["refusals"][index]["repair"].clone()
    };
    for (name, index, button, command, arguments, yard) in [
        (
            "error-gate-refusal",
            0,
            "Start yard",
            "start",
            &[][..],
            Some("default"),
        ),
        (
            "error-gate-refusal",
            1,
            "Finish update",
            "migrate",
            &[],
            None,
        ),
        (
            "error-yard-ssh-active",
            0,
            "End key access",
            "ssh-agent",
            &["lock"],
            Some("default"),
        ),
        (
            "error-config-checkout-diverged",
            0,
            "Take the shared version",
            "config",
            &["sync", "pull", "--set-aside"],
            Some("default"),
        ),
    ] {
        let offer = offer(refusal(name, index)).unwrap();
        assert_eq!(offer.action().button(), button);
        assert_eq!(offer.request().command(), command);
        assert_eq!(offer.request().arguments(), arguments);
        assert_eq!(offer.request().yard(), yard);
    }
}

fn count_repairs(value: &Value) -> usize {
    match value {
        Value::Array(items) => items.iter().map(count_repairs).sum(),
        Value::Object(members) => members
            .iter()
            .map(|(name, value)| usize::from(name == "repair") + count_repairs(value))
            .sum(),
        _ => 0,
    }
}

/// Also for the next contract: a repair in a place or form that Veranda does not know fails here.
#[test]
fn every_published_repair_has_its_button() {
    let fixtures = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contract/yard-rpc/v1/fixtures"
    );
    let all = subyard(CONTRACT_REVISION, None);
    let mut published = 0;
    for entry in std::fs::read_dir(fixtures).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let Some(name) = name.strip_suffix(".json") else {
            continue;
        };
        let frame = fixture(name);
        let mut offers = vec![];
        if let Ok(refusals) = crate::refusals::parse(&frame["error"]["data"]) {
            for item in &refusals.items {
                let offer = |repair: &Repair| repair.offer(&all, &host());
                offers.extend(item.repair.as_ref().and_then(offer));
            }
        }
        let readiness = Readiness::deserialize(&frame["result"]);
        for record in readiness.iter().flat_map(|read| &read.records) {
            let offer = |finding| record.offer(finding, &all, "default");
            offers.extend(record.findings.iter().filter_map(offer));
        }
        assert_eq!(offers.len(), count_repairs(&frame), "{name}");
        published += offers.len();
    }
    assert!(published >= 5, "{published}");
}

/// Each known form is spelled as in the contract.
#[test]
fn every_known_repair_is_a_request_of_the_contract() {
    for (name, button) in [
        ("start", "Start yard"),
        ("init", "Apply settings"),
        ("provision", "Set up Sample"),
        ("integration-enable", "Turn on Codex"),
        ("integration-disable", "Turn off Codex"),
        ("ssh-agent-lock", "End key access"),
        ("config-sync-pull", "Receive settings"),
        ("config-sync-pull-apply", "Receive and apply settings"),
        ("config-sync-pull-set-aside", "Take the shared version"),
        ("config-sync-push", "Save to shared settings"),
    ] {
        let params = fixture(&format!("request-plan-{name}"))["params"].clone();
        let value = json!({"command": params["command"], "arguments": params["arguments"],
            "yard": "default"});
        let offer = offer(value).unwrap();
        assert_eq!(offer.action().button(), button);
        assert_eq!(json!(offer.request().arguments()), params["arguments"]);
    }
    let update = offer(json!({"command": "update", "arguments": []})).unwrap();
    assert_eq!(update.action(), &Action::UPDATE_SUBYARD);
}

#[test]
fn a_request_outside_the_contract_or_the_repairs_has_no_button() {
    for (command, arguments) in [
        ("start", &["--force"][..]),
        ("migrate", &["--yes"]),
        ("cleanup", &[]),
        ("cleanup", &["--soft"]),
        ("cleanup", &["--hard"]),
        ("teardown", &[]),
        ("remove", &["Demo"]),
        ("clone", &["https://example.org/a.git"]),
        ("access", &["add", "--key", "x"]),
        ("config", &["set", "A", "b"]),
        ("config", &["sync", "connect", "https://example.org/a.git"]),
        ("integration", &["enable", "--all"]),
        ("provision", &["--force"]),
        ("shell", &[]),
        ("demo", &["run"]),
    ] {
        assert_eq!(offer(repair(command, arguments)), None, "{command}");
    }
}

#[test]
fn a_repair_is_only_for_the_host_that_sent_it() {
    let mut value = repair("start", &[]);
    assert!(offer(value.clone()).is_some());
    value["yard"] = json!("elsewhere");
    assert_eq!(offer(value.clone()), None);
    value.as_object_mut().unwrap().remove("yard");
    assert_eq!(offer(value), None);
    assert_eq!(offer(repair("update", &[])), None);
    // Without this capability it can come from another host behind the one that answers.
    let start = Repair::decode(&repair("start", &[])).unwrap();
    let relays = subyard(CONTRACT_REVISION, Some(Capability::YardReadinessDetailV1));
    assert_eq!(start.offer(&relays, &host()), None);
}

#[test]
fn a_repair_never_goes_around_a_function_that_is_not_offered() {
    let migrate = Repair::decode(&json!({"command": "migrate", "arguments": []})).unwrap();
    assert!(migrate.offer(&subyard(7, None), &host()).is_some());
    assert_eq!(migrate.offer(&subyard(6, None), &host()), None);
}

#[test]
fn a_button_needs_everything_that_its_plan_needs() {
    for (command, arguments) in [
        ("config", &["sync", "push"][..]),
        ("config", &["sync", "pull", "--set-aside"]),
    ] {
        let repair = Repair::decode(&repair(command, arguments)).unwrap();
        assert!(repair.offer(&subyard(7, None), &host()).is_some());
        let without = subyard(7, Some(Capability::HostSyncStatusV1));
        assert_eq!(repair.offer(&without, &host()), None);
    }
}

#[test]
fn a_malformed_repair_is_dropped() {
    let mut extra = repair("start", &[]);
    extra["host"] = json!("other");
    for wrong in [
        extra,
        json!("start"),
        json!(["start", [], "default"]),
        json!(["update", []]),
        json!({"command": "start"}),
        json!({"command": "start", "arguments": [7]}),
        json!({"command": "--start", "arguments": []}),
        json!({"command": "start", "arguments": ["a\u{202e}b"]}),
        json!({"command": "start", "arguments": ["x".repeat(MAX_TEXT + 1)]}),
        json!({"command": "start", "arguments": vec!["x"; MAX_ARGUMENTS + 1]}),
        json!({"command": "start", "arguments": [], "yard": "../x"}),
        json!({"command": "update", "arguments": [], "yard": null}),
    ] {
        assert_eq!(Repair::decode(&wrong), None, "{wrong}");
    }
}
