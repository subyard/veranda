//! Presentation state for one bounded native trust flow. IDs fence late replies.
use crate::failure::reason;
use crate::model::{label_with_address, Host};
use crate::status::Icon;
use crate::wording::{names, plural};
use std::sync::Arc;
use veranda_lib::client::{Assessment, ConnectionAttempt};
use veranda_lib::connections::server_label;
use veranda_lib::local_fleet::NativeError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Entry,
    Assessing,
    Review,
    Connecting,
    Cancelling,
    /// The server is connected and open. The page tells what was found.
    Done,
}

pub struct Flow {
    pub id: u64,
    pub phase: Phase,
    pub repair: Option<String>,
    pub review: Option<Assessment>,
    pub attempt: Arc<ConnectionAttempt>,
    /// The address that was sent.
    pub address: String,
    pub name: Option<String>,
    /// Why the last attempt failed.
    pub error: Option<NativeError>,
    /// The connection was saved before the cancellation reached it.
    pub saved: bool,
}

impl Flow {
    pub fn new(id: u64, repair: Option<String>) -> Self {
        Self {
            id,
            phase: Phase::Entry,
            repair,
            review: None,
            attempt: Arc::new(ConnectionAttempt::default()),
            address: String::new(),
            name: None,
            error: None,
            saved: false,
        }
    }
    pub fn accepts(&self, id: u64, phase: Phase) -> bool {
        self.id == id && self.phase == phase
    }
    pub fn finish_on_connected(&self, id: u64) -> bool {
        self.accepts(id, Phase::Connecting)
    }
    /// Back to the address, with the reason.
    pub fn fail(&mut self, error: NativeError) {
        self.phase = Phase::Entry;
        self.error = Some(error);
    }
    pub fn reviewed(&mut self, id: u64, review: Assessment) -> bool {
        if !self.accepts(id, Phase::Assessing) {
            return false;
        }
        if !matches!(review.confirmation(), "never" | "prompt-default-yes") {
            return false;
        }
        self.review = Some(review);
        self.phase = Phase::Review;
        true
    }
    pub fn accept(&mut self) -> Option<Assessment> {
        if self.phase != Phase::Review {
            return None;
        }
        let review = self.review.take()?;
        self.phase = Phase::Connecting;
        Some(review)
    }
}

pub const STEPS: [&str; 3] = ["Address", "Server key", "Checks"];

/// What the page of a flow shows.
#[derive(Debug, PartialEq, Eq)]
pub struct View {
    pub title: &'static str,
    /// The place in `STEPS`.
    pub step: usize,
    pub text: String,
    /// What is going on, what failed, what was found.
    pub lines: Vec<(Icon, String, String)>,
    /// The code of a failure, for support.
    pub code: Option<String>,
    pub key: Option<Key>,
}

/// The review of a server key.
#[derive(Debug, PartialEq, Eq)]
pub struct Key {
    /// Label and fingerprint; the last one is what the server showed now.
    pub prints: Vec<(&'static str, String)>,
    pub consequences: Vec<String>,
    pub accept: &'static str,
}

const KEEPS: &str = "Veranda signs in with a key of this computer. It never sees a password or the private part of the key. Add the port after a colon if your provider gave you one.";

impl Flow {
    /// `host` is the open host, which is the new one when the flow is done.
    pub fn view(&self, host: &Host) -> View {
        let repair = self.repair.is_some();
        let mut view = View {
            title: if repair {
                "Review the server key"
            } else {
                names::CONNECT
            },
            step: 0,
            text: String::new(),
            lines: vec![],
            code: None,
            key: None,
        };
        let line = |icon, title: &str, detail: &str| (icon, title.to_owned(), detail.to_owned());
        let address = self
            .review
            .as_ref()
            .map_or(self.address.as_str(), Assessment::destination);
        let label = server_label(self.name.as_deref(), address);
        let target = label_with_address(label, Some(address));
        match self.phase {
            Phase::Entry => {
                view.text = KEEPS.into();
                if let Some(error) = &self.error {
                    let (title, text) = reason(error, label);
                    view.lines = vec![(Icon::Attention, title, text)];
                    view.code = Some(error.code.clone());
                }
            }
            Phase::Assessing => {
                let title = format!("Asking {target} for its public key…");
                view.lines = vec![(Icon::Busy, title, String::new())];
            }
            Phase::Review => {
                view.step = 1;
                if let Some(review) = &self.review {
                    let known = review.confirmation() == "never";
                    let before = review.previous_fingerprint().filter(|_| !known);
                    view.text = key_text(&target, known, before.is_some());
                    view.key = Some(key(review, &target, known));
                }
            }
            Phase::Connecting => {
                view.step = 2;
                view.lines = vec![
                    line(Icon::Ok, "Server key confirmed", ""),
                    line(Icon::Busy, "Signing in and looking for Subyard…", label),
                ];
            }
            Phase::Cancelling => {
                view.step = 2;
                let title = if self.saved {
                    "The server was saved already. Closing the attempt…"
                } else {
                    "Cancelling…"
                };
                view.lines = vec![line(Icon::Busy, title, "")];
            }
            Phase::Done => {
                view.step = 2;
                view.lines = vec![
                    line(Icon::Ok, "Server key confirmed", "Veranda remembers it."),
                    line(
                        Icon::Ok,
                        "Signed in with a key of this computer",
                        host.label(),
                    ),
                ];
                view.lines.extend(found(host));
                view.code = host.error().map(|error| error.code.clone());
            }
        }
        view
    }
}

fn key_text(address: &str, known: bool, changed: bool) -> String {
    if known {
        format!("The key of {address} is the one you confirmed before.")
    } else if changed {
        format!("You are replacing the key you confirmed for {address}. Compare the new fingerprint before you accept it.")
    } else {
        format!("This is the first connection to {address}. Only its public key has been requested so far. Compare its fingerprint before you accept it.")
    }
}

fn key(review: &Assessment, address: &str, known: bool) -> Key {
    let before = review.previous_fingerprint().filter(|_| !known);
    let mut prints: Vec<_> = before
        .map(|print| ("Key you confirmed", print.to_owned()))
        .into_iter()
        .collect();
    let now = match before {
        Some(_) => "Key shown now",
        None => "Key fingerprint",
    };
    prints.push((now, review.fingerprint().to_owned()));
    let remember = match (known, before.is_some()) {
        (true, _) => None,
        (_, true) => Some(format!(
            "Replace the key that Veranda remembers for {address}."
        )),
        (_, false) => Some(format!("Make Veranda remember this key for {address}.")),
    };
    let rest = [
        "Sign in with a key of this computer and read the yards of the server.",
        "Change nothing on the server.",
    ];
    Key {
        prints,
        consequences: remember
            .into_iter()
            .chain(rest.map(str::to_owned))
            .collect(),
        accept: if known {
            "_Connect"
        } else {
            "_Accept and connect"
        },
    }
}

/// What the first read of a new server brought.
fn found(host: &Host) -> Vec<(Icon, String, String)> {
    if let Some(error) = host.error() {
        let (title, text) = reason(error, host.label());
        return vec![(Icon::Attention, title, text)];
    }
    match &host.snapshot {
        None => vec![(Icon::Busy, "Reading its yards…".into(), String::new())],
        Some(read) => {
            let version = format!("Subyard {}", read.engine_version);
            let yards = plural(read.owner.yards.len(), "yard");
            vec![
                (Icon::Ok, "Subyard works with this Veranda".into(), version),
                (
                    Icon::Ok,
                    format!("Found {yards}"),
                    "Listed below the server.".into(),
                ),
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;

    #[test]
    fn committed_connection_cannot_release_flow_before_its_cancel_finishes() {
        let mut flow = Flow::new(1, None);
        flow.phase = Phase::Connecting;
        assert!(flow.finish_on_connected(1));
        flow.phase = Phase::Cancelling;
        assert!(
            !flow.finish_on_connected(1),
            "committed connection released an outstanding cancellation"
        );
        assert!(flow.accepts(1, Phase::Cancelling));
        assert!(!flow.accepts(2, Phase::Cancelling));
    }

    #[test]
    fn a_failure_returns_to_the_address_with_its_reason_and_code() {
        let model = Model::new(vec![]);
        let host = model.host();
        let mut flow = Flow::new(1, None);
        assert_eq!((flow.view(host).step, flow.view(host).lines), (0, vec![]));
        flow.address = "lab.example".into();
        flow.phase = Phase::Assessing;
        assert!(flow.view(host).lines[0].1.contains("lab.example"));
        flow.fail(NativeError::new("invalid_destination", "raw text"));
        let view = flow.view(host);
        assert_eq!(
            (view.step, view.code.as_deref()),
            (0, Some("invalid_destination"))
        );
        assert!(!format!("{view:?}").contains("raw text"));
        assert!(
            view.key.is_none(),
            "nothing can be accepted after a failure"
        );
    }

    #[test]
    fn a_cancellation_after_the_server_was_saved_says_so() {
        let model = Model::new(vec![]);
        let host = model.host();
        let mut flow = Flow::new(1, None);
        flow.phase = Phase::Cancelling;
        assert_eq!(flow.view(host).lines[0].1, "Cancelling…");
        flow.saved = true;
        assert!(flow.view(host).lines[0].1.contains("saved already"));
    }

    #[test]
    fn a_new_server_is_not_called_ready_before_its_yards_are_read() {
        let mut model = Model::new(vec![]);
        let mut flow = Flow::new(1, None);
        flow.phase = Phase::Done;
        let last = |view: View| view.lines.last().unwrap().0;
        assert_eq!(last(flow.view(model.host())), Icon::Busy);
        model.hosts[0].set_error(NativeError::new("ssh_timeout", "raw text"));
        let view = flow.view(model.host());
        assert!(view.code.is_some() && !format!("{view:?}").contains("raw text"));
        assert_eq!(last(view), Icon::Attention);
    }

    #[test]
    fn late_replies_and_duplicate_accept_are_fenced() {
        let mut flow = Flow::new(2, None);
        flow.phase = Phase::Assessing;
        assert!(!flow.accepts(1, Phase::Assessing));
        assert!(flow.accept().is_none());
        flow.phase = Phase::Cancelling;
        assert!(!flow.accepts(2, Phase::Assessing));
        assert!(!flow.accepts(2, Phase::Connecting));
        assert!(flow.accept().is_none());
    }
}
