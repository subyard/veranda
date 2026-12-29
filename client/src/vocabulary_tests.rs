use crate::compatibility::{CONTRACT_MINIMUM, MINIMUM_RELEASE};
use crate::functions::Function;
use crate::vocabulary::{
    Capability, ErrorCode, EventName, Method, CONTRACT_REVISION, PROTOCOL_VERSION,
};
use serde_json::Value;

#[test]
fn generated_vocabulary_matches_vendored_contract() {
    let manifest: Value =
        serde_json::from_str(include_str!("../../contract/yard-rpc/v1/vocabulary.json")).unwrap();
    assert_eq!(manifest["revision"], CONTRACT_REVISION);
    assert_eq!(manifest["rpcVersion"], PROTOCOL_VERSION);
    let sections = [
        (
            "errorCodes",
            ErrorCode::ALL
                .iter()
                .map(|v| v.as_str())
                .collect::<Vec<_>>(),
        ),
        (
            "capabilities",
            Capability::ALL.iter().map(|v| v.as_str()).collect(),
        ),
        ("methods", Method::ALL.iter().map(|v| v.as_str()).collect()),
        (
            "events",
            EventName::ALL.iter().map(|v| v.as_str()).collect(),
        ),
    ];
    for (section, mut names) in sections {
        let mut expected: Vec<_> = manifest[section]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        names.sort_unstable();
        expected.sort_unstable();
        assert_eq!(names, expected, "{section}");
    }
    for code in ErrorCode::ALL {
        assert_eq!(ErrorCode::parse(code.as_str()), Some(*code));
    }
    for cap in Capability::ALL {
        assert_eq!(Capability::parse(cap.as_str()), Some(*cap));
        assert_eq!(manifest["capabilities"][cap.as_str()]["since"], cap.since());
    }
    for method in Method::ALL {
        assert_eq!(Method::parse(method.as_str()), Some(*method));
    }
    for event in EventName::ALL {
        assert_eq!(EventName::parse(event.as_str()), Some(*event));
    }
    assert_eq!(ErrorCode::parse("future-error"), None);
    assert_eq!(Capability::parse("future-capability"), None);
    assert_eq!(EventName::parse("future.event"), None);
}

#[test]
fn compatibility_names_known_contract_and_capabilities() {
    let policy: Value = serde_json::from_str(include_str!("../../compatibility.json")).unwrap();
    assert_eq!(policy["contract"]["revision"], CONTRACT_REVISION);
    assert_eq!(policy["rpc"]["minimum"], PROTOCOL_VERSION);
    assert_eq!(policy["rpc"]["maximum"], PROTOCOL_VERSION);
    assert_eq!(policy["schemaVersion"], 3);
    let mut keys: Vec<&str> = policy
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "contract",
            "featureCapabilities",
            "featureRevisions",
            "productVersion",
            "requiredCapabilities",
            "rpc",
            "schemaVersion"
        ]
    );
    assert_eq!(
        policy["contract"],
        serde_json::json!({
            "revision": CONTRACT_REVISION,
            "minimumRevision": CONTRACT_MINIMUM,
            "minimumRelease": MINIMUM_RELEASE
        })
    );
    // The supported releases are the locked ones; the oldest is the previous one.
    let locked: Value = serde_json::from_str(include_str!("../../dev/engines.json")).unwrap();
    let release = |engine: &Value| {
        let version = engine["version"].as_str().unwrap();
        let numbers = version.split('.').map(|part| part.parse::<u32>().unwrap());
        (numbers.collect::<Vec<_>>(), version.to_owned())
    };
    let engines = locked["engines"].as_array().unwrap().iter().map(release);
    assert_eq!(engines.min().unwrap().1, MINIMUM_RELEASE);
    assert_eq!(policy["productVersion"], env!("CARGO_PKG_VERSION"));
    // The table in functions.rs is what the client uses; this file publishes it.
    let mut features = serde_json::Map::new();
    let mut revisions = serde_json::Map::new();
    for function in Function::ALL.iter().copied() {
        let needs: Vec<_> = function.needs().iter().map(|need| need.as_str()).collect();
        if function == Function::Inventory {
            assert_eq!(policy["requiredCapabilities"], serde_json::json!(needs));
        } else {
            features.insert(function.key().into(), serde_json::json!(needs));
        }
        if function.revision() != 0 {
            revisions.insert(function.key().into(), function.revision().into());
        }
    }
    assert_eq!(policy["featureCapabilities"], Value::Object(features));
    assert_eq!(policy["featureRevisions"], Value::Object(revisions));
}
