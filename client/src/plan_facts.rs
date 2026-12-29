//! What a plan says about itself beyond its steps. Both parts are optional in the contract, and
//! their words are open: what this client does not know is no promise.
use crate::client::{required, text};
use crate::protocol::{NoAuthorization, PlanRecovery, RootAuthorization, RootUse, MAX_ARRAY_ITEMS};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

/// A part in a form that this client does not know is a part that says nothing. It never makes a
/// plan unusable.
pub(crate) fn if_understood<'de, D, T>(source: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Ok(serde_json::from_value(serde_json::Value::deserialize(source)?).ok())
}

/// Whether the plan uses root on its host, and how the host lets it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Privilege {
    pub root: RootUse,
    /// How the session that made the plan would get the rights.
    pub authorization: Option<RootAuthorization>,
    /// Why it cannot get them.
    #[serde(default)]
    pub reason: Option<NoAuthorization>,
    /// The steps that may use the rights. The plan need not have a step for each ID.
    #[serde(default)]
    pub steps: Vec<String>,
}
impl Privilege {
    pub(crate) fn valid(&self) -> bool {
        self.steps.len() <= MAX_ARRAY_ITEMS
            && self
                .steps
                .iter()
                .map(String::as_str)
                .chain([self.root.as_str()])
                .chain(self.authorization.as_ref().map(RootAuthorization::as_str))
                .chain(self.reason.as_ref().map(NoAuthorization::as_str))
                .all(|value| required(value, 128))
    }
}

/// How the host rates the plan.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlanAssessment {
    pub effect: String,
    pub recovery: PlanRecovery,
    /// Whether the plan changes anything.
    pub changed: bool,
    #[serde(default)]
    pub impacts: Option<Vec<String>>,
    #[serde(default)]
    pub consequences: Option<Vec<String>>,
}

/// What the host asks before the plan runs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ConfirmationRequest {
    pub summary: String,
    #[serde(default)]
    pub consequences: Option<Vec<String>>,
    /// The answer that the host suggests: `yes` or `no`.
    pub default: String,
}

const MAX_TEXT: usize = 8192;
fn sentences(values: Option<&Vec<String>>) -> bool {
    values.is_none_or(|values| {
        values.len() <= MAX_ARRAY_ITEMS && values.iter().all(|value| text(value, MAX_TEXT))
    })
}

impl ConfirmationRequest {
    pub(crate) fn valid(&self) -> bool {
        text(&self.summary, MAX_TEXT)
            && text(&self.default, MAX_TEXT)
            && sentences(self.consequences.as_ref())
    }
}

impl PlanAssessment {
    /// The classes are shown, so they follow the rule for the texts of a step.
    pub(crate) fn valid(&self) -> bool {
        required(&self.effect, MAX_TEXT)
            && required(self.recovery.as_str(), MAX_TEXT)
            && self.impacts.as_ref().is_none_or(|impacts| {
                impacts.len() <= MAX_ARRAY_ITEMS
                    && impacts.iter().all(|impact| required(impact, MAX_TEXT))
            })
            && sentences(self.consequences.as_ref())
    }
    /// Every class in one line, for the details of a plan.
    pub fn classes(&self) -> String {
        let impacts = self.impacts.iter().flatten().map(String::as_str);
        [&*self.effect, self.recovery.as_str()]
            .into_iter()
            .chain(impacts)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn known_words_are_facts_and_later_ones_stay_unknown() {
        let plan: serde_json::Value = serde_json::from_str(include_str!(
            "../../contract/yard-rpc/v1/fixtures/operation-exact.json"
        ))
        .unwrap();
        let privilege = plan["result"]["plan"]["privilege"].clone();
        let privilege: Privilege = serde_json::from_value(privilege).unwrap();
        assert_eq!(
            (privilege.root, privilege.authorization),
            (RootUse::None, None)
        );
        let privilege: Privilege =
            serde_json::from_value(json!({"root":"required","authorization":"later","steps":[]}))
                .unwrap();
        assert_eq!(
            privilege.authorization,
            Some(RootAuthorization::Unknown("later".into()))
        );
        let assessment: PlanAssessment = serde_json::from_value(json!({
            "action": "stop", "effect": "mutation", "changed": true,
            "recovery": "reversible", "impacts": ["yard-runtime"]
        }))
        .unwrap();
        assert_eq!(assessment.recovery, PlanRecovery::Reversible);
        assert_eq!(assessment.classes(), "mutation, reversible, yard-runtime");
    }
}
