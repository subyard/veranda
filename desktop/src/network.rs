//! What the yards of a host may reach.
use crate::checks::CheckState;
use crate::wording::{list, said};
use veranda_lib::network::Network;
use veranda_lib::protocol::NetworkConvergence;

/// Whether there is something to say about the network of a host. `network` is the last answer.
pub fn shown(yards: usize, network: Option<&Network>) -> bool {
    yards > 1
        || network.is_some_and(|network| {
            network.convergence != NetworkConvergence::Converged
                || !network.links.is_empty()
                || !network.ports.is_empty()
                || !network.services.is_empty()
        })
}

/// Why the network is not known to be as it is set; `None` if it is.
pub fn fault(network: &Network) -> Option<(CheckState, &'static str, Option<String>)> {
    let unread = || {
        let mut names: Vec<_> = network
            .unread
            .iter()
            .map(|yard| yard.yard.as_str())
            .collect();
        names.dedup();
        (!names.is_empty()).then(|| format!("{} could not be read", list(&names)))
    };
    match &network.convergence {
        NetworkConvergence::Converged => None,
        NetworkConvergence::Drifted => {
            let mut detail = network
                .diagnostic
                .as_deref()
                .filter(|text| !text.is_empty())
                .map_or_else(
                    || "Something else changed it, or a change is not applied yet".into(),
                    said,
                );
            if let Some(unread) = unread() {
                detail.push('\n');
                detail.push_str(&unread);
            }
            Some((
                CheckState::Attention,
                "is not as it is set for the yards of this host",
                Some(detail),
            ))
        }
        _ => Some((CheckState::Unknown, "could not be compared", unread())),
    }
}

/// How the yards are kept apart: the word at the end of the row, and what it means.
pub fn separation(network: &Network) -> (&'static str, &'static str) {
    match (network.isolation.desired, network.isolation.applied) {
        (true, true) => (
            "On",
            "Each yard reaches the internet, the yards it is linked with and the services that its environments need.",
        ),
        (false, false) => (
            "Off",
            "The yards of this host reach each other. The exceptions below count only when this is on.",
        ),
        (true, false) => ("Not applied", "It is turned on, but the yards still reach each other."),
        (false, true) => ("Not applied", "It is turned off, but the yards are still kept apart."),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Way {
    pub title: String,
    pub detail: String,
}

/// The titles of the lists of `ways`.
pub const LISTS: [&str; 2] = ["Links between yards", "Reached outside of the yards"];

/// Yards that reach each other, one port of another yard, and ports outside of the yards. An
/// exception that an environment brings follows that environment.
pub fn ways(network: &Network) -> [Vec<Way>; 2] {
    let brought = |profile: &Option<String>| match profile {
        Some(name) => format!(" · comes with the environment {name}"),
        None => String::new(),
    };
    let protocol = |name: &str| name.to_uppercase();
    let links = network.links.iter().map(|link| Way {
        title: format!("{} ⇄ {}", link.a, link.b),
        detail: "both directions, all ports".into(),
    });
    let ports = network.ports.iter().map(|port| Way {
        title: format!("{} → {}", port.from, port.to),
        detail: format!(
            "{} port {} only{}",
            protocol(&port.protocol),
            port.port,
            brought(&port.profile)
        ),
    });
    let services = network.services.iter().map(|service| Way {
        title: match &*service.destination {
            "gateway" => format!("{} → this host", service.from),
            "lan" => format!("{} → the network around this host", service.from),
            _ => format!("{} → another place", service.from),
        },
        detail: format!(
            "{} port {} only{}",
            protocol(&service.protocol),
            service.port,
            brought(&service.profile)
        ),
    });
    [links.chain(ports).collect(), services.collect()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn network(change: impl FnOnce(&mut Value)) -> Network {
        let text = include_str!("../../contract/yard-rpc/v1/fixtures/network-status.json");
        let mut answer = serde_json::from_str::<Value>(text).unwrap()["result"].clone();
        change(&mut answer);
        serde_json::from_value(answer).unwrap()
    }

    #[test]
    fn a_way_says_its_direction_its_port_and_what_brought_it() {
        let [links, services] = ways(&network(|_| {}));
        let said = |ways: &[Way]| -> Vec<String> {
            let lines = ways
                .iter()
                .map(|way| format!("{}: {}", way.title, way.detail));
            lines.collect()
        };
        assert_eq!(
            said(&links),
            [
                "alpha ⇄ default: both directions, all ports",
                "alpha → pool: TCP port 22 only · comes with the environment demo",
                "default → alpha: UDP port 53 only",
            ]
        );
        assert_eq!(
            said(&services),
            [
                "alpha → this host: TCP port 5432 only · comes with the environment demo",
                "alpha → the network around this host: TCP port 443 only · comes with the environment demo",
            ]
        );
    }

    #[test]
    fn a_host_with_one_yard_and_nothing_to_say_has_no_network_page() {
        let quiet = |answer: &mut Value| {
            answer["convergence"] = json!("converged");
            for list in ["links", "ports", "services", "unread"] {
                answer[list] = json!([]);
            }
        };
        assert!(!shown(1, None) && shown(2, None));
        assert!(!shown(1, Some(&network(quiet))));
        assert!(shown(1, Some(&network(|_| {}))));
        assert!(shown(
            1,
            Some(&network(|answer| {
                quiet(answer);
                answer["convergence"] = json!("drifted");
            }))
        ));
    }

    #[test]
    fn a_missing_project_explains_why_its_network_address_stays_reserved() {
        let diagnostic = "yard c is missing its Incus project subyard-c; its network address 10.80.0.12 stays reserved until yard -Y c teardown removes it";
        let found = network(|answer| {
            answer["convergence"] = json!("drifted");
            answer["diagnostic"] = json!(diagnostic);
            answer["unread"] = json!([]);
        });
        let (state, _, detail) = fault(&found).unwrap();
        assert_eq!(state, CheckState::Attention);
        assert_eq!(detail, Some(format!("Subyard says: “{diagnostic}”")));
    }

    #[test]
    fn drifted_network_also_names_the_unread_yards() {
        let diagnostic = "the network settings of yard alpha are not converged; repair the yards that could not be checked, then run yard network reconcile";
        let found = network(|answer| {
            answer["convergence"] = json!("drifted");
            answer["diagnostic"] = json!(diagnostic);
            answer["unread"] = json!([
                {"yard": "beta", "reason": "unread"},
                {"yard": "gamma", "reason": "unread"}
            ]);
        });
        let (state, _, detail) = fault(&found).unwrap();
        assert_eq!(state, CheckState::Attention);
        assert_eq!(
            detail,
            Some(format!(
                "Subyard says: “{diagnostic}”\nbeta and gamma could not be read"
            ))
        );
    }

    #[test]
    fn a_reason_of_the_host_is_not_shown_and_a_part_that_is_not_applied_is_named() {
        let found = network(|_| {});
        let (state, _, detail) = fault(&found).unwrap();
        assert_eq!(state, CheckState::Unknown);
        assert_eq!(detail.as_deref(), Some("beta could not be read"));
        let half = network(|answer| answer["isolation"]["applied"] = json!(false));
        assert_eq!(separation(&half).0, "Not applied");
    }
}
