//! The typed way out that an owner offers with a refusal or a finding: a request for
//! `operation.plan`. It grants nothing. Veranda makes a button only of a request that it knows,
//! for the host that sent it; the plan is then reviewed and confirmed like any other.
use crate::actions::{Action, Origin, Request};
use crate::functions::{Function, Subyard};
use crate::local_fleet::{safe_name, LocalOwnerHost};
use crate::protocol::Object;
use crate::words::hidden;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

const MAX_ARGUMENTS: usize = 16;
const MAX_TEXT: usize = 128;

/// A repair within the bounds of the contract, not yet one that Veranda knows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
// A member that Veranda does not know could change what the request does.
#[serde(deny_unknown_fields)]
pub struct Repair {
    pub(crate) command: String,
    pub(crate) arguments: Vec<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) yard: Option<String>,
}
/// Only an absent yard means the whole host; `null` is none.
fn present<'de, D: Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    String::deserialize(value).map(Some)
}

/// What a button does: pass `request` to `Client::plan` with the connection that sent the repair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    action: Action,
    request: Request,
}
impl Offer {
    /// What Veranda itself offers for the whole host, if its Subyard can plan it.
    pub fn of_host(action: Action, subyard: &Subyard) -> Option<Self> {
        action.offered(subyard).ok()?;
        let request = action.request_in(None);
        Some(Self { action, request })
    }
    pub fn action(&self) -> &Action {
        &self.action
    }
    pub fn request(&self) -> &Request {
        &self.request
    }
}

impl Repair {
    /// `None` for anything else; the refusal or finding is then shown without a button.
    pub(crate) fn decode(value: &Value) -> Option<Self> {
        let Object(repair) = Object::<Self>::deserialize(value).ok()?;
        let bounded = |text: &String| {
            text.len() <= MAX_TEXT && !text.chars().any(|c| c.is_control() || hidden(c))
        };
        (safe_name(&repair.command)
            && repair.arguments.len() <= MAX_ARGUMENTS
            && repair.arguments.iter().all(bounded)
            && repair.yard.as_deref().is_none_or(safe_name))
        .then_some(repair)
    }

    /// The button for a refusal. `subyard` and `host` are those of the connection that sent it.
    pub(crate) fn offer(&self, subyard: &Subyard, host: &LocalOwnerHost) -> Option<Offer> {
        if let Some(yard) = &self.yard {
            host.yard(yard)?;
        }
        self.known(subyard, Origin::Refusal)
    }
    /// The button for a finding about `yard`, which repairs no other yard and not the host.
    pub(crate) fn offer_for(&self, subyard: &Subyard, yard: &str, origin: Origin) -> Option<Offer> {
        if self.yard.as_deref() != Some(yard) {
            return None;
        }
        self.known(subyard, origin)
    }
    fn known(&self, subyard: &Subyard, origin: Origin) -> Option<Offer> {
        let yard = self.yard.as_deref();
        let action = Action::of_repair(&self.command, &self.arguments, yard, origin)?;
        // Without it the repair can be one that a relay passed on from another host.
        subyard.offers(Function::YardChecks).ok()?;
        action.offered(subyard).ok()?;
        // The owner says whose session plans it, also for a change of the whole host.
        let request = action.request_in(yard);
        Some(Offer { action, request })
    }
}

#[cfg(test)]
#[path = "repair_tests.rs"]
pub(crate) mod tests;
