//! The sentences of the window, and the names that tests drive it by. Words of the engine are
//! turned into words of the user here and nowhere else.
use crate::status::HostState;
use veranda_lib::client::Fact;
use veranda_lib::local_fleet::LocalYard;
use veranda_lib::protocol::ProjectMode;
use veranda_lib::readiness::Finding;

/// Accessible names. The lanes in `dev/e2e/` and `desktop/` look for them.
pub mod names {
    pub const NAVIGATOR: &str = "Navigator";
    pub const REFRESH: &str = "Refresh";
    pub const CONNECT: &str = "Connect a server";
    pub const MORE: &str = "More actions";
    pub const MENU: &str = "Main menu";
    pub const FILTER: &str = "Filter yards";
    pub const LOCAL: &str = "This computer";
}

pub fn plural(count: usize, one: &str) -> String {
    let end = if count == 1 { "" } else { "s" };
    format!("{count} {one}{end}")
}

/// "a", "a and b", "a, b and c".
pub fn list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [name] => (*name).into(),
        [names @ .., last] => format!("{} and {last}", names.join(", ")),
    }
}

/// The name of a yard among all hosts.
pub fn yard_name(host: &str, yard: &str) -> String {
    format!("{host} / {yard}")
}

/// Where a yard is, within a sentence.
pub fn on(host: &str) -> String {
    match host {
        names::LOCAL => "on this computer".into(),
        _ => format!("on {host}"),
    }
}

/// The name of a host within a sentence.
pub fn within(host: &str) -> &str {
    match host {
        names::LOCAL => "this computer",
        _ => host,
    }
}

pub fn kind(yard: &LocalYard) -> &str {
    match yard.kind.as_str() {
        "vm" => "virtual machine",
        _ => yard.kind.label(),
    }
}

/// Where the files of a project come from; nothing for a way that Veranda does not know.
pub fn origin(mode: Option<&ProjectMode>) -> Option<&'static str> {
    match mode? {
        ProjectMode::Cloned => Some("from Git"),
        ProjectMode::Copied => Some("copied from a folder"),
        ProjectMode::Bound => Some("folder used in place"),
        ProjectMode::Unknown(_) => None,
    }
}

/// What stands above the sections while the host cannot be used. `seen` says that they show an
/// earlier read.
pub fn failure(state: HostState, host: &str, seen: bool) -> Option<String> {
    let mut text = match state {
        HostState::Unreachable => format!("{host} can’t be reached."),
        HostState::KeyChanged => format!(
            "{host} answers with another key than the one you confirmed. Nothing was sent to it."
        ),
        HostState::SignIn => format!("{host} did not accept the sign-in."),
        HostState::Incompatible => format!("{host} and this Veranda do not fit together."),
        _ => return None,
    };
    if seen && state != HostState::KeyChanged {
        text.push_str(" This is what was last seen.");
    }
    Some(text)
}

pub const WAITING: &str = "Starting: the yard is running and waiting for its network address.";

/// The facts of a yard that no other part of its page shows.
pub fn details(facts: &[Fact]) -> Vec<(String, String)> {
    let known = facts.iter().filter_map(|fact| {
        let (label, value) = (fact.label(), fact.value());
        let yes = |value: &str| match value {
            "true" => "yes".into(),
            "false" => "no".into(),
            _ => value.to_owned(),
        };
        Some(match label {
            "State" | "Projects" | "Initialized" => return None,
            "IP" if value.is_empty() => ("Address".into(), "none".into()),
            _ if value.is_empty() => return None,
            "IP" => ("Address".into(), value.into()),
            "Incus autostart" => ("Starts with its host".into(), yes(value)),
            "Desired power" => ("Expected state".into(), value.into()),
            "Dev user" => ("User in the yard".into(), value.into()),
            "SSH configured" => ("SSH access is set up".into(), yes(value)),
            _ => (label.into(), value.into()),
        })
    });
    known.collect()
}

/// The name of an app from the name of its profile.
fn app(profile: Option<&str>) -> String {
    match profile {
        Some("herdr") => "Herdr".into(),
        Some("orca") => "Orca".into(),
        Some(name) => name.into(),
        None => "This yard".into(),
    }
}

/// What a problem is and what it means for the user. The `reason` of the host is unverified text
/// and is not used. An unknown `id` gets a general sentence.
pub fn problem(finding: &Finding, profile: Option<&str>) -> (String, &'static str) {
    let app = app(profile);
    match finding.id.as_str() {
        "core-stopped" | "service" => (
            format!("{app} is not running"),
            "The app on your computer cannot open this yard until it runs.",
        ),
        "core-release" | "release" => (
            format!("{app} is missing or too old in this yard"),
            "It has to be installed again before the app can open this yard.",
        ),
        "clean-start" => (
            format!("{app} did not start cleanly"),
            "It runs, but it may still hold an earlier state. A restart clears it.",
        ),
        "discovery-timer" => (
            format!("{app} does not look for new projects"),
            "New projects of this yard do not appear in the app by themselves.",
        ),
        "linger" => (
            format!("{app} stops when the last session ends"),
            "It has to keep running while nobody is signed in to the yard.",
        ),
        "project-hook" | "project-dispatcher" => (
            format!("{app} is not told about new projects"),
            "New projects of this yard may be missing in the app.",
        ),
        "registration" => (
            format!("{app} does not know all projects of this yard"),
            "Some projects are missing in the app.",
        ),
        "route" | "owner-route" => (
            format!("{app} cannot be reached from your computer"),
            "The way from the app to this yard is not open.",
        ),
        "ingress-guard" => (
            format!("The access guard of {app} is not running"),
            "The yard may accept connections that it should refuse.",
        ),
        "launch-settings" => (
            format!("{app} starts coding tools in another way than this yard"),
            "The settings of the tools may not apply to sessions of the app.",
        ),
        "chat-reset" => (
            format!("Saved chats in {app} may still act without asking"),
            "They keep earlier permissions until the app is restarted.",
        ),
        _ => match profile {
            Some(_) => (
                format!("{app} needs attention"),
                "This Veranda has no description of the problem.",
            ),
            None => (
                "A check of this yard did not pass".into(),
                "This Veranda has no description of the problem.",
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_problem_has_a_text_of_its_own_and_no_text_repeats_the_host() {
        let finding = |id: &str| -> Finding {
            serde_json::from_value(serde_json::json!({"id": id, "reason": "<b>raw</b>"})).unwrap()
        };
        let general = problem(&finding("a-later-id"), Some("herdr"));
        assert_eq!(general.0, "Herdr needs attention");
        // Every id that the profiles of Subyard 0.43.0 report.
        for id in [
            "core-stopped",
            "core-release",
            "clean-start",
            "discovery-timer",
            "linger",
            "project-hook",
            "registration",
            "route",
            "release",
            "service",
            "ingress-guard",
            "owner-route",
            "project-dispatcher",
            "launch-settings",
            "chat-reset",
        ] {
            let text = problem(&finding(id), Some("orca"));
            assert_ne!(text.1, general.1, "{id}");
            assert!(!format!("{text:?}").contains("raw"), "{id}");
        }
        let own = problem(&finding("a-later-id"), None);
        assert_eq!(own.0, "A check of this yard did not pass");
    }

    #[test]
    fn lists_and_numbers_read_as_sentences() {
        assert_eq!(plural(1, "yard"), "1 yard");
        assert_eq!(plural(0, "yard"), "0 yards");
        assert_eq!(list(&["a"]), "a");
        assert_eq!(list(&["a", "b", "c"]), "a, b and c");
    }
}
