//! Which Subyard engines this Veranda admits: by API, not by release.
//! `compatibility.json` records the same rule; `functions.rs` then decides which
//! functions an admitted engine offers.
use crate::functions::{first_release, Function, Subyard, Unavailable};
use crate::local_fleet::NativeError;
use crate::vocabulary::{CONTRACT_REVISION, PROTOCOL_VERSION};

/// The oldest admitted Yard RPC contract revision; there is no upper bound.
pub const CONTRACT_MINIMUM: u32 = 6;
/// The oldest supported release: the previous one, which the refusal of an older engine names.
/// An earlier release with the minimum revision is admitted all the same.
pub const MINIMUM_RELEASE: &str = "0.42.1";

/// The Yard RPC versions an engine reports in `rpc.negotiate`: the version
/// this connection speaks and the range the engine supports.
#[derive(Clone, Copy, Debug)]
pub struct Protocol {
    pub version: u32,
    pub min: u32,
    pub max: u32,
}

impl Protocol {
    /// A coherent reply has a range that contains its version; anything else
    /// is an invalid response, not an admission decision.
    pub fn coherent(&self) -> bool {
        self.min <= self.version && self.version <= self.max
    }
}

/// Admit by protocol, contract revision and required capabilities.
pub fn admit(
    own: &str,
    engine: &str,
    protocol: Protocol,
    capabilities: &[String],
    revision: Option<u32>,
) -> Result<Subyard, NativeError> {
    // The advice follows the spoken version alone, so an incoherent range,
    // which the transport refuses first, cannot make it contradictory.
    let protocol_newer = protocol.version > PROTOCOL_VERSION;
    let protocol_older = protocol.version < PROTOCOL_VERSION;
    let protocol_refused = protocol_newer || protocol_older || !protocol.coherent();
    let below = revision.is_none_or(|revision| revision < CONTRACT_MINIMUM);
    let subyard = Subyard::new(engine, revision.unwrap_or(0), capabilities.to_vec());
    let inventory = subyard.offers(Function::Inventory);
    if !protocol_refused && !below && inventory.is_ok() {
        return Ok(subyard);
    }
    let mut text = Vec::new();
    if protocol_refused {
        text.push(format!(
            "Subyard {engine} speaks Yard RPC {}; Veranda {own} speaks Yard RPC {PROTOCOL_VERSION}.",
            protocol.version
        ));
    }
    if below {
        let reported = match revision {
            Some(value) => format!("reports contract revision {value}"),
            None => "does not report a contract revision".into(),
        };
        text.push(format!(
            "Subyard {engine} {reported}; Veranda {own} requires revision {CONTRACT_MINIMUM} or newer."
        ));
    }
    if inventory.is_err() {
        let missing = subyard.missing(Function::Inventory);
        let missing: Vec<_> = missing.iter().map(|need| need.as_str()).collect();
        text.push(format!(
            "Subyard {engine} does not support {}.",
            missing.join(", ")
        ));
    }
    if protocol_newer {
        text.push("Update Veranda.".into());
    }
    if protocol_older || below {
        text.push("Update Subyard on the owner.".into());
    } else if !protocol_newer {
        text.push("Install a supported Subyard release on the owner.".into());
    }
    let code = if protocol_refused || below {
        "incompatible_engine"
    } else {
        "capability_missing"
    };
    // The page of the host names the side to update, in the words of every other place.
    let unavailable = if protocol_newer {
        Unavailable::update_veranda()
    } else if below {
        Unavailable::update_subyard(MINIMUM_RELEASE, engine)
    } else if protocol_older {
        Unavailable::update_subyard(first_release(CONTRACT_REVISION), engine)
    } else {
        inventory.err().unwrap_or_else(Unavailable::not_offered)
    };
    Err(NativeError {
        unavailable: Some(unavailable),
        ..NativeError::new(code, text.join(" "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_requires_revision_and_capability_without_a_release_bound() {
        let rpc = Protocol {
            version: 1,
            min: 1,
            max: 1,
        };
        let caps = vec!["owner-inventory-v1".into(), "context".into()];
        for revision in [None, Some(0), Some(5)] {
            let error = admit("test", "0.38.0", rpc, &caps, revision).unwrap_err();
            assert_eq!(error.code, "incompatible_engine");
            assert!(error.message.contains("requires revision 6 or newer"));
        }
        for revision in [6, 7, u32::MAX] {
            assert!(admit("test", "dev", rpc, &caps, Some(revision)).is_ok());
        }
        for (has, lacks) in [
            ("owner-inventory-v1", "context"),
            ("context", "owner-inventory-v1"),
        ] {
            let error = admit("test", "dev", rpc, &[has.into()], Some(6)).unwrap_err();
            assert_eq!(error.code, "capability_missing");
            assert!(error
                .message
                .contains(&format!("does not support {lacks}.")));
        }
        assert!(admit(
            "test",
            "dev",
            Protocol {
                version: 2,
                min: 1,
                max: 2
            },
            &caps,
            Some(6)
        )
        .unwrap_err()
        .message
        .contains("Update Veranda"));
    }
}

#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn exact_refusals_preserve_all_reasons_and_advice() {
        let rpc = Protocol {
            version: 1,
            min: 1,
            max: 1,
        };
        let old = "Needs Subyard 0.42.1 or newer. This server has test.";
        let current = "Needs Subyard 0.43.0 or newer. This server has test.";
        let new = "This server has a newer Subyard that works differently. Update Veranda.";
        let none = "This server does not offer this.";
        for (protocol, revision, capable, code, message, page) in [
            (rpc, None, true, "incompatible_engine", "Subyard test does not report a contract revision; Veranda test requires revision 6 or newer. Update Subyard on the owner.", old),
            (rpc, Some(5), true, "incompatible_engine", "Subyard test reports contract revision 5; Veranda test requires revision 6 or newer. Update Subyard on the owner.", old),
            (rpc, None, false, "incompatible_engine", "Subyard test does not report a contract revision; Veranda test requires revision 6 or newer. Subyard test does not support owner-inventory-v1. Update Subyard on the owner.", old),
            (Protocol { version: 0, min: 0, max: 0 }, Some(6), true, "incompatible_engine", "Subyard test speaks Yard RPC 0; Veranda test speaks Yard RPC 1. Update Subyard on the owner.", current),
            (Protocol { version: 2, min: 1, max: 2 }, Some(6), true, "incompatible_engine", "Subyard test speaks Yard RPC 2; Veranda test speaks Yard RPC 1. Update Veranda.", new),
            (Protocol { version: 1, min: 2, max: 1 }, Some(6), true, "incompatible_engine", "Subyard test speaks Yard RPC 1; Veranda test speaks Yard RPC 1. Install a supported Subyard release on the owner.", none),
            (Protocol { version: 0, min: 0, max: 0 }, Some(5), false, "incompatible_engine", "Subyard test speaks Yard RPC 0; Veranda test speaks Yard RPC 1. Subyard test reports contract revision 5; Veranda test requires revision 6 or newer. Subyard test does not support owner-inventory-v1. Update Subyard on the owner.", old),
            (rpc, Some(6), false, "capability_missing", "Subyard test does not support owner-inventory-v1. Install a supported Subyard release on the owner.", current),
        ] {
            let mut caps = vec!["context".into()];
            if capable { caps.push("owner-inventory-v1".into()); }
            let error = admit("test", "test", protocol, &caps, revision).unwrap_err();
            assert_eq!((error.code.as_str(), error.message.as_str()), (code, message));
            assert_eq!(error.unavailable.unwrap().text, page);
        }
    }
}
