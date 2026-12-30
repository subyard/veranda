//! `integration.status`: which coding tools a yard has turned on.
use crate::local_fleet::NativeError;
use crate::protocol::MAX_ARRAY_ITEMS;
use crate::transport;
use serde::Deserialize;

/// The contract gives no list of all tools and no words for `observed`, so neither is read.
#[derive(Clone, Debug, Deserialize)]
pub struct Integrations {
    yard: String,
    selection: Selection,
}

#[derive(Clone, Debug, Deserialize)]
struct Selection {
    /// `null` is an empty list.
    #[serde(deserialize_with = "Option::deserialize")]
    requested: Option<Vec<String>>,
    #[serde(deserialize_with = "Option::deserialize")]
    effective: Option<Vec<String>>,
    allows_coding_tools: bool,
    suppressed: bool,
}

/// Whether this can name a tool: a name becomes an argument of a plan.
pub fn is_name(name: &str) -> bool {
    transport::identity(name) && !name.starts_with('-')
}

impl Integrations {
    /// The tools that somebody chose.
    pub fn requested(&self) -> &[String] {
        self.selection.requested.as_deref().unwrap_or_default()
    }
    /// The tools that are on, also those that another tool needs.
    pub fn effective(&self) -> &[String] {
        self.selection.effective.as_deref().unwrap_or_default()
    }
    /// Whether this yard runs coding tools at all.
    pub fn allowed(&self) -> bool {
        self.selection.allows_coding_tools && !self.selection.suppressed
    }
    pub(crate) fn accept(self, yard: &str) -> Result<Self, NativeError> {
        let valid = self.yard == yard
            && [self.requested(), self.effective()].iter().all(|names| {
                names.len() <= MAX_ARRAY_ITEMS && names.iter().all(|name| is_name(name))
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

    /// The mirror has no fixture of this answer; the shape is that of its schema.
    fn answer() -> Value {
        json!({
            "yard": "default",
            "selection": {
                "requested": ["lathe"],
                "effective": ["lathe", "plumb"],
                "present": true,
                "provenance": {
                    "Scope": "default", "Role": "shipped defaults", "Path": "/example",
                    "Value": "lathe", "Status": "effective", "Detail": "", "Line": 1
                },
                "dependency_reasons": {"plumb": ["lathe"]},
                "allows_coding_tools": true,
                "suppressed": false
            },
            "observed": "unknown",
            "observed_scope": "yard"
        })
    }
    fn read(value: Value) -> Result<Integrations, NativeError> {
        serde_json::from_value::<Integrations>(value)
            .map_err(|_| transport::invalid())
            .and_then(|tools| tools.accept("default"))
    }

    #[test]
    fn a_tool_that_another_one_needs_is_on_without_being_chosen() {
        let tools = read(answer()).unwrap();
        assert_eq!(tools.requested(), ["lathe"]);
        assert_eq!(tools.effective(), ["lathe", "plumb"]);
        assert!(tools.allowed());
        for (member, value) in [("allows_coding_tools", false), ("suppressed", true)] {
            let mut none = answer();
            none["selection"][member] = json!(value);
            assert!(!read(none).unwrap().allowed(), "{member}");
        }
        let mut empty = answer();
        empty["selection"]["requested"] = json!(null);
        empty["selection"]["effective"] = json!(null);
        assert!(read(empty).unwrap().effective().is_empty());
    }

    #[test]
    fn a_value_outside_the_contract_is_refused() {
        for (place, value) in [
            ("/yard", json!("another")),
            ("/yard", json!(null)),
            ("/selection/requested/0", json!("")),
            ("/selection/requested/0", json!("--yes")),
            ("/selection/effective/0", json!("two words")),
            ("/selection/effective/0", json!("x".repeat(129))),
            (
                "/selection/effective",
                json!(vec!["a"; MAX_ARRAY_ITEMS + 1]),
            ),
            ("/selection/suppressed", json!("no")),
        ] {
            let mut wrong = answer();
            *wrong.pointer_mut(place).unwrap() = value;
            assert!(read(wrong).is_err(), "{place}");
        }
    }
    #[test]
    fn missing_lists_are_not_empty_lists() {
        for name in ["requested", "effective"] {
            let mut value = answer();
            value["selection"].as_object_mut().unwrap().remove(name);
            assert!(read(value).is_err());
        }
    }
}
