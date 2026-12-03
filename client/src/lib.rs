//! Native presentation clients share RPC, trust storage and fixed session launches.
pub mod child_usage;
pub mod client;
pub mod compatibility;
pub mod connections;
pub mod diagnostics;
pub mod local_fleet;
pub mod observation;
pub mod protocol;
pub mod refusals;
pub mod sessions;
pub mod ssh;
pub mod transport;
pub mod vocabulary;

#[cfg(test)]
mod vocabulary_tests;

#[cfg(test)]
fn minimum_contract_dir() -> std::path::PathBuf {
    let policy: serde_json::Value =
        serde_json::from_str(include_str!("../../compatibility.json")).unwrap();
    let revision = policy["contract"]["minimumRevision"].as_u64().unwrap();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../contract/revisions/r{revision}"));
    assert!(
        directory.is_dir(),
        "missing minimum revision fixtures: {}",
        directory.display()
    );
    directory
}
