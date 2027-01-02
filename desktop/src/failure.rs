//! What stands in place of the sections: a host that cannot be used, settings that do not load, and
//! a yard that is gone. Each page says what happened, what Veranda did, and what can be pressed.
use crate::model::Host;
use crate::status::{failure, HostState, Icon};
use crate::wording::{list, named, names, on, raw, said, within};
use veranda_lib::client::product_version;
use veranda_lib::local_fleet::NativeError;
use veranda_lib::validation::YardValidation;

/// Stands for the code of a failure.
const HIDDEN: &str = "“Show advanced details” in the main menu shows it";

/// What a page offers. The first one is the main button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Again,
    ReviewKey,
    Remove,
    Connect,
    ShowYards,
    Create,
}
impl Press {
    pub const ALL: [Self; 6] = [
        Self::Again,
        Self::ReviewKey,
        Self::Remove,
        Self::Connect,
        Self::ShowYards,
        Self::Create,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Again => "Try again",
            Self::ReviewKey => "Review new key…",
            Self::Remove => "Remove server…",
            Self::Connect => names::CONNECT,
            Self::ShowYards => "Show yards",
            Self::Create => "Create yard…",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub icon: Icon,
    pub title: String,
    pub text: String,
    pub presses: Vec<Press>,
    /// The yards whose settings do not load, each with the reasons.
    pub reasons: Vec<(String, String)>,
    /// The yards of an earlier read are listed, without actions.
    pub seen: bool,
}

/// The page for a host that cannot be used. An earlier read of a yard stays on the screen
/// instead, below a line that says so; `yard` tells that one is open.
pub fn page(host: &Host, yard: bool) -> Option<Page> {
    let state = failure(host)?;
    let error = host.error()?;
    let hidden = state == HostState::KeyChanged;
    let seen = host.snapshot.is_some() && !hidden;
    if seen && yard && state != HostState::Incompatible {
        return None;
    }
    let (title, text) = reason(error, host.label());
    let presses = match error.code.as_str() {
        _ if state == HostState::Incompatible => vec![Press::Again],
        "yard_not_found" => vec![Press::Connect, Press::Again],
        // The same key with another Subyard behind it: there is no key to review.
        "host_identity_changed" => vec![Press::Remove, Press::Again],
        _ if hidden => vec![Press::ReviewKey, Press::Remove],
        _ => vec![Press::Again],
    };
    let reasons = error.yards().iter();
    Some(Page {
        icon: state.icon(),
        title,
        text,
        presses,
        reasons: reasons
            .map(|yard| (yard.yard.clone(), unloaded(yard)))
            .collect(),
        seen: seen && state != HostState::Incompatible,
    })
}

/// What stands above an earlier read of a yard.
pub fn banner(host: &Host) -> Option<String> {
    let error = host.error()?;
    Some(format!(
        "{}. This is what was last seen.",
        reason(error, host.label()).0
    ))
}

/// The page for a yard that was open and is not there any more.
/// `again` tells that another yard has its name now.
pub fn gone(host: &str, yard: &str, again: bool) -> Page {
    let server = if host == names::LOCAL {
        "This computer"
    } else {
        host
    };
    Page {
        icon: Icon::Unknown,
        title: format!("Yard “{yard}” is no longer here"),
        text: format!(
            "{server} no longer has that yard.{} Veranda created and changed nothing.",
            if again {
                " Another one has its name now."
            } else {
                ""
            }
        ),
        presses: vec![Press::ShowYards, Press::Create],
        reasons: vec![],
        seen: false,
    }
}

/// What went wrong with a host and what helps, in a title and a text. A code that is not known
/// here keeps the fixed text of the client.
pub fn reason(error: &NativeError, host: &str) -> (String, String) {
    let local = host == names::LOCAL;
    let say = |title: String, text: &str| (title, text.to_owned());
    if let Some(answer) = &error.unavailable {
        let title = format!("Veranda and the Subyard {} do not fit together", on(host));
        return (title, answer.text.clone());
    }
    match error.code.as_str() {
        "yard_not_found" if local => say(
            "Subyard is not on this computer".into(),
            "Yards can run on servers: connect one. To have yards here, install Subyard on this computer and try again.",
        ),
        "owner_inventory_failed" if !error.yards().is_empty() => {
            let yards: Vec<_> = error.yards().iter().map(|yard| &*yard.yard).collect();
            let (of, them) = match yards.len() {
                1 => ("yard", "it is"),
                _ => ("yards", "they are"),
            };
            say(
                format!("The settings of {of} {} do not load", list(&yards)),
                &format!("Subyard lists no yard {} until {them} corrected. Correct the settings there, then try again. Veranda changed nothing.", on(host)),
            )
        }
        "owner_inventory_failed" => (
            format!("The yards {} could not be read", on(host)),
            error.plain(),
        ),
        "ssh_host_key_changed" | "host_key_changed" => say(
            format!("The key of {host} changed"),
            "The server showed another key than the one you confirmed. Veranda stopped before signing in, and nothing was sent to the server.\n\nThis is expected after the server was reinstalled. If that did not happen, do not accept the new key: somebody may be listening in on the connection.",
        ),
        "host_identity_changed" | "repair_identity_mismatch" => say(
            format!("Another Subyard answers at {host}"),
            "It is not the one that was connected. This is expected after Subyard was installed anew there: remove the server and connect it again.",
        ),
        "ssh_authentication_failed" => say(
            format!("{host} did not accept the sign-in"),
            "It does not know a key of this computer, or the user name is another one. Add the public key of this computer to the server, then try again.",
        ),
        "ssh_agent_unavailable" => say(
            "This computer has no key ready for servers".into(),
            "Start or unlock the SSH agent of the system and load a key that the server knows, then try again.",
        ),
        "ssh_tool_unavailable" => say(
            "This computer has no SSH tools".into(),
            "Install the OpenSSH client, then try again.",
        ),
        "ssh_unreachable" | "ssh_probe_failed" | "ssh_timeout" | "host_key_unavailable" => say(
            format!("Can’t reach {host}"),
            "Nothing answered in time. Check the address, the port and your network, then try again.",
        ),
        "disconnected" => (
            format!("Can’t reach {}", within(host)),
            "The connection ended. If an operation was running, its outcome is not known until the host answers.".into(),
        ),
        "invalid_destination" => say(
            "This is not the address of a server".into(),
            "Enter a name such as server.example or user@server.example. Add the port after a colon if your provider gave you one.",
        ),
        "connection_exists" => say(
            format!("{host} is connected already"),
            "Open it in the list. Its menu has “Review server key…” for a key that changed.",
        ),
        _ if local => ("Subyard on this computer does not answer".into(), error.plain()),
        _ => (format!("Can’t reach {}", within(host)), error.plain()),
    }
}

/// What is known about a failed host for somebody who helps. `seen` is the time of the last read.
/// Its code and the words of Subyard are advanced details.
pub fn support(host: &Host, seen: Option<String>, advanced: bool) -> Vec<(String, String)> {
    let Some(error) = host.error() else {
        return vec![];
    };
    let fact = |label: &str, value: &str| (label.to_owned(), value.to_owned());
    let mut facts = vec![];
    if let Some(address) = &host.address {
        facts.push(fact("Address", address));
    }
    if advanced {
        facts.extend(raw(error));
    } else {
        facts.push(fact("Error code", HIDDEN));
    }
    for yard in error.yards() {
        let said = yard.refusals.iter().map(|refusal| match advanced {
            true => refusal.text.clone(),
            false => said(&refusal.text),
        });
        let said: Vec<_> = said.collect();
        if !said.is_empty() {
            facts.push((format!("Settings of {}", yard.yard), said.join("\n")));
        }
    }
    if let Some(seen) = seen {
        facts.push(("Last answered".into(), seen));
    }
    if let Some(read) = &host.snapshot {
        facts.push(fact("Subyard", &read.engine_version));
    }
    facts.push(fact("Veranda", product_version()));
    facts
}

/// Why the settings of a yard do not load. The text of the host stands with the details.
fn unloaded(yard: &YardValidation) -> String {
    let mut said: Vec<String> = vec![];
    for refusal in &yard.refusals {
        let names: Vec<_> = refusal.names.iter().map(|name| named(name)).collect();
        let names: Vec<_> = names
            .iter()
            .map(|name| match name.contains('“') {
                true => name.clone(),
                false => format!("“{name}”"),
            })
            .collect();
        let names = list(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let text = match refusal.code.as_str() {
            "source-invalid" if names.is_empty() => "A file with its settings has an error.".into(),
            "block-storage-requires-size" => "Its block storage has no size.".into(),
            _ if names.is_empty() => "Some of its settings do not fit together.".into(),
            code if code == "source-invalid" || code.starts_with("setting-") => {
                format!("The value of {names} is not valid.")
            }
            _ if refusal.names.len() > 1 => {
                format!("{names} do not fit the other settings.")
            }
            _ => format!("{names} does not fit the other settings."),
        };
        if !said.contains(&text) {
            said.push(text);
        }
    }
    if yard.incomplete || said.is_empty() {
        said.push("Subyard on the host can tell the full reason.".into());
    }
    said.join(" ")
}

#[cfg(test)]
#[path = "failure_tests.rs"]
mod tests;
