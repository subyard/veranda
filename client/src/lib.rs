//! Native presentation clients share RPC, trust storage and fixed session launches.
pub mod access;
pub mod actions;
pub mod askpass;
mod child;
pub mod client;
pub mod compatibility;
pub mod connections;
pub mod credentials;
pub mod diagnostics;
pub mod download;
mod engine;
pub mod follow_ups;
pub mod functions;
pub mod history;
pub mod hosts;
pub mod install;
pub mod installed;
pub mod integrations;
pub mod local_fleet;
pub mod network;
pub mod plan_facts;
pub mod profile_setup;
pub mod protocol;
mod provenance;
pub mod read_start;
pub mod readiness;
pub mod refusal_texts;
pub mod refusals;
pub mod release;
pub mod repair;
pub mod resources;
pub mod secret_input;
pub mod sessions;
pub mod shared;
pub mod ssh;
pub mod transport;
pub mod update;
pub mod validation;
pub mod vocabulary;
pub mod words;

pub use transport::protected;

#[cfg(test)]
mod vocabulary_tests;
