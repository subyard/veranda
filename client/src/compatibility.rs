//! Which Subyard engines this Veranda admits: by API, not by release.
//! `compatibility.json` records the same rule; feature capabilities then
//! enable functions of an admitted engine.
use crate::local_fleet::NativeError;
use crate::vocabulary::{Capability, PROTOCOL_VERSION};

/// The oldest engine release admitted: the `.0` release of the previous
/// Subyard minor line. It stands in for a contract revision bound until the
/// engine reports its contract revision. There is no upper bound.
pub const ENGINE_MINIMUM: &str = "0.32.0";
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

/// Admits an engine whose connection speaks this Veranda's Yard RPC version
/// within its protocol range, which advertises the capability every session
/// needs and whose release, when its version is a stable release, is not below
/// [`ENGINE_MINIMUM`]. Newer engines and development, test or other prerelease
/// builds are admitted. Every refusal it determines is reported in one error.
pub fn admit(
    own: &str,
    engine: &str,
    protocol: Protocol,
    capabilities: &[String],
) -> Result<(), NativeError> {
    // The advice follows the spoken version alone, so an incoherent range,
    // which the transport refuses first, cannot make it contradictory.
    let protocol_newer = protocol.version > PROTOCOL_VERSION;
    let protocol_older = protocol.version < PROTOCOL_VERSION;
    let protocol_refused = protocol_newer || protocol_older || !protocol.coherent();
    let minimum = release(ENGINE_MINIMUM).expect("the engine minimum is a release");
    let below = release(engine).is_some_and(|version| version < minimum);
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
        text.push(format!(
            "Subyard {engine} is older than {ENGINE_MINIMUM}, the oldest release Veranda {own} supports."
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

/// A stable `MAJOR.MINOR.PATCH` release, optionally with a `+build` suffix
/// that compares as its release. Numeric parts have no leading zeros. Anything
/// else, including a prerelease such as a `0.1.0-dev` source build and a part
/// that overflows, is not compared.
fn release(version: &str) -> Option<(u64, u64, u64)> {
    let core = match version.split_once('+') {
        Some((core, build))
            if build.split('.').all(|identifier| {
                !identifier.is_empty()
                    && identifier
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            }) =>
        {
            core
        }
        Some(_) => return None,
        None => version,
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let mut numbers = [0u64; 3];
    for (number, part) in numbers.iter_mut().zip(&parts) {
        if part.is_empty()
            || !part.bytes().all(|byte| byte.is_ascii_digit())
            || (part.len() > 1 && part.starts_with('0'))
        {
            return None;
        }
        *number = part.parse().ok()?;
    }
    Some((numbers[0], numbers[1], numbers[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RPC: Protocol = speaks(PROTOCOL_VERSION, PROTOCOL_VERSION, PROTOCOL_VERSION);

    const fn speaks(version: u32, min: u32, max: u32) -> Protocol {
        Protocol { version, min, max }
    }

    fn caps(required: bool) -> Vec<String> {
        let mut caps = vec!["future-capability".to_string()];
        if required {
            caps.push(REQUIRED.into());
        }
        caps
    }

    #[test]
    fn newer_and_unparseable_engines_are_admitted() {
        for engine in [
            "0.32.0",
            "0.32.0+build.7",
            "0.32.0+build-7.x",
            "0.32.1-rc.1",
            "0.32.12",
            "0.33.0",
            "0.34.0",
            "0.34.0-rc.1",
            "1.0.0",
            // Prereleases, such as source and test builds, are not compared.
            "0.32.0-rc.1",
            "0.1.0-dev",
            "0.29.0-test",
            // Neither are versions that do not parse.
            "0.33",
            "0.033.0",
            "0.31.0.1",
            "v0.31.0",
            "0.31.0-",
            "0.31.0+",
            "0.31.9+b+c",
            "0.31.9+.",
            "0.31.9+b..c",
        ] {
            for own in ["0.33.0", "0.1.0-dev"] {
                assert!(admit(own, engine, RPC, &caps(true)).is_ok(), "{engine}");
            }
        }
        let huge = format!("0.{}.0", "9".repeat(30));
        assert!(admit("0.33.0", &huge, RPC, &caps(true)).is_ok());
        // A wider protocol range is admitted when the connection speaks this version.
        assert!(admit("0.33.0", "0.40.0", speaks(1, 0, 3), &caps(true)).is_ok());
    }

    #[test]
    fn engines_below_the_minimum_are_refused() {
        for engine in ["0.31.9", "0.31.9+b", "0.31.99+build.1-x", "0.9.0"] {
            let error = admit("0.33.0", engine, RPC, &caps(true)).unwrap_err();
            assert_eq!(
                (error.code.as_str(), error.message),
                (
                    "incompatible_engine",
                    format!("Subyard {engine} is older than 0.32.0, the oldest release Veranda 0.33.0 supports. Update Subyard on the owner.")
                ),
                "{engine}"
            );
        }
    }

    #[test]
    fn another_spoken_protocol_version_is_refused() {
        let newer =
            "Subyard 0.40.0 speaks Yard RPC 2; Veranda 0.33.0 speaks Yard RPC 1. Update Veranda.";
        for protocol in [speaks(2, 2, 3), speaks(2, 1, 2)] {
            let error = admit("0.33.0", "0.40.0", protocol, &caps(true)).unwrap_err();
            assert_eq!(
                (error.code.as_str(), error.message.as_str()),
                ("incompatible_engine", newer)
            );
        }
        let error = admit("0.33.0", "0.33.0", speaks(0, 0, 0), &caps(true)).unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("incompatible_engine", "Subyard 0.33.0 speaks Yard RPC 0; Veranda 0.33.0 speaks Yard RPC 1. Update Subyard on the owner.")
        );
    }

    #[test]
    fn an_incoherent_range_is_refused_without_contradictory_advice() {
        assert!(!speaks(1, 2, 0).coherent());
        assert!(!speaks(1, 2, 2).coherent());
        for protocol in [speaks(1, 2, 0), speaks(1, 2, 2), speaks(1, 1, 0)] {
            let error = admit("0.33.0", "0.33.0", protocol, &caps(true)).unwrap_err();
            assert_eq!(
                (error.code.as_str(), error.message.as_str()),
                ("incompatible_engine", "Subyard 0.33.0 speaks Yard RPC 1; Veranda 0.33.0 speaks Yard RPC 1. Install a supported Subyard release on the owner."),
                "{protocol:?}"
            );
        }
    }

    #[test]
    fn independent_refusals_are_reported_together() {
        let error = admit("0.33.0", "0.32.4", RPC, &caps(false)).unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("capability_missing", "Subyard 0.32.4 does not support owner-inventory-v1. Install a supported Subyard release on the owner.")
        );
        let error = admit("0.33.0", "0.34.0", RPC, &caps(false)).unwrap_err();
        assert_eq!(error.code, "capability_missing");
        let error = admit("0.33.0", "0.31.0", RPC, &caps(false)).unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("incompatible_engine", "Subyard 0.31.0 is older than 0.32.0, the oldest release Veranda 0.33.0 supports. Subyard 0.31.0 does not support owner-inventory-v1. Update Subyard on the owner.")
        );
        let error = admit("0.33.0", "0.31.0", speaks(0, 0, 0), &caps(false)).unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("incompatible_engine", "Subyard 0.31.0 speaks Yard RPC 0; Veranda 0.33.0 speaks Yard RPC 1. Subyard 0.31.0 is older than 0.32.0, the oldest release Veranda 0.33.0 supports. Subyard 0.31.0 does not support owner-inventory-v1. Update Subyard on the owner.")
        );
        let error = admit("0.33.0", "2.0.0", speaks(2, 2, 2), &caps(false)).unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("incompatible_engine", "Subyard 2.0.0 speaks Yard RPC 2; Veranda 0.33.0 speaks Yard RPC 1. Subyard 2.0.0 does not support owner-inventory-v1. Update Veranda.")
        );
    }
}
