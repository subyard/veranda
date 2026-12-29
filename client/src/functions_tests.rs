use super::*;
use crate::vocabulary::Method;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn without(function: Function, revision: u32) -> Subyard {
    let has = Capability::ALL
        .iter()
        .filter(|capability| !function.needs().contains(capability));
    Subyard::new(
        "0.42.1",
        revision,
        has.map(|capability| capability.as_str().into()).collect(),
    )
}

#[test]
fn each_function_is_offered_or_names_the_side_to_update() {
    for function in Function::ALL.iter().copied() {
        assert!(!function.needs().is_empty() && !function.name().is_empty());
        let answer = |revision| without(function, revision).offers(function).unwrap_err();
        let older = answer(CONTRACT_REVISION - 1);
        assert_eq!(older.reason, Reason::UpdateSubyard);
        assert_eq!(
            older.text,
            "Needs Subyard 0.43.0 or newer. This server has 0.42.1."
        );
        let same = answer(CONTRACT_REVISION);
        assert_eq!(same.reason, Reason::NotOffered);
        assert_eq!(same.text, "This server does not offer this.");
        let newer = answer(CONTRACT_REVISION + 1);
        assert_eq!(newer.reason, Reason::UpdateVeranda);
        assert_eq!(
            newer.text,
            "This server has a newer Subyard that works differently. Update Veranda."
        );
        for (revision, text) in [
            (
                CONTRACT_REVISION - 1,
                "Needs Subyard 0.43.0 or newer. This computer has 0.42.1.",
            ),
            (CONTRACT_REVISION, "This computer does not offer this."),
        ] {
            let mut here = without(function, revision);
            here.set_local();
            assert_eq!(here.offers(function).unwrap_err().text, text);
        }
        // The revision alone refuses nothing, except where the table names one.
        for revision in [
            function.revision(),
            CONTRACT_REVISION,
            CONTRACT_REVISION + 1,
        ] {
            let all = Capability::ALL.iter().map(|has| has.as_str().into());
            let subyard = Subyard::new("0.42.1", revision, all.collect());
            assert_eq!(subyard.offers(function), Ok(()));
        }
    }
}

#[test]
fn a_function_newer_than_the_host_names_the_release_that_introduced_it() {
    for newer in [Function::Network, Function::RootPassword] {
        let answer = without(newer, 6).offers(newer);
        assert_eq!(
            answer.unwrap_err().text,
            "Needs Subyard 0.43.0 or newer. This server has 0.42.1."
        );
        assert_eq!(newer.first_release(), "0.43.0");
    }
    // The same for a function that every supported host has.
    let answer = without(Function::YardCreation, 2).offers(Function::YardCreation);
    assert_eq!(
        answer.unwrap_err().text,
        "Needs Subyard 0.34.0 or newer. This server has 0.42.1."
    );
    assert_eq!(Function::YardCreation.first_release(), "0.34.0");
    for (revision, release) in [(3, "0.34.0"), (4, "0.37.0"), (6, "0.39.0"), (7, "0.43.0")] {
        assert_eq!(first_release(revision), release);
    }
}

/// The revision floor records where Subyard fixed the migration response.
#[test]
fn finishing_an_update_is_not_offered_before_the_release_that_fixed_it() {
    let all = || Capability::ALL.iter().map(|has| has.as_str().into());
    let refused = Subyard::new("0.42.1", 6, all().collect());
    let answer = refused.offers(Function::FinishMigration).unwrap_err();
    assert_eq!(answer.reason, Reason::UpdateSubyard);
    assert_eq!(
        answer.text,
        "Needs Subyard 0.43.0 or newer. This server has 0.42.1."
    );
    assert_eq!(Function::FinishMigration.first_release(), "0.43.0");
    let supported = Subyard::new("0.43.0", CONTRACT_REVISION, all().collect());
    assert_eq!(supported.offers(Function::FinishMigration), Ok(()));
    assert_eq!(supported.offers(Function::UpdateSubyard), Ok(()));
}

fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() {
            sources(&path, found);
        } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "vocabulary.rs" {
            found.push(path);
        }
    }
}

/// Every capability that the program depends on is in the table: the one behind each RPC method
/// it calls. Nothing outside the table names a capability.
#[test]
fn every_capability_in_use_is_in_the_table() {
    let manifest: Value =
        serde_json::from_str(include_str!("../../contract/yard-rpc/v1/vocabulary.json")).unwrap();
    let mut files = vec![];
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    sources(&root.join("src"), &mut files);
    sources(&root.join("../desktop/src"), &mut files);
    let mut called = vec![];
    let mut cancels = false;
    for file in files {
        // A checkout on Windows can have CRLF line ends.
        let text = std::fs::read_to_string(&file).unwrap();
        let text = text.replace("\r\n", "\n");
        // Test modules at the end of a file name capabilities of synthetic owners.
        let text = text.split("#[cfg(test)]\nmod ").next().unwrap();
        let quotes = |name: &str| text.contains(&format!("\"{name}\""));
        for method in Method::ALL.iter().filter(|method| quotes(method.as_str())) {
            called.push(*method);
        }
        cancels |= text.contains(r#""type":"cancel""#);
        if !file.ends_with("functions.rs") {
            assert!(!text.contains("Capability::"), "{file:?}");
            // A name without a dash, such as "context", is an ordinary word too.
            let names = Capability::ALL.iter().map(|has| has.as_str());
            for name in names.filter(|name| name.contains('-')) {
                assert!(!quotes(name), "{file:?} {name}");
            }
        }
    }
    assert!(called.contains(&Method::SettingsList) && called.contains(&Method::IncusEvents));
    let listed = |name: &str| {
        let mut needs = Function::ALL.iter().flat_map(|function| function.needs());
        needs.any(|need| need.as_str() == name)
    };
    // The negotiation itself reports what there is.
    called.retain(|method| *method != Method::RpcNegotiate);
    for method in called {
        let needs = &manifest["methods"][method.as_str()]["capability"];
        assert!(listed(needs.as_str().unwrap()), "{method:?} needs {needs}");
    }
    // A cancel frame is no method, but the contract has a capability for it.
    assert!(cancels && listed("cancellation"));
}
