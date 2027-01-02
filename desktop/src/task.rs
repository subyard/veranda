//! What an operation is called, and what Veranda knows about each kind of it. The host only
//! names a command.
use crate::secret::environment;
use crate::wording::on;
use veranda_lib::actions::{Action, GitAddress, ToolId};
use veranda_lib::profile_setup::GIT_MODE;
use veranda_lib::protocol::PlanRecovery;

const NO_WAY_BACK: &str = "Veranda has no button for going back.";
/// The button for what Veranda has no words for.
const OTHER: &str = "Confirm change";
pub const LASTING: &str = "This cannot be undone.";
/// Subyard refuses to end a yard that is in use, even from another computer.
const DISCONNECT: &str = "Disconnect Herdr, VS Code and terminals from this yard first, on every computer that uses it. Subyard stops no yard that is in use.";

/// The same after Subyard refused it.
pub fn in_use(yard: &str, host: &str) -> String {
    format!(
        "Something is still connected to yard {yard} {}, from this computer or another one. Disconnect the yard in Herdr, and close the VS Code windows and the terminals that are open in it. Then try again.",
        on(host)
    )
}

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
    pub confirm: String,
    /// What a plan of this kind changes.
    pub changes: String,
    /// What the user chose for a new yard to start from.
    pub preset: Option<String>,
    /// What has to be done before it can work.
    pub first: Option<&'static str>,
    /// How Veranda leads back, if the host says that there is a way.
    way_back: &'static str,
    /// It only brings something new.
    adds: bool,
    /// The host that the plan comes from.
    pub host: String,
}

/// "Replace a secret on atlas" in every tense.
fn replaced(secret: &str, host: &str) -> (String, String, String) {
    let say = |verb: &str| format!("{verb} {secret} {}", on(host));
    (say("Replace"), say("Replacing"), say("Replaced"))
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
        let ((mut title, mut doing, mut done), confirm, changes, way_back) = match (command, &words[..]) {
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
            ("cleanup", ["--soft"]) => (
                say(
                    format!("Clean up {object}"),
                    format!("Cleaning up {object}"),
                    format!("Cleaned up {object}"),
                ),
                "Clean up",
                "caches in this yard".into(),
                NO_WAY_BACK,
            ),
            ("cleanup", ["--hard"]) => (
                say(
                    format!("Rebuild {object}"),
                    format!("Rebuilding {object}"),
                    format!("Rebuilt {object}"),
                ),
                "Rebuild yard",
                this.into(),
                NO_WAY_BACK,
            ),
            ("teardown", words) => removal(&object, place.host, words),
            ("update", _) => (
                say(
                    format!("Update Subyard {}", on(place.host)),
                    format!("Updating Subyard {}", on(place.host)),
                    format!("Updated Subyard {}", on(place.host)),
                ),
                "Update Subyard",
                "Subyard and its saved settings on this host".into(),
                NO_WAY_BACK,
            ),
            ("migrate", _) => (
                say(
                    format!("Finish the update of Subyard {}", on(place.host)),
                    format!("Finishing the update of Subyard {}", on(place.host)),
                    format!("Finished the update of Subyard {}", on(place.host)),
                ),
                "Finish update",
                "saved settings of this host".into(),
                NO_WAY_BACK,
            ),
            ("clone", [address, rest @ ..]) => {
                // Without a name Subyard chooses one, which only its inventory tells.
                let project = match (rest.first(), GitAddress::parse(address)) {
                    (Some(name), _) => format!("project {name}"),
                    (None, Ok(address)) => format!("the project from {}", address.as_str()),
                    (None, Err(_)) => "a project".into(),
                };
                (
                    say(
                        format!("Add {project} to {object}"),
                        format!("Adding {project} to {object}"),
                        format!("Added {project} to {object}"),
                    ),
                    "Add project",
                    this.into(),
                    "To go back, remove the project from the yard.",
                )
            }
            ("remove", [name]) => (
                say(
                    format!("Remove project {name} from {object}"),
                    format!("Removing project {name} from {object}"),
                    format!("Removed project {name} from {object}"),
                ),
                "Remove project",
                this.into(),
                // A folder that is used in place cannot be added from here.
                NO_WAY_BACK,
            ),
            (app, ["down"]) => {
                let name = ToolId::parse(app).map_or("the app".into(), |id| id.name());
                (
                    say(
                        format!("Turn off {name} in {object}"),
                        format!("Turning off {name} in {object}"),
                        format!("Turned off {name} in {object}"),
                    ),
                    "Turn off",
                    this.into(),
                    "You can turn the app on again, but ended sessions cannot be restored.",
                )
            }
            ("integration", [turn @ ("enable" | "disable"), id]) => {
                let tool = ToolId::parse(id).map_or("a tool".into(), |tool| tool.name());
                let on = *turn == "enable";
                let word = if on { "on" } else { "off" };
                (
                    say(
                        format!("Turn {word} {tool} in {object}"),
                        format!("Turning {word} {tool} in {object}"),
                        format!("Turned {word} {tool} in {object}"),
                    ),
                    if on { "Turn on" } else { "Turn off" },
                    this.into(),
                    if on {
                        "To go back, turn it off again."
                    } else {
                        "To go back, turn it on again."
                    },
                )
            }
            ("ssh-agent", ["lock"]) => (
                say(
                    format!("End the temporary key access to {object}"),
                    format!("Ending the temporary key access to {object}"),
                    format!("Ended the temporary key access to {object}"),
                ),
                "End key access",
                this.into(),
                NO_WAY_BACK,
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
            ("config", ["set", GIT_MODE, value, ..]) => {
                let turn = if *value == "off" { "off" } else { "on" };
                (
                    say(
                        format!("Turn {turn} GitHub for Git in {object}"),
                        format!("Turning {turn} GitHub for Git in {object}"),
                        format!("Saved the choice for Git in {object}"),
                    ),
                    if *value == "off" { "Turn off" } else { "Turn on" },
                    "saved settings".into(),
                    "To go back, use the switch again.",
                )
            }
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
            ("keys", ["add", name, ..]) => (
                say(
                    format!("Add secret {name} {}", on(place.host)),
                    format!("Adding secret {name} {}", on(place.host)),
                    format!("Added secret {name} {}", on(place.host)),
                ),
                "Enter value…",
                "the secrets of this host and of the servers it shares them with".into(),
                NO_WAY_BACK,
            ),
            // The request has only an ID, so the plan and the dialog name it.
            ("keys", ["rotate", ..]) => (
                replaced("a secret", place.host),
                "Enter value…",
                "the secrets of this host and of the servers it shares them with".into(),
                NO_WAY_BACK,
            ),
            ("keys", ["materialize", ..]) => (
                say(
                    format!("Put stored secrets in use {}", on(place.host)),
                    format!("Putting stored secrets in use {}", on(place.host)),
                    format!("Stored secrets are in use {}", on(place.host)),
                ),
                "Put in use",
                "what uses stored secrets on this host".into(),
                NO_WAY_BACK,
            ),
            ("profile", ["setup", profile, "--field", ..]) => {
                let name = environment(profile);
                (
                    say(
                        format!("Connect {name} {}", on(place.host)),
                        format!("Connecting {name} {}", on(place.host)),
                        format!("Connected {name} {}", on(place.host)),
                    ),
                    "Enter value…",
                    "the secrets of this host and of the servers it shares them with".into(),
                    NO_WAY_BACK,
                )
            }
            ("profile", ["enable", profile]) => {
                let name = environment(profile);
                (
                    say(
                        format!("Set up {object} for {name}"),
                        format!("Setting up {object} for {name}"),
                        format!("Set up {object} for {name}"),
                    ),
                    "Set up",
                    this.into(),
                    "To go back, turn the environment off in Environments.",
                )
            }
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
                OTHER,
                this.into(),
                NO_WAY_BACK,
            ),
        };
        // A repair can ask for what no control of the window does.
        let named = Action::of_request(command, arguments);
        if let Some(action) = named.as_ref().filter(|_| confirm == OTHER) {
            title = format!("{}: {object}", action.button());
            doing = title.clone();
            done = match (command, words.as_slice()) {
                (profile @ ("herdr" | "orca"), ["up"]) => {
                    let name = crate::wording::app(Some(profile));
                    format!("Turned on {name} in {object}")
                }
                _ => title.clone(),
            };
        }
        let preset = match (command, &words[..]) {
            ("init", ["--profile", name, ..]) => Some((*name).to_owned()),
            _ => None,
        };
        Self {
            title,
            doing,
            done,
            confirm: named
                .filter(|_| confirm == OTHER || command == "integration")
                .map_or_else(|| confirm.to_owned(), |action| action.button()),
            changes,
            preset,
            first: (command == "stop" || ends(command, &words)).then_some(DISCONNECT),
            way_back,
            adds: command == "clone",
            host: place.host.into(),
        }
    }

    /// The request to replace a secret has only its ID. Its plan tells the name.
    pub fn name_replaced(&mut self, name: &str) {
        let secret = format!("secret {name}");
        (self.title, self.doing, self.done) = replaced(&secret, &self.host);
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
            "clone" => format!("Add a project to {object}"),
            "remove" => format!("Remove a project from {object}"),
            "integration" => format!("Turn a coding tool on or off in {object}"),
            "cleanup" => format!("Clean up or rebuild {object}"),
            "keys" => format!("A change of the secrets of {object}"),
            "profile" => format!("Connect or set up an environment of {object}"),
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
            // Nothing is lost with what is only added.
            Some(PlanRecovery::Recreatable) if self.adds => "Yes.",
            Some(PlanRecovery::Recreatable) => "Not itself, but what is lost can be made again.",
            Some(PlanRecovery::Irreversible) => return ("No.".into(), Some(LASTING)),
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

/// The yard does not run any more after it.
fn ends(command: &str, words: &[&str]) -> bool {
    command == "teardown" || (command == "cleanup" && words == ["--hard"])
}

fn removal(object: &str, host: &str, words: &[&str]) -> Words {
    let (what, changes) = match words {
        ["--full"] => (
            format!("{object} and Subyard itself"),
            "this yard and Subyard on this host",
        ),
        ["--keep-data"] => (format!("{object} and keep its data"), "this yard"),
        _ => (object.to_owned(), "this yard"),
    };
    let done = match words {
        ["--full"] => format!("Removed {object}, and Subyard {}", on(host)),
        ["--keep-data"] => format!("Removed {object} and kept its data"),
        _ => format!("Removed {object}"),
    };
    (
        (format!("Remove {what}"), format!("Removing {what}"), done),
        "Remove yard",
        changes.into(),
        NO_WAY_BACK,
    )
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
    fn confirmed_app_changes_name_the_result() {
        for (command, verb, done) in [
            ("herdr", "down", "Turned off Herdr in yard web on atlas"),
            ("orca", "up", "Turned on Orca in yard web on atlas"),
        ] {
            assert_eq!(task(command, &[verb], Some("web"), false).done, done);
        }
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
            (
                "clone",
                &["https://example.org/team/shop.git"],
                yard,
                false,
                "Add the project from https://example.org/team/shop.git to yard web on atlas",
                "Add project",
            ),
            (
                "clone",
                &["git@example.org:team/shop.git", "store"],
                yard,
                false,
                "Add project store to yard web on atlas",
                "Add project",
            ),
            (
                "remove",
                &["shop"],
                yard,
                false,
                "Remove project shop from yard web on atlas",
                "Remove project",
            ),
            (
                "integration",
                &["enable", "claude"],
                yard,
                false,
                "Turn on Claude Code in yard web on atlas",
                "Turn on Claude Code",
            ),
            (
                "integration",
                &["disable", "codex"],
                yard,
                false,
                "Turn off Codex in yard web on atlas",
                "Turn off Codex",
            ),
            (
                "update",
                &[],
                None,
                false,
                "Update Subyard on atlas",
                "Update Subyard",
            ),
            (
                "migrate",
                &[],
                None,
                false,
                "Finish the update of Subyard on atlas",
                "Finish update",
            ),
            (
                "cleanup",
                &["--soft"],
                yard,
                false,
                "Clean up yard web on atlas",
                "Clean up",
            ),
            (
                "teardown",
                &[],
                yard,
                false,
                "Remove yard web on atlas",
                "Remove yard",
            ),
            (
                "ssh-agent",
                &["lock"],
                yard,
                false,
                "End the temporary key access to yard web on atlas",
                "End key access",
            ),
            (
                "config",
                &["sync", "pull", "--set-aside"],
                None,
                false,
                "Take the shared version on atlas",
                "Take the shared version",
            ),
            // A repair that no control of the window asks for.
            (
                "herdr",
                &["restart"],
                yard,
                false,
                "Restart Herdr: yard web on atlas",
                "Restart Herdr",
            ),
            (
                "herdr",
                &["later"],
                yard,
                false,
                "Change yard web on atlas",
                "Confirm change",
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
            assert_eq!((&*task.title, &*task.confirm), (title, confirm));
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
        // Nothing is lost with a project that was only added.
        let add = task("clone", &["https://example.org/a.git"], Some("web"), false);
        let added = add.undo(Some(&PlanRecovery::from("recreatable".to_owned())));
        let back = "Yes. To go back, remove the project from the yard.";
        assert_eq!(added, (back.into(), None));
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
    fn what_ends_a_yard_says_first_that_nothing_may_be_connected_to_it() {
        for (command, arguments, said) in [
            ("stop", &[][..], true),
            ("teardown", &[], true),
            ("teardown", &["--full"], true),
            ("cleanup", &["--hard"], true),
            ("cleanup", &["--soft"], false),
            ("start", &[], false),
        ] {
            let first = task(command, arguments, Some("web"), false).first;
            assert_eq!(first.is_some(), said, "{command}");
            assert!(first.is_none_or(|first| first.contains("Herdr")));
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
        assert_eq!(title("keys", None), "A change of the secrets of atlas");
        assert_eq!(
            title("cleanup", yard),
            "Clean up or rebuild yard web on atlas"
        );
        assert_eq!(title("clone", yard), "Add a project to yard web on atlas");
        assert_eq!(title("teardown", yard), "Remove yard web on atlas");
    }
}
