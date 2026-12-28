//! What an operation is called, and what Veranda knows about each kind of it. The host only
//! names a command.
use crate::wording::on;
use veranda_lib::protocol::PlanRecovery;

/// The words for one operation: "Stop yard web", said in every tense that the window needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// "Stop yard web on atlas"
    pub title: String,
    /// "Stopping yard web on atlas"
    pub doing: String,
    /// "Yard web on atlas is stopped"
    pub done: String,
    /// The confirming button.
    pub confirm: &'static str,
    /// What a plan of this kind changes.
    pub changes: String,
    /// How it is undone, if the host does not say that it cannot be.
    undo: &'static str,
    /// The host that the plan comes from.
    pub host: String,
}

/// The yard of an operation, and the label of its host.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub host: &'a str,
    pub yard: Option<&'a str>,
    /// The yard does not exist yet.
    pub new: bool,
}

impl Task {
    pub fn new(command: &str, arguments: &[String], place: Place<'_>) -> Self {
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let on = on(place.host);
        let object = match place.yard {
            Some(yard) => format!("yard {yard} {on}"),
            None if place.host == crate::wording::names::LOCAL => "this computer".into(),
            None => place.host.to_owned(),
        };
        let this = if place.yard.is_some() {
            "this yard"
        } else {
            "this host"
        };
        let say = |title: String, doing: String, done: String| (title, doing, done);
        let ((title, doing, done), confirm, changes, undo) = match (command, &words[..]) {
            ("start", _) => (
                say(
                    format!("Start {object}"),
                    format!("Starting {object}"),
                    format!("Started {object}"),
                ),
                "Start yard",
                this.to_owned(),
                "yes, stop it again",
            ),
            ("stop", _) => (
                say(
                    format!("Stop {object}"),
                    format!("Stopping {object}"),
                    format!("Stopped {object}"),
                ),
                "Stop yard",
                this.into(),
                "yes, start it again",
            ),
            ("init", ["--profile", ..]) => creation(&object, place.host),
            ("init", _) if place.new => creation(&object, place.host),
            ("init", _) => (
                say(
                    format!("Apply the settings to {object}"),
                    format!("Applying the settings to {object}"),
                    format!("Applied the settings to {object}"),
                ),
                "Apply settings",
                this.into(),
                "not by itself; change the settings back and apply them again",
            ),
            ("provision", [name, ..]) => (
                say(
                    format!("Set up {name} in {object}"),
                    format!("Setting up {name} in {object}"),
                    format!("Set up {name} in {object}"),
                ),
                "Set up",
                this.into(),
                "not by itself; what it installs stays in the yard",
            ),
            ("config", ["sync", "connect", ..]) => (
                say(
                    format!("Connect the shared settings to {object}"),
                    format!("Connecting the shared settings to {object}"),
                    format!("Connected the shared settings to {object}"),
                ),
                "Connect",
                "saved settings of this host".into(),
                "not by itself",
            ),
            ("config", ["sync", "pull", ..]) => (
                say(
                    format!("Receive the shared settings on {object}"),
                    format!("Receiving the shared settings on {object}"),
                    format!("Received the shared settings on {object}"),
                ),
                "Receive",
                "saved settings of this host".into(),
                "not by itself; the earlier settings stay in the repository",
            ),
            ("config", ["sync", "push", ..]) => (
                say(
                    format!("Save the changes of {object} to the shared settings"),
                    format!("Saving the changes of {object} to the shared settings"),
                    format!("Saved the changes of {object} to the shared settings"),
                ),
                "Save to the shared settings",
                "another service: the Git server".into(),
                "not by itself; a later change can replace it",
            ),
            ("config", ["unset", ..]) => (
                say(
                    format!("Reset a setting of {object}"),
                    format!("Resetting a setting of {object}"),
                    format!("Reset a setting of {object}"),
                ),
                "Reset setting",
                "saved settings".into(),
                "yes, set it again",
            ),
            ("config", ["set", name, ..]) if crate::profiles::is_profile_setting(name) => (
                say(
                    format!("Change the environments of {object}"),
                    format!("Changing the environments of {object}"),
                    format!("Saved the environments of {object}"),
                ),
                "Save change",
                "saved settings".into(),
                "yes, change them back",
            ),
            ("config", _) => (
                say(
                    format!("Change the settings of {object}"),
                    format!("Changing the settings of {object}"),
                    format!("Saved the settings of {object}"),
                ),
                "Save change",
                "saved settings".into(),
                "yes, change it back",
            ),
            ("keys", _) => (
                say(
                    format!("Share the secrets of {object} now"),
                    format!("Sharing the secrets of {object}"),
                    format!("Shared the secrets of {object}"),
                ),
                "Sync now",
                "the secrets of this host and of the servers it shares them with".into(),
                "no",
            ),
            _ => (
                say(
                    format!("Change {object}"),
                    format!("Changing {object}"),
                    format!("Changed {object}"),
                ),
                "Confirm change",
                this.into(),
                "not known",
            ),
        };
        Self {
            title,
            doing,
            done,
            confirm,
            changes,
            undo,
            host: place.host.into(),
        }
    }

    /// Whether it can be undone. What the host says about the plan goes before the general rule.
    pub fn undo(&self, recovery: Option<&PlanRecovery>) -> &str {
        match recovery {
            Some(PlanRecovery::Irreversible) => "no",
            Some(PlanRecovery::NotNeeded) => "not needed",
            _ => self.undo,
        }
    }
}

type Words = ((String, String, String), &'static str, String, &'static str);

fn creation(object: &str, host: &str) -> Words {
    let place = if host == crate::wording::names::LOCAL {
        "this computer"
    } else {
        host
    };
    (
        (
            format!("Create {object}"),
            format!("Creating {object}"),
            format!("Created {object}"),
        ),
        "Create yard",
        format!("{place} and the new yard"),
        "not by itself; a yard has to be removed",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(command: &str, arguments: &[&str], yard: Option<&str>, new: bool) -> Task {
        let arguments: Vec<_> = arguments.iter().map(|word| (*word).to_owned()).collect();
        let host = "atlas";
        Task::new(command, &arguments, Place { host, yard, new })
    }

    #[test]
    fn every_command_of_veranda_is_named_by_what_it_does() {
        let yard = Some("web");
        for (command, arguments, yard, new, title, confirm) in [
            (
                "start",
                &[][..],
                yard,
                false,
                "Start yard web on atlas",
                "Start yard",
            ),
            (
                "stop",
                &[],
                yard,
                false,
                "Stop yard web on atlas",
                "Stop yard",
            ),
            (
                "init",
                &[],
                yard,
                false,
                "Apply the settings to yard web on atlas",
                "Apply settings",
            ),
            (
                "init",
                &[],
                yard,
                true,
                "Create yard web on atlas",
                "Create yard",
            ),
            (
                "init",
                &["--profile", "sample"],
                yard,
                false,
                "Create yard web on atlas",
                "Create yard",
            ),
            (
                "provision",
                &["android"],
                yard,
                false,
                "Set up android in yard web on atlas",
                "Set up",
            ),
            (
                "config",
                &["set", "SSH_PORT", "1"],
                yard,
                false,
                "Change the settings of yard web on atlas",
                "Save change",
            ),
            (
                "config",
                &["set", "ENVIRONMENT_PROFILES_ADD", "a"],
                yard,
                false,
                "Change the environments of yard web on atlas",
                "Save change",
            ),
            (
                "config",
                &["unset", "SSH_PORT"],
                None,
                false,
                "Reset a setting of atlas",
                "Reset setting",
            ),
            (
                "config",
                &["sync", "pull"],
                None,
                false,
                "Receive the shared settings on atlas",
                "Receive",
            ),
            (
                "config",
                &["sync", "push"],
                None,
                false,
                "Save the changes of atlas to the shared settings",
                "Save to the shared settings",
            ),
            (
                "keys",
                &["sync", "--all", "--now"],
                None,
                false,
                "Share the secrets of atlas now",
                "Sync now",
            ),
            // The saved note of an operation has the command only.
            (
                "config",
                &[],
                None,
                false,
                "Change the settings of atlas",
                "Save change",
            ),
        ] {
            let task = task(command, arguments, yard, new);
            assert_eq!((&*task.title, task.confirm), (title, confirm));
        }
        let local = Task::new(
            "stop",
            &[],
            Place {
                host: "This computer",
                yard: Some("web"),
                new: false,
            },
        );
        assert_eq!(local.title, "Stop yard web on this computer");
    }

    #[test]
    fn the_host_can_say_that_nothing_undoes_a_plan() {
        let stop = task("stop", &[], Some("web"), false);
        assert_eq!(stop.undo(None), "yes, start it again");
        assert_eq!(
            stop.undo(Some(&PlanRecovery::Unknown("later".into()))),
            "yes, start it again"
        );
        assert_eq!(stop.undo(Some(&PlanRecovery::Irreversible)), "no");
    }
}
