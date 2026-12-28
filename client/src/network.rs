//! `network.status`: what the yards of a host may reach, and whether that is applied.
use crate::client::text;
use crate::local_fleet::NativeError;
use crate::protocol::{NetworkConvergence, MAX_ARRAY_ITEMS};
use crate::transport;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    schema_version: u32,
    pub isolation: Isolation,
    pub convergence: NetworkConvergence,
    pub links: Vec<Link>,
    pub ports: Vec<Port>,
    pub services: Vec<Service>,
    pub unread: Vec<Unread>,
    pub diagnostic: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Isolation {
    pub desired: bool,
    pub applied: bool,
}

/// Two yards that reach each other.
#[derive(Clone, Debug, Deserialize)]
pub struct Link {
    pub a: String,
    pub b: String,
}

/// One port of the yard `to` that the yard `from` reaches.
#[derive(Clone, Debug, Deserialize)]
pub struct Port {
    pub from: String,
    pub to: String,
    pub protocol: String,
    pub port: u16,
    pub profile: Option<String>,
}

/// One port outside the yards that the yard `from` reaches.
#[derive(Clone, Debug, Deserialize)]
pub struct Service {
    pub from: String,
    pub protocol: String,
    pub port: u16,
    pub destination: String,
    pub profile: Option<String>,
}

/// A yard that could not be read. The reason is the host's text.
#[derive(Clone, Debug, Deserialize)]
pub struct Unread {
    pub yard: String,
    pub reason: String,
}

impl Network {
    pub(crate) fn accept(self) -> Result<Self, NativeError> {
        let name = |value: &String| !value.is_empty() && text(value, 255);
        let word = |value: &String| !value.is_empty() && text(value, 128);
        let profile = |value: &Option<String>| value.as_ref().is_none_or(name);
        let sizes = [
            self.links.len(),
            self.ports.len(),
            self.services.len(),
            self.unread.len(),
        ];
        let valid = self.schema_version == 1
            && sizes.iter().all(|size| *size <= MAX_ARRAY_ITEMS)
            && self.links.iter().all(|link| name(&link.a) && name(&link.b))
            && self.ports.iter().all(|port| {
                name(&port.from)
                    && name(&port.to)
                    && word(&port.protocol)
                    && port.port > 0
                    && profile(&port.profile)
            })
            && self.services.iter().all(|service| {
                name(&service.from)
                    && word(&service.protocol)
                    && service.port > 0
                    && word(&service.destination)
                    && profile(&service.profile)
            })
            && self
                .unread
                .iter()
                .all(|unread| name(&unread.yard) && unread.reason.len() <= 8192)
            && self
                .diagnostic
                .as_ref()
                .is_none_or(|text| text.len() <= 8192);
        if valid {
            Ok(self)
        } else {
            Err(transport::invalid())
        }
    }
    /// Names of the yards linked with this one.
    pub fn linked<'a>(&'a self, yard: &'a str) -> impl Iterator<Item = &'a str> {
        self.links.iter().filter_map(move |link| {
            if link.a == yard {
                Some(link.b.as_str())
            } else if link.b == yard {
                Some(link.a.as_str())
            } else {
                None
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn fixture() -> Value {
        let text = include_str!("../../contract/yard-rpc/v1/fixtures/network-status.json");
        serde_json::from_str::<Value>(text).unwrap()["result"].clone()
    }
    fn read(value: Value) -> Result<Network, NativeError> {
        serde_json::from_value::<Network>(value)
            .map_err(|_| transport::invalid())
            .and_then(Network::accept)
    }

    #[test]
    fn links_count_in_both_directions() {
        let network = read(fixture()).unwrap();
        assert_eq!(network.convergence, NetworkConvergence::Undetermined);
        assert_eq!(network.linked("default").collect::<Vec<_>>(), ["alpha"]);
        assert_eq!(network.linked("alpha").collect::<Vec<_>>(), ["default"]);
        assert_eq!(network.linked("beta").count(), 0);
        assert_eq!(network.unread[0].yard, "beta");
    }

    #[test]
    fn a_value_outside_the_contract_is_refused() {
        for (place, value) in [
            ("/schemaVersion", json!(2)),
            ("/links/0/a", json!("")),
            ("/ports/0/port", json!(0)),
            ("/ports/0/port", json!(65536)),
            ("/services/0/destination", json!("a\u{7}b")),
        ] {
            let mut answer = fixture();
            *answer.pointer_mut(place).unwrap() = value;
            assert!(read(answer).is_err(), "{place}");
        }
    }
}
