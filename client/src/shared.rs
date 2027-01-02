//! The same settings on several hosts (docs/tasks/design/shared-settings.md), without a window and
//! without a connection. [`state`] says what each host reported and which row comes next, [`plan`] has
//! what a row asks of its host, [`joining`] what it means to connect one, [`texts`] has the words.
//! `Client::shared_host` reads a host.
pub mod joining;
pub mod plan;
pub mod state;
pub mod texts;

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
