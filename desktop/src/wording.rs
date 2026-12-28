//! The sentences of the window, and the names that tests drive it by. Words of the engine are
//! turned into words of the user here and nowhere else.
use veranda_lib::client::{Fact, Setting};
use veranda_lib::local_fleet::{LocalYard, NativeError};
use veranda_lib::protocol::ProjectMode;
use veranda_lib::readiness::Finding;
use veranda_lib::words;

/// Accessible names. The lanes in `dev/e2e/` and `desktop/` look for them.
pub mod names {
    pub const NAVIGATOR: &str = "Navigator";
    pub const REFRESH: &str = "Refresh";
    pub const CONNECT: &str = "Connect a server";
    pub const MORE: &str = "More actions";
    pub const MENU: &str = "Main menu";
    pub const FILTER: &str = "Filter yards";
    pub const LOCAL: &str = "This computer";
    pub const ALL: &str = "Hosts and yards";
    pub const SEARCH: &str = "Search";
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
            _ => (label.into(), words::plain(value)),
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

/// The title of a setting: what Subyard says about it, or its name in words. The settings of
/// coding tools say the same for each tool.
pub fn setting(setting: &Setting) -> String {
    let summary = setting.summary().map(str::trim).unwrap_or_default();
    let title = match summary {
        "" => return named(setting.name()),
        _ => words::plain(summary),
    };
    match words::tool(setting.name()) {
        Some(tool) => format!("{title} ({tool})"),
        None => title,
    }
}
/// The title of a setting that only its name tells.
pub fn named(name: &str) -> String {
    words::capital(&words::setting(name))
}

/// A text of Subyard that has no words of Veranda. It is marked as such.
pub fn said(text: &str) -> String {
    format!("Subyard says: “{}”", words::plain(text.trim()))
}

/// What went wrong: for the user, and with advanced details also the code and what Subyard sent.
pub fn trouble(error: &NativeError, advanced: bool) -> String {
    let mut text = error.plain();
    for (label, value) in raw(error).into_iter().filter(|_| advanced) {
        text.push_str(&format!("\n{label}: {value}"));
    }
    text
}
/// The advanced details of a failure.
pub fn raw(error: &NativeError) -> Vec<(String, String)> {
    let mut facts = vec![("Error code".to_owned(), error.code.clone())];
    if error.unavailable.is_some() {
        facts.push(("Message".into(), error.message.clone()));
    }
    if let Some(refusals) = &error.refusals {
        facts.push(("Words of Subyard".into(), refusals.lines().join("\n")));
    }
    facts
}

/// Texts of plans that Subyard 0.43.0 sends, and what they mean for the user. A star stands for
/// what differs, and `{0}` for the first of them. A text that is not here as a whole is shown in
/// the words of Subyard, so a new one never passes for a known one.
const CONSEQUENCES: &[(&str, &str)] = &[
    (
        "set * in persistent * settings; * takes effect with the next command",
        "Saves “{0}” for this {1}. It takes effect at once.",
    ),
    (
        "set * in persistent * settings; * takes effect after yard init of *; until then a running yard keeps the old value",
        "Saves “{0}” for this {1}. A running yard keeps the old value until “Apply settings”.",
    ),
    (
        "unset * in persistent * settings",
        "Resets “{0}” for this {1}.",
    ),
    (
        "unset * in persistent * settings; * takes effect with the next command",
        "Resets “{0}” for this {1}. It takes effect at once.",
    ),
    (
        "unset * in persistent * settings; * takes effect after yard init of *; until then a running yard keeps the old value",
        "Resets “{0}” for this {1}. A running yard keeps the old value until “Apply settings”.",
    ),
    ("save yard profile selection", "Saves which environments the yard has."),
    ("start yard instance", "Starts the yard."),
    ("start Incus instance * in project *", "Starts the yard."),
    (
        "verify the host route before and after the start",
        "Checks the network of the host before and after the start.",
    ),
    (
        "record desired power as running only after the safety checks pass",
        "Keeps the yard on from then on, if the safety checks pass.",
    ),
    ("stop yard instance", "Stops the yard."),
    ("enable profile *", "Turns on the environment {0}."),
    ("provision profile *", "Sets up the environment {0}."),
    (
        "temporarily start the yard if required and restore its desired power",
        "Starts the yard for this if it is off, and leaves it afterwards as it should be.",
    ),
    (
        "Install or upgrade Incus, initialize storage and grant the operator native socket access; storage pool *; operator UID *; if the owned * bridge has its IPv4 filter on, turn it off inside a user namespace, briefly interrupting networking of running yards on that bridge",
        "Installs or updates Incus, which runs the yards. The network of running yards can drop for a moment.",
    ),
    (
        "Install or upgrade Incus, initialize storage and grant the operator native socket access; storage pool *; operator UID *; if the owned * bridge has its IPv4 filter on, turn it off inside a user namespace, briefly interrupting networking of running yards on that bridge; install the missing packages *",
        "Installs or updates Incus, which runs the yards, and the missing packages {3}. The network of running yards can drop for a moment.",
    ),
    ("record owner HostID *", "Gives this host the lasting name {0}."),
    ("Create the Incus project *", "Prepares the host for yards."),
    (
        "host NetworkManager and route safety; bridge DHCP/DNS and forwarding rules if UFW is active; native policy lock access for operator UID *; with NetworkManager active, the first init or a migration without evidence needs one host reboot; a soft reboot does not count (the host boot ID must change)",
        "Adjusts the network and the firewall of the host for yards. A host with NetworkManager may have to be restarted once.",
    ),
    (
        "Reconcile same-host yard network policy (may restart affected running yards when isolation is enabled)",
        "Applies the network rules between the yards of this host. Running yards may restart.",
    ),
    (
        "Reconcile same-host yard network policy (may restart affected running yards when isolation is enabled); if the host is then without a saved network policy or any Incus instance, enable yard network isolation, as yard init does on a new host",
        "Applies the network rules between the yards of this host. Running yards may restart. On a new host the yards are separated from each other.",
    ),
    (
        "Import desired-power state for registered local yards",
        "Notes which yards of this host should run.",
    ),
    ("Create the yard instance (+ /srv volume)", "Creates the yard and its storage."),
    (
        "Create host dirs under * and mount them",
        "Creates folders of the yard on the host under {0}.",
    ),
    (
        "Provision the yard. If the developer sandbox needs AppArmor policy or the yard's managed policy needs repair, load the two distribution Bubblewrap AppArmor profiles and enable their boot loader as needed",
        "Installs the tools of the yard. The security rules of the host for them are loaded if they are needed.",
    ),
    ("Keep the nested VM test backend disabled", "Leaves test machines off."),
    ("Set up SSH access into the yard", "Sets up SSH access to the yard."),
    ("Reconcile profile owner services", "Sets up what the environments need on the host."),
    (
        "Reconcile in-yard git config and bind-worktree trust",
        "Sets up Git in the yard.",
    ),
    (
        "Persist desired yard power and install host boot reconciliation",
        "Starts the yard together with its host, if it should run.",
    ),
    (
        "restore and commit the configured desired yard power state",
        "Leaves the yard running or stopped, as it should be.",
    ),
    (
        "Initialize the encrypted credential ledger and sync timer",
        "Prepares the encrypted store for secrets.",
    ),
    ("Validate host-boundary security invariants", "Checks that the yard is separated from its host."),
    (
        "Refresh installed profile runtimes before running project hooks",
        "Updates the installed parts of the environments.",
    ),
    (
        "refresh installed profile runtime *",
        "Updates the installed parts of the environments.",
    ),
    (
        "retry installed project hooks once for active resources",
        "Tells the environments about the projects of the yard.",
    ),
];

/// What a plan does, in words for the user where there are some.
pub fn consequence(text: &str) -> String {
    let text = text.trim();
    let known = CONSEQUENCES.iter().find_map(|(pattern, plain)| {
        let values = stars(pattern, text)?;
        let mut out = (*plain).to_owned();
        for (index, value) in values.iter().enumerate() {
            let value = match words::is_setting(value) {
                true => named(value),
                false => (*value).to_owned(),
            };
            out = out.replace(&format!("{{{index}}}"), &value);
        }
        Some(out)
    });
    known.unwrap_or_else(|| said(text))
}
/// What stands in a text at the stars of a pattern, if the rest is the same. No value is empty or
/// contains what separates the parts of a text.
fn stars<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = pattern.split('*');
    let mut rest = text.strip_prefix(parts.next()?)?;
    let mut values = vec![];
    for part in parts {
        let end = match part {
            "" => rest.len(),
            _ => rest.find(part)?,
        };
        let (value, after) = rest.split_at(end);
        if value.is_empty() || value.contains(';') {
            return None;
        }
        values.push(value);
        rest = &after[part.len()..];
    }
    rest.is_empty().then_some(values)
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
    fn a_known_text_of_a_plan_becomes_a_sentence_and_any_other_is_marked() {
        for (text, plain) in [
            // As Subyard 0.43.0 sends them.
            (
                "set SSH_PORT in persistent yard settings; SSH_PORT takes effect with the next command",
                "Saves “SSH port” for this yard. It takes effect at once.",
            ),
            (
                "set ENVIRONMENT_PROFILES_ADD in persistent host settings; ENVIRONMENT_PROFILES_ADD takes effect after yard init of default; until then a running yard keeps the old value",
                "Saves “Environment profiles add” for this host. A running yard keeps the old value until “Apply settings”.",
            ),
            ("save yard profile selection", "Saves which environments the yard has."),
            ("start Incus instance yard in project subyard", "Starts the yard."),
            ("enable profile android", "Turns on the environment android."),
            ("record owner HostID atlas", "Gives this host the lasting name atlas."),
            // Whatever is added to a known text is not left out.
            (
                "record owner HostID atlas; erase the disk",
                "Subyard says: “record owner HostID atlas; erase the disk”",
            ),
            (
                "Set up SSH access into the yard and open port 22",
                "Subyard says: “Set up SSH access into the yard and open port 22”",
            ),
            ("enable profile ", "Subyard says: “enable profile”"),
            (
                "write HOST_LINKS, then run yard keys sync",
                "Subyard says: “write ‘host links’, then run a Subyard command”",
            ),
        ] {
            assert_eq!(consequence(text), plain);
        }
        for (pattern, plain) in CONSEQUENCES {
            let shown = consequence(&pattern.replace('*', "x"));
            assert!(
                !shown.contains(['{', '*']) && !shown.starts_with("Subyard"),
                "{plain}"
            );
        }
    }

    #[test]
    fn a_setting_is_called_by_what_it_is_and_tools_are_told_apart() {
        let title = |name: &str, summary: serde_json::Value| {
            let fixture = include_str!("../../contract/yard-rpc/v1/fixtures/settings-list.json");
            let fixture: serde_json::Value = serde_json::from_str(fixture).unwrap();
            let mut raw = fixture["result"]["settings"][0].clone();
            raw["name"] = name.into();
            raw["summary"] = summary;
            setting(&serde_json::from_value(raw).unwrap())
        };
        assert_eq!(title("SSH_PORT", "Port for SSH".into()), "Port for SSH");
        assert_eq!(
            title("X_Y", "Image to use when YARD_IMAGE is missing".into()),
            "Image to use when ‘yard image’ is missing"
        );
        assert_eq!(title("YARD_IMAGE", " ".into()), "Yard image");
        assert_eq!(title("YARD_IMAGE", serde_json::Value::Null), "Yard image");
        assert_eq!(
            title("AGENT_codex_CHECK", "Command that checks it".into()),
            "Command that checks it (Codex)"
        );
    }

    #[test]
    fn a_failure_has_its_code_only_among_the_advanced_details() {
        let mut error = NativeError::new("later_code", "It did not work.");
        assert_eq!(trouble(&error, false), "It did not work.");
        assert_eq!(
            trouble(&error, true),
            "It did not work.\nError code: later_code"
        );
        let data = serde_json::json!({"schemaVersion": 1, "refusals": [{"source": "config",
            "code": "x", "text": "HOST_LINKS is old",
            "action": {"verb": "migrate", "command": "yard migrate"}}]});
        error.refusals = veranda_lib::refusals::parse(&data).ok();
        let (plain, advanced) = (trouble(&error, false), trouble(&error, true));
        assert!(plain.contains("‘host links’ is old") && !plain.contains("migrate"));
        assert!(advanced.starts_with(&plain) && advanced.contains("yard migrate"));
        error.unavailable = Some(veranda_lib::functions::Unavailable {
            text: "Needs an update.".into(),
            ..veranda_lib::functions::Subyard::new("0.1.0", 0, vec![])
                .offers(veranda_lib::functions::Function::Settings)
                .unwrap_err()
        });
        assert!(trouble(&error, false).starts_with("Needs an update."));
    }

    /// The sentences in the sources, without tests and without what only advanced details show.
    #[test]
    fn no_sentence_uses_the_words_of_developers() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = vec![];
        let mut open = vec![root.join("client/src"), root.join("desktop/src")];
        while let Some(directory) = open.pop() {
            for entry in std::fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_str().unwrap().to_owned();
                if path.is_dir() {
                    open.push(path);
                // Its messages stand among the advanced details; the page has a text of its own.
                } else if !name.ends_with("_tests.rs") && name != "compatibility.rs" {
                    files.push(path);
                }
            }
        }
        assert!(files.len() > 40);
        let mut found = vec![];
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            // The texts of Subyard stand beside their translation.
            let text = match text.split_once("const CONSEQUENCES") {
                Some((before, after)) => {
                    let after = after.split_once("];").unwrap().1;
                    format!("{before}{after}")
                }
                None => text,
            };
            let text = text.split("\nmod tests {").next().unwrap();
            for sentence in text
                .lines()
                .flat_map(|line| line.split('"').skip(1).step_by(2))
            {
                let whole = sentence.contains(' ')
                    && sentence.starts_with(|c: char| c.is_uppercase())
                    && sentence.trim_end().ends_with(['.', '…', '?']);
                let words = sentence.split(|c: char| !(c.is_alphanumeric() || c == '_'));
                let bad = words.map(str::to_lowercase).any(|word| {
                    matches!(
                        &*word,
                        "owner"
                            | "owners"
                            | "rpc"
                            | "hostid"
                            | "ade"
                            | "integration"
                            | "profile"
                            | "profiles"
                            | "readiness"
                            | "reconcile"
                            | "checkout"
                            | "upstream"
                            | "endpoint"
                            | "pin"
                            | "pinned"
                            | "schema"
                            | "metadata"
                            | "digest"
                            | "htop"
                    )
                });
                if whole && (bad || sentence.contains('`') || words::plain(sentence) != sentence) {
                    found.push(format!("{}: {sentence}", file.display()));
                }
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn lists_and_numbers_read_as_sentences() {
        assert_eq!(plural(1, "yard"), "1 yard");
        assert_eq!(plural(0, "yard"), "0 yards");
        assert_eq!(list(&["a"]), "a");
        assert_eq!(list(&["a", "b", "c"]), "a, b and c");
    }
}
