//! `resource.list`: the services that the profiles of a host can run in a yard. Some of them are
//! opened by an app on the user's computer.
use crate::local_fleet::NativeError;
use crate::protocol::{AppKind, AppRoute, ResourceState, UnsupportedCode, MAX_ARRAY_ITEMS};
use crate::transport;
use serde::Deserialize;

const MAX_REASONS: usize = 8;
const MAX_VERBS: usize = 64;
/// RPC string limits count characters.
pub(crate) fn text(value: &str, limit: usize) -> bool {
    value.chars().count() <= limit && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resources {
    schema_version: u32,
    yard_name: String,
    pub running: bool,
    pub resources: Vec<Resource>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resource {
    pub profile: String,
    pub name: String,
    /// The command of a plan; the verb is its only argument.
    pub command: String,
    pub title: String,
    pub selected: bool,
    /// Why it cannot run in this yard; empty if it can.
    #[serde(default)]
    pub unsupported: Vec<Unsupported>,
    /// Only a selected one that can run here has a state.
    pub state: Option<ResourceState>,
    pub bring_up: String,
    pub shutdown: String,
    plannable: Vec<String>,
    pub client: Option<AppClient>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Unsupported {
    pub code: UnsupportedCode,
    pub text: String,
}

/// How an app on another computer connects.
#[derive(Clone, Debug, Deserialize)]
pub struct AppClient {
    pub kind: AppKind,
    /// The name that the host suggests for this yard in the app.
    pub name: Option<String>,
    pub endpoint: Option<Endpoint>,
    /// Issues the link of a `pairing-link` app, over a protected stream only.
    pub verb: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub route: AppRoute,
}

impl Resource {
    /// Whether the host accepts a plan of this verb.
    pub fn plans(&self, verb: &str) -> bool {
        self.plannable.iter().any(|known| known == verb)
    }
    fn valid(&self) -> bool {
        let word = |value: &str| !value.is_empty() && text(value, 128);
        word(&self.profile)
            && word(&self.name)
            && transport::identity(&self.command)
            && !crate::actions::COMMANDS.contains(&self.command.as_str())
            && self.bring_up != self.shutdown
            && text(&self.title, 512)
            && self.unsupported.len() <= MAX_REASONS
            && self
                .unsupported
                .iter()
                .all(|reason| word(reason.code.as_str()) && text(&reason.text, 512))
            && self.state.as_ref().is_none_or(|state| word(state.as_str()))
            && word(&self.bring_up)
            && word(&self.shutdown)
            && self.plannable.len() <= MAX_VERBS
            && self.plannable.iter().all(|verb| word(verb))
            && self.client.as_ref().is_none_or(AppClient::valid)
    }
}

impl AppClient {
    fn valid(&self) -> bool {
        let word = |value: &str, limit| !value.is_empty() && text(value, limit);
        word(self.kind.as_str(), 128)
            && self.name.as_ref().is_none_or(|name| word(name, 64))
            && self.verb.as_ref().is_none_or(|verb| word(verb, 128))
            && self.endpoint.as_ref().is_none_or(|endpoint| {
                word(&endpoint.host, 255) && endpoint.port > 0 && word(endpoint.route.as_str(), 128)
            })
    }
}

impl Resources {
    pub(crate) fn accept(self, yard: &str) -> Result<Self, NativeError> {
        let valid = self.schema_version == 1
            && self.yard_name == yard
            && self.resources.len() <= MAX_ARRAY_ITEMS
            && self.resources.iter().all(Resource::valid);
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
        let text = include_str!("../../contract/yard-rpc/v1/fixtures/resource-list.json");
        serde_json::from_str::<Value>(text).unwrap()["result"].clone()
    }
    fn read(value: Value) -> Result<Resources, NativeError> {
        serde_json::from_value::<Resources>(value)
            .map_err(|_| transport::invalid())
            .and_then(|list| list.accept("default"))
    }

    #[test]
    fn a_resource_keeps_its_state_verbs_and_way_to_connect() {
        let list = read(fixture()).unwrap();
        let [machine, link, network] = &list.resources[..] else {
            panic!("three resources");
        };
        assert!(list.running && machine.selected && !network.selected);
        assert_eq!(machine.state, Some(ResourceState::Up));
        assert!(machine.plans("sync") && !link.plans("sync"));
        let client = machine.client.as_ref().unwrap();
        assert_eq!(client.kind, AppKind::SshMachine);
        assert_eq!(client.name.as_deref(), Some("owner-host-default"));
        let endpoint = link.client.as_ref().unwrap().endpoint.as_ref().unwrap();
        assert_eq!(
            (&endpoint.route, endpoint.port),
            (&AppRoute::Tailscale, 6768)
        );
        assert_eq!(network.state, None);
        assert_eq!(
            network.unsupported[0].code,
            UnsupportedCode::DedicatedRoleRequired
        );
        assert!(network.client.is_none());
    }

    #[test]
    fn unknown_words_stay_unknown_and_unknown_members_are_ignored() {
        let mut later = fixture();
        later["resources"][0]["state"] = json!("later");
        later["resources"][0]["client"]["kind"] = json!("later");
        later["resources"][0]["client"]["added"] = json!({});
        later["resources"][1]["client"]["endpoint"]["route"] = json!("later");
        later["resources"][2]["unsupported"][0]["code"] = json!("later");
        let list = read(later).unwrap();
        let unknown = || "later".to_owned();
        assert_eq!(
            list.resources[0].state,
            Some(ResourceState::Unknown(unknown()))
        );
        let client = |at: usize| list.resources[at].client.as_ref().unwrap();
        assert_eq!(client(0).kind, AppKind::Unknown(unknown()));
        assert_eq!(
            client(1).endpoint.as_ref().unwrap().route,
            AppRoute::Unknown(unknown())
        );
        assert_eq!(
            list.resources[2].unsupported[0].code,
            UnsupportedCode::Unknown(unknown())
        );
    }

    #[test]
    fn an_app_that_is_off_has_no_state_and_no_address() {
        let mut off = fixture();
        let link = off["resources"][1].as_object_mut().unwrap();
        link.remove("state");
        link.insert("selected".into(), json!(false));
        link.insert(
            "client".into(),
            json!({"kind": "pairing-link", "verb": "pair"}),
        );
        let list = read(off).unwrap();
        assert_eq!(list.resources[1].state, None);
        assert!(list.resources[1]
            .client
            .as_ref()
            .unwrap()
            .endpoint
            .is_none());
    }

    #[test]
    fn a_limit_counts_characters() {
        let mut long = fixture();
        long["resources"][0]["title"] = json!("é".repeat(512));
        assert!(read(long.clone()).is_ok());
        long["resources"][0]["title"] = json!("é".repeat(513));
        assert!(read(long).is_err());
    }

    #[test]
    fn a_value_outside_the_contract_is_refused() {
        for (place, value) in [
            ("/schemaVersion", json!(2)),
            ("/yardName", json!("another")),
            ("/yardName", json!(null)),
            ("/resources/0/profile", json!("")),
            ("/resources/0/command", json!("two words")),
            ("/resources/0/title", json!("x".repeat(513))),
            ("/resources/0/state", json!("two\nlines")),
            ("/resources/0/plannable", json!(vec!["up"; MAX_VERBS + 1])),
            ("/resources/0/client/name", json!("x".repeat(65))),
            ("/resources/1/client/endpoint/port", json!(0)),
            ("/resources/1/client/endpoint/port", json!(65536)),
            ("/resources/1/client/endpoint/host", json!("a\u{7}b")),
            ("/resources/2/unsupported/0/text", json!("x".repeat(513))),
        ] {
            let mut answer = fixture();
            *answer.pointer_mut(place).unwrap() = value;
            assert!(read(answer).is_err(), "{place}");
        }
        let mut many = fixture();
        let one = many["resources"][0].clone();
        many["resources"] = json!(vec![one; MAX_ARRAY_ITEMS + 1]);
        assert!(read(many).is_err());
    }
}
