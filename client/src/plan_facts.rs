//! What a plan says about itself beyond its steps. Both parts are optional in the contract, and
//! their words are open: what this client does not know is no promise.
use crate::protocol::{PlanRecovery, RootAuthorization, RootUse};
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
    pub authorization: Option<RootAuthorization>,
}

/// How the host rates the plan.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlanAssessment {
    pub effect: String,
    pub recovery: PlanRecovery,
    #[serde(default)]
    pub impacts: Option<Vec<String>>,
}

impl PlanAssessment {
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
