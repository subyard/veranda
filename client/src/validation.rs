//! `settings.validate`: whether the settings of each local yard load.
use crate::client::text;
use crate::functions::Function;
use crate::local_fleet::NativeError;
use crate::protocol::MAX_ARRAY_ITEMS;
use crate::transport::{self, RpcClient};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    schema_version: u32,
    yards: Vec<YardValidation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YardValidation {
    pub yard: String,
    pub valid: bool,
    /// Some causes have no typed refusal.
    pub incomplete: bool,
    pub refusals: Vec<SettingRefusal>,
}

/// The yards that keep the inventory of a host from being read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unloaded(pub Vec<YardValidation>);

/// `next` of the contract is left out: it can hold a command, which is no answer for the user.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SettingRefusal {
    pub code: String,
    pub text: String,
    /// The settings that it is about.
    #[serde(default)]
    pub names: Vec<String>,
}

impl Validation {
    /// The yards whose settings do not load.
    fn refused(self) -> Result<Vec<YardValidation>, NativeError> {
        let valid = self.schema_version == 1
            && self.yards.len() <= MAX_ARRAY_ITEMS
            && self.yards.iter().all(|yard| {
                !yard.yard.is_empty()
                    && text(&yard.yard, 255)
                    && yard.refusals.len() <= MAX_ARRAY_ITEMS
                    && yard.refusals.iter().all(|refusal| {
                        !refusal.code.is_empty()
                            && text(&refusal.code, 128)
                            && !refusal.text.is_empty()
                            && text(&refusal.text, 512)
                            && refusal.names.len() <= 16
                            && refusal.names.iter().all(|name| text(name, 128))
                    })
            });
        if valid {
            Ok(self.yards.into_iter().filter(|yard| !yard.valid).collect())
        } else {
            Err(transport::invalid())
        }
    }
}

/// The settings of one yard that do not load make the inventory of the whole host fail. The
/// error then names these yards, if the host can tell them.
pub(crate) fn name_yards(rpc: &RpcClient, mut error: NativeError) -> NativeError {
    // A host whose own settings do not load offers no inventory at all.
    let codes = [
        "owner_inventory_failed",
        "owner_configuration_invalid",
        "capability_missing",
    ];
    let asks =
        codes.contains(&&*error.code) && rpc.subyard.offers(Function::SettingsReview).is_ok();
    if asks {
        let method = "settings.validate";
        // Without this answer the first error still says what is known.
        let yards = rpc
            .call(method, "", json!({}), LIMIT)
            .and_then(|answer| rpc.decode::<Validation>(method, answer))
            .and_then(Validation::refused)
            .unwrap_or_default();
        if !yards.is_empty() {
            error.code = "owner_inventory_failed".into();
            error.message = "Subyard could not list the yards of this host.".into();
            error.unavailable = None;
            error.unloaded = Some(Box::new(Unloaded(yards)));
        }
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn fixture() -> Value {
        let text = include_str!("../../contract/yard-rpc/v1/fixtures/settings-validate.json");
        serde_json::from_str::<Value>(text).unwrap()["result"].clone()
    }
    fn read(value: Value) -> Result<Vec<YardValidation>, NativeError> {
        serde_json::from_value::<Validation>(value)
            .map_err(|_| transport::invalid())
            .and_then(Validation::refused)
    }

    #[test]
    fn a_yard_that_does_not_load_names_its_settings() {
        let yards = read(fixture()).unwrap();
        let names: Vec<_> = yards.iter().map(|yard| &*yard.yard).collect();
        assert_eq!(names, ["lab", "research", "work"]);
        assert!(yards[0].incomplete && yards[0].refusals.is_empty());
        assert_eq!(yards[2].refusals[0].names, ["SSH_PORT"]);
    }

    #[test]
    fn a_value_outside_the_contract_is_refused() {
        for (place, value) in [
            ("/schemaVersion", json!(2)),
            ("/yards/0/yard", json!("")),
            ("/yards/3/refusals/0/text", json!("two\nlines")),
        ] {
            let mut answer = fixture();
            *answer.pointer_mut(place).unwrap() = value;
            assert!(read(answer).is_err(), "{place}");
        }
    }
}
