//! Which Subyard engines this Veranda admits: by API, not by release.
//! `compatibility.json` records the same rule; feature capabilities then
//! enable functions of an admitted engine.
use crate::local_fleet::NativeError;
use crate::vocabulary::{Capability, PROTOCOL_VERSION};

/// The oldest admitted Yard RPC contract revision; there is no upper bound.
pub const CONTRACT_MINIMUM: u32 = 3;
const REQUIRED: &str = Capability::OwnerInventoryV1.as_str();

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
) -> Result<(), NativeError> {
    // The advice follows the spoken version alone, so an incoherent range,
    // which the transport refuses first, cannot make it contradictory.
    let protocol_newer = protocol.version > PROTOCOL_VERSION;
    let protocol_older = protocol.version < PROTOCOL_VERSION;
    let protocol_refused = protocol_newer || protocol_older || !protocol.coherent();
    let below = revision.is_none_or(|revision| revision < CONTRACT_MINIMUM);
    let capable = capabilities.iter().any(|capability| capability == REQUIRED);
    if !protocol_refused && !below && capable {
        return Ok(());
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
    if !capable {
        text.push(format!("Subyard {engine} does not support {REQUIRED}."));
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
    Err(NativeError::new(code, text.join(" ")))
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
        let caps = vec![REQUIRED.into()];
        for revision in [None, Some(0), Some(2)] {
            let error = admit("test", "0.34.0", rpc, &caps, revision).unwrap_err();
            assert_eq!(error.code, "incompatible_engine");
            assert!(error.message.contains("requires revision 3 or newer"));
        }
        for revision in [3, 4, u32::MAX] {
            assert!(admit("test", "dev", rpc, &caps, Some(revision)).is_ok());
        }
        assert_eq!(
            admit("test", "dev", rpc, &[], Some(3)).unwrap_err().code,
            "capability_missing"
        );
        assert!(admit(
            "test",
            "dev",
            Protocol {
                version: 2,
                min: 1,
                max: 2
            },
            &caps,
            Some(3)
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
        for (protocol, revision, capable, code, message) in [
            (rpc, None, true, "incompatible_engine", "Subyard test does not report a contract revision; Veranda test requires revision 3 or newer. Update Subyard on the owner."),
            (rpc, Some(2), true, "incompatible_engine", "Subyard test reports contract revision 2; Veranda test requires revision 3 or newer. Update Subyard on the owner."),
            (rpc, None, false, "incompatible_engine", "Subyard test does not report a contract revision; Veranda test requires revision 3 or newer. Subyard test does not support owner-inventory-v1. Update Subyard on the owner."),
            (Protocol { version: 0, min: 0, max: 0 }, Some(3), true, "incompatible_engine", "Subyard test speaks Yard RPC 0; Veranda test speaks Yard RPC 1. Update Subyard on the owner."),
            (Protocol { version: 2, min: 1, max: 2 }, Some(3), true, "incompatible_engine", "Subyard test speaks Yard RPC 2; Veranda test speaks Yard RPC 1. Update Veranda."),
            (Protocol { version: 1, min: 2, max: 1 }, Some(3), true, "incompatible_engine", "Subyard test speaks Yard RPC 1; Veranda test speaks Yard RPC 1. Install a supported Subyard release on the owner."),
            (Protocol { version: 0, min: 0, max: 0 }, Some(2), false, "incompatible_engine", "Subyard test speaks Yard RPC 0; Veranda test speaks Yard RPC 1. Subyard test reports contract revision 2; Veranda test requires revision 3 or newer. Subyard test does not support owner-inventory-v1. Update Subyard on the owner."),
            (rpc, Some(3), false, "capability_missing", "Subyard test does not support owner-inventory-v1. Install a supported Subyard release on the owner."),
        ] {
            let caps = if capable { vec![REQUIRED.into()] } else { vec![] };
            let error = admit("test", "test", protocol, &caps, revision).unwrap_err();
            assert_eq!((error.code.as_str(), error.message.as_str()), (code, message));
        }
    }
}
