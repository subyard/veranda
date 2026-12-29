//! What an operation is called, and what Veranda knows about each kind of it. The host only
//! names a command.
use crate::wording::on;
use veranda_lib::protocol::PlanRecovery;

const NO_WAY_BACK: &str = "Veranda has no button for going back.";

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
    /// What the user chose for a new yard to start from.
    pub preset: Option<String>,
    /// How Veranda leads back, if the host says that there is a way.
    way_back: &'static str,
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
        let object = object(place);
        let this = if place.yard.is_some() {
            "this yard"
        } else {
            "this host"
        };
        let say = |title: String, doing: String, done: String| (title, doing, done);
        let ((title, doing, done), confirm, changes, way_back) = match (command, &words[..]) {
            ("start", _) => (
                say(
                    format!("Start {object}"),
                    format!("Starting {object}"),
                    format!("Started {object}"),
                ),
                "Start yard",
                this.to_owned(),
                "To go back, stop it again.",
            ),
            ("stop", _) => (
                say(
                    format!("Stop {object}"),
                    format!("Stopping {object}"),
                    format!("Stopped {object}"),
                ),
                "Stop yard",
                this.into(),
                "To go back, start it again.",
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
                "To go back, change the settings back and apply them again.",
            ),
            ("provision", [name, ..]) => (
                say(
                    format!("Set up {name} in {object}"),
                    format!("Setting up {name} in {object}"),
                    format!("Set up {name} in {object}"),
                ),
                "Set up",
                this.into(),
                NO_WAY_BACK,
            ),
            ("config", ["sync", "connect", ..]) => (
                say(
                    format!("Connect the shared settings to {object}"),
                    format!("Connecting the shared settings to {object}"),
                    format!("Connected the shared settings to {object}"),
                ),
                "Connect",
                "saved settings of this host".into(),
                NO_WAY_BACK,
            ),
            ("config", ["sync", "pull", "--set-aside", ..]) => (
                say(
                    format!("Take the shared version on {object}"),
                    format!("Taking the shared version on {object}"),
                    format!("Took the shared version on {object}"),
                ),
                "Take the shared version",
                "saved settings of this host".into(),
                "What this host had of its own is set aside there. Veranda has no button for bringing it back.",
            ),
            ("config", ["sync", "pull", ..]) => (
                say(
                    format!("Receive the shared settings on {object}"),
                    format!("Receiving the shared settings on {object}"),
                    format!("Received the shared settings on {object}"),
                ),
                "Receive",
                "saved settings of this host".into(),
                "The earlier settings stay in the repository. Veranda has no button for going back.",
            ),
            ("config", ["sync", "push", ..]) => (
                say(
                    format!("Save the changes of {object} to the shared settings"),
                    format!("Saving the changes of {object} to the shared settings"),
                    format!("Saved the changes of {object} to the shared settings"),
                ),
                "Save to the shared settings",
                "another service: the Git server".into(),
                "A later change can replace it.",
            ),
            ("config", ["set", _, _, "--scope", "shared", "--git", ..]) => (
                say(
                    format!("Save a setting for all hosts, from {object}"),
                    format!("Saving a setting for all hosts, from {object}"),
                    format!("Saved a setting for all hosts, from {object}"),
                ),
                "Save for all hosts",
                "another service: the Git server, and the saved settings of this host".into(),
                "To go back, save the earlier value for all hosts.",
            ),
            ("config", ["unset", _, "--scope", "shared", "--git", ..]) => (
                say(
                    format!("Remove a shared value, from {object}"),
                    format!("Removing a shared value, from {object}"),
                    format!("Removed a shared value, from {object}"),
                ),
                "Remove for all hosts",
                "another service: the Git server, and the saved settings of this host".into(),
                "To go back, save the value for all hosts again.",
            ),
            ("config", ["unset", _, "--scope", _, "--git", ..]) => (
                say(
                    format!("Remove an exception of {object}"),
                    format!("Removing an exception of {object}"),
                    format!("Removed an exception of {object}"),
                ),
                "Remove the exception",
                "another service: the Git server, and the saved settings of this host".into(),
                NO_WAY_BACK,
            ),
            ("config", ["unset", ..]) => (
                say(
                    format!("Reset a setting of {object}"),
                    format!("Resetting a setting of {object}"),
                    format!("Reset a setting of {object}"),
                ),
                "Reset setting",
                "saved settings".into(),
                "To go back, set it again.",
            ),
            ("config", ["set", name, ..]) if crate::profiles::is_profile_setting(name) => (
                say(
                    format!("Change the environments of {object}"),
                    format!("Changing the environments of {object}"),
                    format!("Saved the environments of {object}"),
                ),
                "Save change",
                "saved settings".into(),
                "To go back, change them back.",
            ),
            ("config", _) => (
                say(
                    format!("Change the settings of {object}"),
                    format!("Changing the settings of {object}"),
                    format!("Saved the settings of {object}"),
                ),
                "Save change",
                "saved settings".into(),
                "To go back, change it back.",
            ),
            ("keys", _) => (
                say(
                    format!("Share the secrets of {object} now"),
                    format!("Sharing the secrets of {object}"),
                    format!("Shared the secrets of {object}"),
                ),
                "Sync now",
                "the secrets of this host and of the servers it shares them with".into(),
                NO_WAY_BACK,
            ),
            _ => (
                say(
                    format!("Change {object}"),
                    format!("Changing {object}"),
                    format!("Changed {object}"),
                ),
                "Confirm change",
                this.into(),
                NO_WAY_BACK,
            ),
        };
        let preset = match (command, &words[..]) {
            ("init", ["--profile", name, ..]) => Some((*name).to_owned()),
            _ => None,
        };
        Self {
            title,
            doing,
            done,
            confirm,
            changes,
            preset,
            way_back,
            host: place.host.into(),
        }
    }

    /// The title within a sentence, to follow "to".
    pub fn purpose(&self) -> String {
        let mut rest = self.title.chars();
        let first = rest.next().map(|first| first.to_lowercase().to_string());
        format!("{}{}", first.unwrap_or_default(), rest.as_str())
    }

    /// A saved note has the command alone, so its title says only what is true of every use of it.
    pub fn noted(command: &str, place: Place<'_>) -> Self {
        let mut task = Self::new(command, &[], place);
        let object = object(place);
        task.title = match command {
            "init" => format!("Create {object} or apply its settings"),
            "provision" => format!("Set up an environment in {object}"),
            "config" => format!("A change of the settings of {object}"),
            _ => return task,
        };
        task
    }

    /// Whether it can be undone, as the host says it, with the way that Veranda has for it. The
    /// second text warns: about what is final, and about what the host does not say or Veranda
    /// does not know. The latter is never told as a fact.
    pub fn undo(&self, recovery: Option<&PlanRecovery>) -> (String, Option<&'static str>) {
        let undo = match recovery {
            Some(PlanRecovery::NotNeeded) => return ("There is nothing to undo.".into(), None),
            Some(PlanRecovery::Reversible) => "Yes.",
            Some(PlanRecovery::Recreatable) => "Not itself, but what is lost can be made again.",
            Some(PlanRecovery::Irreversible) => {
                return ("No.".into(), Some("This cannot be undone."))
            }
            Some(PlanRecovery::Unknown(_)) | None => {
                return (
                    "Subyard does not say.".into(),
                    Some("Subyard does not say whether this can be undone."),
                )
            }
        };
        (format!("{undo} {}", self.way_back), None)
    }
}

fn object(place: Place<'_>) -> String {
    match place.yard {
        Some(yard) => format!("yard {yard} {}", on(place.host)),
        None if place.host == crate::wording::names::LOCAL => "this computer".into(),
        None => place.host.to_owned(),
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
        NO_WAY_BACK,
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
    fn whether_it_can_be_undone_is_what_the_host_says() {
        let stop = task("stop", &[], Some("web"), false);
        let undo = |recovery: Option<&str>| {
            let recovery = recovery.map(|word| PlanRecovery::from(word.to_owned()));
            stop.undo(recovery.as_ref())
        };
        let yes = "Yes. To go back, start it again.";
        assert_eq!(undo(Some("reversible")), (yes.into(), None));
        let nothing = "There is nothing to undo.";
        assert_eq!(undo(Some("not-needed")), (nothing.into(), None));
        assert!(undo(Some("recreatable")).0.starts_with("Not itself, but"));
        assert_eq!(
            undo(Some("irreversible")),
            ("No.".into(), Some("This cannot be undone."))
        );
        for unknown in [None, Some("later")] {
            let worst = "Subyard does not say whether this can be undone.";
            assert_eq!(undo(unknown), ("Subyard does not say.".into(), Some(worst)));
        }
    }

    #[test]
    fn a_saved_note_claims_nothing_that_its_command_does_not_say() {
        let title = |command: &str, yard| {
            let host = "atlas";
            let new = false;
            Task::noted(command, Place { host, yard, new }).title
        };
        let yard = Some("web");
        assert_eq!(title("start", yard), "Start yard web on atlas");
        assert_eq!(
            title("init", yard),
            "Create yard web on atlas or apply its settings"
        );
        assert_eq!(
            title("provision", yard),
            "Set up an environment in yard web on atlas"
        );
        assert_eq!(title("config", None), "A change of the settings of atlas");
        assert_eq!(title("keys", None), "Share the secrets of atlas now");
    }
}
