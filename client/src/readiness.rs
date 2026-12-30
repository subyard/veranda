//! `yard.readiness`: what the last check of a yard found, one record for each thing checked.
use crate::actions::{Origin, ToolId};
use crate::client::text;
use crate::functions::Subyard;
use crate::local_fleet::NativeError;
use crate::protocol::{objects, ReadinessFreshness, RecordKind, RecordState};
use crate::repair::{Offer, Repair};
use crate::transport;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

const MAX_RECORDS: usize = 256;
const MAX_FINDINGS: usize = 16;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    schema_version: u32,
    pub running: bool,
    pub freshness: ReadinessFreshness,
    pub observed_at: Option<String>,
    #[serde(deserialize_with = "objects")]
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Record {
    pub kind: RecordKind,
    pub profile: Option<String>,
    pub name: Option<String>,
    pub state: RecordState,
    #[serde(deserialize_with = "objects")]
    pub findings: Vec<Finding>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Finding {
    /// Stable: Veranda has its own text for the ones it knows.
    pub id: String,
    /// Unverified text from inside the yard. It is for details only, never the answer.
    pub reason: String,
    #[serde(default, deserialize_with = "repair")]
    repair: Option<Repair>,
}
/// One that Veranda cannot read leaves the finding without a button.
fn repair<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Repair>, D::Error> {
    Value::deserialize(value).map(|value| Repair::decode(&value))
}

impl Record {
    /// The button of one of its findings. `yard` is the one that was asked, `subyard` that of the
    /// connection that answered. A kind of check that Veranda does not know has none.
    pub fn offer(&self, finding: &Finding, subyard: &Subyard, yard: &str) -> Option<Offer> {
        let app = self
            .name
            .as_deref()
            .and_then(|name| ToolId::parse(name).ok());
        let origin = match (&self.kind, &app) {
            (RecordKind::Security, _) => Origin::Security,
            (RecordKind::Resource, Some(app)) => Origin::App(app.as_str()),
            _ => return None,
        };
        finding.repair.as_ref()?.offer_for(subyard, yard, origin)
    }
}

impl Readiness {
    pub(crate) fn accept(self) -> Result<Self, NativeError> {
        let name = |value: &Option<String>| value.as_deref().is_none_or(|value| text(value, 128));
        let valid = self.schema_version == 1
            && self.records.len() <= MAX_RECORDS
            && name(&self.observed_at)
            && self.records.iter().all(|record| {
                name(&record.profile)
                    && name(&record.name)
                    && record.findings.len() <= MAX_FINDINGS
                    && record.findings.iter().all(|finding| {
                        !finding.id.is_empty()
                            && text(&finding.id, 63)
                            && text(&finding.reason, 512)
                    })
            });
        if valid {
            Ok(self)
        } else {
            Err(transport::invalid())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vocabulary::{Capability, CONTRACT_REVISION};
    use serde_json::json;

    fn fixture() -> Value {
        let text = include_str!("../../contract/yard-rpc/v1/fixtures/yard-readiness.json");
        serde_json::from_str::<Value>(text).unwrap()["result"].clone()
    }
    fn read(value: Value) -> Result<Readiness, NativeError> {
        serde_json::from_value::<Readiness>(value)
            .map_err(|_| transport::invalid())
            .and_then(Readiness::accept)
    }

    #[test]
    fn records_keep_their_findings_and_unknown_words_stay_unknown() {
        let readiness = read(fixture()).unwrap();
        assert_eq!(readiness.freshness, ReadinessFreshness::Current);
        assert_eq!(readiness.records[0].kind, RecordKind::Security);
        assert_eq!(readiness.records[1].state, RecordState::Drift);
        assert_eq!(readiness.records[1].findings[0].id, "core-stopped");
        assert_eq!(readiness.records[2].state, RecordState::Undetermined);
        let mut later = fixture();
        later["records"][0]["state"] = json!("later");
        assert_eq!(
            read(later).unwrap().records[0].state,
            RecordState::Unknown("later".into())
        );
    }

    #[test]
    fn a_value_outside_the_contract_is_refused() {
        for (place, value) in [
            ("/schemaVersion", json!(2)),
            ("/records/1/name", json!("two\nlines")),
            ("/records/1/findings/0/id", json!("")),
            ("/records/1/findings/0/reason", json!("x".repeat(513))),
        ] {
            let mut answer = fixture();
            *answer.pointer_mut(place).unwrap() = value;
            assert!(read(answer).is_err(), "{place}");
        }
    }

    fn offer(value: Value) -> Option<Offer> {
        let all = Capability::ALL.iter().map(|has| has.as_str().into());
        let subyard = Subyard::new("0.44.0", CONTRACT_REVISION, all.collect());
        let readiness = read(value).unwrap();
        let record = readiness
            .records
            .iter()
            .find(|record| !record.findings.is_empty());
        let record = record.unwrap();
        record.offer(&record.findings[0], &subyard, "default")
    }
    fn repair(command: &str, arguments: &[&str]) -> Value {
        let mut value = fixture();
        value["records"][1]["findings"][0]["repair"] =
            json!({"command": command, "arguments": arguments, "yard": "default"});
        value
    }

    #[test]
    fn a_finding_has_a_repair_of_its_own_app() {
        for (verb, button) in [
            ("run", "Run Demo"),
            ("up", "Set up and start Demo"),
            ("restart", "Restart Demo"),
            ("sync", "Synchronize Demo"),
        ] {
            let offer = offer(repair("demo", &[verb])).unwrap();
            assert_eq!(offer.action().button(), button);
            assert_eq!(offer.request().command(), "demo");
            assert_eq!(offer.request().arguments(), [verb]);
            assert_eq!(offer.request().yard(), Some("default"));
        }
        assert!(offer(repair("init", &[])).is_some());
        assert_eq!(offer(repair("other", &["up"])), None);
    }

    #[test]
    fn a_verb_without_words_of_veranda_has_no_button() {
        for verb in ["wipe", "down", "remove"] {
            assert_eq!(offer(repair("demo", &[verb])), None, "{verb}");
        }
        // The name of an app cannot turn another command into one of the app.
        let mut keys = repair("keys", &["sync"]);
        keys["records"][1]["name"] = json!("keys");
        assert_eq!(offer(keys), None);
    }

    #[test]
    fn a_finding_repairs_only_the_yard_that_was_asked_and_a_known_kind() {
        let elsewhere = |yard: Value| {
            let mut value = repair("demo", &["up"]);
            value["records"][1]["findings"][0]["repair"]["yard"] = yard;
            value
        };
        assert!(offer(elsewhere(json!("default"))).is_some());
        assert_eq!(offer(elsewhere(json!("other"))), None);
        let mut whole = repair("update", &[]);
        assert_eq!(offer(whole.clone()), None);
        let finding = &mut whole["records"][1]["findings"][0]["repair"];
        finding.as_object_mut().unwrap().remove("yard");
        assert_eq!(offer(whole), None);
        assert_eq!(offer(repair("config", &["sync", "push"])), None);

        let mut kind = repair("demo", &["up"]);
        kind["records"][1]["kind"] = json!("later");
        assert_eq!(offer(kind.clone()), None);
        kind["records"][1]["findings"][0]["repair"] =
            json!({"command": "init", "arguments": [], "yard": "default"});
        assert_eq!(offer(kind), None);
    }

    #[test]
    fn an_array_is_no_record_and_an_unreadable_repair_is_none() {
        for (pointer, array) in [
            ("/records/1", json!(["resource", null, "demo", "drift", []])),
            ("/records/1/findings/0", json!(["core-stopped", "r", null])),
        ] {
            let mut value = fixture();
            *value.pointer_mut(pointer).unwrap() = array;
            assert!(read(value).is_err(), "{pointer}");
        }
        let mut odd = fixture();
        odd["records"][1]["findings"][0]["repair"] = json!("later");
        assert_eq!(offer(odd), None);
        // The security check repairs nothing of an app.
        let mut security = repair("demo", &["up"]);
        security["records"][1]["kind"] = json!("security");
        assert_eq!(offer(security), None);
    }
}
