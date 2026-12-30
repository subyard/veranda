//! `access.list`: the computers whose key a yard accepts because its host let them in.
use crate::local_fleet::NativeError;
use crate::protocol::{AccessStatus, MAX_ARRAY_ITEMS};
use crate::resources::text;
use crate::transport;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    schema_version: u32,
    yard: String,
    /// The addresses that the yard accepts the keys from, with commas between them.
    source: String,
    pub computers: Vec<Computer>,
    /// Keys that the yard accepts for another reason.
    other_keys: u64,
    /// Computers beyond the bound of the list.
    omitted: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Computer {
    pub fingerprint: String,
    #[serde(rename = "type")]
    pub key_type: String,
    /// Unverified text: the yard can change it.
    pub label: String,
    pub source: Option<String>,
    pub status: AccessStatus,
}

/// `SHA256:` and 32 bytes in base64 without padding.
fn fingerprint(value: &str) -> bool {
    value.strip_prefix("SHA256:").is_some_and(|digest| {
        digest.len() == 43
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"+/".contains(&byte))
    })
}

impl Access {
    /// Whether the list names every key that the yard accepts.
    pub fn complete(&self) -> bool {
        self.other_keys == 0 && self.omitted.is_none()
    }
    pub(crate) fn accept(self, yard: &str) -> Result<Self, NativeError> {
        let valid = self.schema_version == 1
            && self.yard == yard
            && text(&self.source, 128)
            && self.computers.len() <= MAX_ARRAY_ITEMS
            && self.computers.iter().all(|computer| {
                fingerprint(&computer.fingerprint)
                    && text(&computer.key_type, 128)
                    && text(&computer.label, 256)
                    && computer
                        .source
                        .as_ref()
                        .is_none_or(|source| text(source, 128))
                    && text(computer.status.as_str(), 128)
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
        let text = include_str!("../../contract/yard-rpc/v1/fixtures/access-list.json");
        serde_json::from_str::<Value>(text).unwrap()["result"].clone()
    }
    fn read(value: Value) -> Result<Access, NativeError> {
        serde_json::from_value::<Access>(value)
            .map_err(|_| transport::invalid())
            .and_then(|access| access.accept("default"))
    }

    #[test]
    fn computers_keep_their_status_and_other_keys_make_the_list_incomplete() {
        let access = read(fixture()).unwrap();
        assert_eq!(access.computers[0].label, "work-laptop");
        assert_eq!(access.computers[0].status, AccessStatus::Active);
        assert_eq!(access.computers[1].status, AccessStatus::Stale);
        assert!(!access.complete());
        let mut all = fixture();
        all["otherKeys"] = json!(0);
        assert!(read(all.clone()).unwrap().complete());
        all["omitted"] = json!(1);
        assert!(!read(all).unwrap().complete());
        let mut later = fixture();
        later["computers"][0]["status"] = json!("later");
        assert_eq!(
            read(later).unwrap().computers[0].status,
            AccessStatus::Unknown("later".into())
        );
    }

    #[test]
    fn a_source_can_be_several_addresses() {
        let mut several = fixture();
        several["source"] = json!("192.0.2.1,::1");
        several["computers"][0]["source"] = json!("192.0.2.1,::1");
        let access = read(several).unwrap();
        assert_eq!(access.computers[0].source.as_deref(), Some("192.0.2.1,::1"));
    }

    #[test]
    fn a_value_outside_the_contract_is_refused() {
        for (place, value) in [
            ("/schemaVersion", json!(2)),
            ("/yard", json!("another")),
            ("/yard", json!(null)),
            ("/computers/0/fingerprint", json!("SHA256:short")),
            (
                "/computers/0/fingerprint",
                json!(format!("SHA256:{}", "=".repeat(43))),
            ),
            ("/computers/0/label", json!("two\nlines")),
            ("/computers/0/label", json!("x".repeat(257))),
            ("/otherKeys", json!(-1)),
        ] {
            let mut answer = fixture();
            *answer.pointer_mut(place).unwrap() = value;
            assert!(read(answer).is_err(), "{place}");
        }
    }
}
