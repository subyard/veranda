//! What the host or the session still needs after an operation that succeeded.
use crate::actions::Place;
use crate::refusals::shown;
use serde::Serialize;
use serde_json::Value;

// The limits of the contract.
const MAX_FOLLOW_UPS: usize = 16;
const MAX_CODE: usize = 128;
const MAX_TEXT: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum FollowUp {
    /// The host must be restarted.
    RestartHost,
    /// The account has rights that only a new login gets.
    NewLogin,
    /// Another Subyard release is active than the one of this session.
    Reconnect,
    /// One of a newer Subyard, with the owner's unverified words for advanced details. A word
    /// that cannot be shown safely is absent.
    Unknown {
        code: Option<String>,
        text: Option<String>,
    },
}

/// The follow-ups of the result of `operation.execute`, each once.
pub(crate) fn parse(result: &Value) -> Vec<FollowUp> {
    let entries = result
        .pointer("/result/output/followUps")
        .and_then(Value::as_array);
    let mut found = vec![];
    for entry in entries.into_iter().flatten() {
        let follow_up = match entry["code"].as_str() {
            Some("host-reboot-required") => FollowUp::RestartHost,
            Some("new-login-required") => FollowUp::NewLogin,
            Some("reconnect-required") => FollowUp::Reconnect,
            _ => FollowUp::Unknown {
                code: shown(&entry["code"], MAX_CODE),
                text: shown(&entry["text"], MAX_TEXT),
            },
        };
        if !found.contains(&follow_up) && found.len() < MAX_FOLLOW_UPS {
            found.push(follow_up);
        }
    }
    found
}

/// Whether the session must be opened again. A new connection to a server is a new login there;
/// on this computer only the user can log in again. The engine of a session stays the one of the
/// release that opened it, and Subyard does not say so after an update. It also plans with the
/// settings that it opened with, and does not say so after a change of them.
pub(crate) fn renews(
    command: &str,
    argument_count: usize,
    follow_ups: &[FollowUp],
    server: bool,
) -> bool {
    // A resource plan takes its verb as its only argument. Starting it can select its profile.
    matches!(
        command,
        "update" | "migrate" | "config" | "integration" | "init" | "provision" | "teardown"
    ) || (argument_count == 1 && !crate::actions::COMMANDS.contains(&command))
        || follow_ups.contains(&FollowUp::Reconnect)
        || (server && follow_ups.contains(&FollowUp::NewLogin))
}

impl FollowUp {
    pub fn text(&self, place: Place) -> String {
        match (self, place) {
            (Self::RestartHost, _) => {
                format!("Restart {place} to finish. The change takes effect after that.")
            }
            (Self::NewLogin, Place::Here) => {
                "Log out of this computer and log in again. Your account was given the right to manage yards, which takes effect then.".into()
            }
            (Self::NewLogin, Place::Server(_)) => format!(
                "The account on {place} was given the right to manage yards. Veranda connects again to use it."
            ),
            (Self::Reconnect, _) => format!(
                "Another version of Subyard is active on {place} now. Veranda connects again to use it."
            ),
            (Self::Unknown { .. }, _) => format!(
                "Subyard needs one more step on {place} that this Veranda does not know. Update Veranda."
            ),
        }
    }
    /// Whether the user has to do something. Veranda does the rest itself.
    pub fn needs_user(&self, place: Place) -> bool {
        match self {
            Self::RestartHost | Self::Unknown { .. } => true,
            Self::NewLogin => place == Place::Here,
            Self::Reconnect => false,
        }
    }
    /// The owner's own code and text, only for advanced details: they can name a command.
    pub fn advanced(&self) -> Vec<&str> {
        match self {
            Self::Unknown { code, text } => code.iter().chain(text).map(String::as_str).collect(),
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn result(follow_ups: Value) -> Value {
        json!({"result": {"output": {"followUps": follow_ups}}})
    }

    #[test]
    fn known_follow_ups_are_typed_once_and_others_stay_visible() {
        let frame: Value = serde_json::from_str(include_str!(
            "../../contract/yard-rpc/v1/fixtures/operation-execute-follow-ups.json"
        ))
        .unwrap();
        assert_eq!(parse(&frame["result"]), [FollowUp::Reconnect]);
        assert_eq!(parse(&json!({"result": {"output": {}}})), []);
        let found = parse(&result(json!([
            {"code": "host-reboot-required", "text": "t"},
            {"code": "new-login-required", "text": "t"},
            {"code": "host-reboot-required", "text": "again"},
            {"code": "later", "text": "run yard later"},
            {"code": "later", "text": "a\u{202e}b"},
            {"code": "other", "text": "run yard later"},
            {"code": "long", "text": "é".repeat(8192)},
            {"code": "longer", "text": "x".repeat(8193)}
        ])));
        let unknown = |code: &str, text: Option<&str>| FollowUp::Unknown {
            code: Some(code.into()),
            text: text.map(Into::into),
        };
        assert_eq!(
            found,
            [
                FollowUp::RestartHost,
                FollowUp::NewLogin,
                unknown("later", Some("run yard later")),
                unknown("later", None),
                unknown("other", Some("run yard later")),
                unknown("long", Some(&"é".repeat(8192))),
                unknown("longer", None),
            ]
        );
        let later = &found[2];
        assert!(!later.text(Place::Here).contains("run yard"));
        assert_eq!(later.advanced(), ["later", "run yard later"]);
    }

    #[test]
    fn a_new_login_is_a_new_connection_only_on_a_server() {
        let login = [FollowUp::NewLogin];
        assert!(renews("start", 0, &login, true) && !renews("start", 0, &login, false));
        assert!(renews("start", 0, &[FollowUp::Reconnect], false));
        assert!(!renews("start", 0, &[FollowUp::RestartHost], true));
        assert!(!renews("config.set", 2, &[], false));
        for command in [
            "update",
            "migrate",
            "config",
            "integration",
            "init",
            "teardown",
            "provision",
            "herdr",
            "orca",
            "another-resource",
        ] {
            assert!(renews(command, 1, &[], false), "{command}");
        }
        let server = Place::Server("harbor");
        assert!(login[0].needs_user(Place::Here) && !login[0].needs_user(server));
        assert!(login[0]
            .text(Place::Here)
            .starts_with("Log out of this computer"));
        assert!(login[0].text(server).contains("Veranda connects again"));
        assert_eq!(
            FollowUp::RestartHost.text(server),
            "Restart harbor to finish. The change takes effect after that."
        );
    }
}
