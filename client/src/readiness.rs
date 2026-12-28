//! `yard.readiness`: what the last check of a yard found, one record for each thing checked.
use crate::client::text;
use crate::local_fleet::NativeError;
use crate::protocol::{ReadinessFreshness, RecordKind, RecordState};
use crate::transport;
use serde::Deserialize;

const MAX_RECORDS: usize = 256;
const MAX_FINDINGS: usize = 16;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    schema_version: u32,
    pub running: bool,
    pub freshness: ReadinessFreshness,
    pub observed_at: Option<String>,
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Record {
    pub kind: RecordKind,
    pub profile: Option<String>,
    pub name: Option<String>,
    pub state: RecordState,
    pub findings: Vec<Finding>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Finding {
    /// Stable: Veranda has its own text for the ones it knows.
    pub id: String,
    /// Unverified text from inside the yard. It is for details only, never the answer.
    pub reason: String,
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
    use serde_json::{json, Value};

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
}
