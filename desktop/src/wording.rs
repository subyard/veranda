//! The sentences of the window, and the names that tests drive it by. Words of the engine are
//! turned into words of the user here and nowhere else.
use veranda_lib::actions::ToolId;
use veranda_lib::client::{Fact, Setting};
use veranda_lib::local_fleet::{LocalYard, NativeError};
use veranda_lib::protocol::ProjectMode;
use veranda_lib::readiness::Finding;
use veranda_lib::words;
pub use veranda_lib::words::said;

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
    pub const SHARED: &str = "Shared settings";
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
            _ => (label.into(), value.into()),
        })
    });
    known.collect()
}

/// The name of an app from the name of its profile.
pub(crate) fn app(profile: Option<&str>) -> String {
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

/// The title of a setting: the same on its page, in plans, in failures and in the search.
pub fn setting(setting: &Setting) -> String {
    named(setting.name())
}
pub fn named(name: &str) -> String {
    words::title(name).0
}
/// What Subyard says about a setting, where its title does not stand for the same.
pub fn described(setting: &Setting) -> Option<String> {
    let summary = setting.summary().map(words::trim)?;
    let known = words::title(setting.name()).1 == Some(summary);
    (!known && !summary.is_empty()).then(|| said(summary))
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
    let words = error.advanced();
    if !words.is_empty() {
        facts.push(("Words of Subyard".into(), words.join("\n")));
    }
    facts
}

/// Texts of plans that Subyard 0.44.0 and 0.45.0 send, and what they mean for the user. A name in
/// braces stands for what differs; `shown` knows what it can be. A text that is not here as a
/// whole is shown in the words of Subyard, so nothing that is added to a known one gets lost.
/// `subyard-texts.tsv` has the texts as they were received.
const CONSEQUENCES: &[(&str, &str)] = &[
    // Settings.
    ("set {setting} in persistent {scope} settings", "Saves “{setting}” for {scope}."),
    ("unset {setting} in persistent {scope} settings", "Resets “{setting}” for {scope}."),
    ("save yard profile selection", "Saves which environments the yard has."),
    // Shared settings.
    (
        "register the approved owner configuration source",
        "Sets the approved repository as the source of the settings of this host.",
    ),
    (
        "install or initialize the prepared private Git checkout",
        "Sets up a private copy of the repository on the host.",
    ),
    (
        "push the initial approved configuration commit without force",
        "Adds the approved first settings to the repository. The history of other hosts is kept; a later value replaces an earlier one.",
    ),
    (
        "push HEAD to exact upstream without force",
        "Adds the changes of this host to the repository. The history of other hosts is kept; a later value replaces an earlier one.",
    ),
    (
        "update versioned configuration manifest metadata",
        "Updates the file that describes the shared settings.",
    ),
    ("add {file}", "Adds a file to the repository: the settings for {file}."),
    ("update {file}", "Updates a file in the repository: the settings for {file}."),
    ("publish managed setting {file}", "Puts into the repository: the settings for {file}."),
    (
        "advance registered checkout to the approved configuration commit",
        "Saves the approved change in the copy of the repository on the host.",
    ),
    (
        "advance registered checkout to the approved configuration commit; {setting} takes effect with the next command",
        "Saves the approved change in the copy of the repository on the host. “{setting}” takes effect with the next action of Subyard.",
    ),
    (
        "advance registered checkout to the approved configuration commit; {setting} takes effect after yard init of {yard}; until then a running yard keeps the old value",
        "Saves the approved change in the copy of the repository on the host. “{setting}” takes effect after “Apply settings” of yard {yard}; until then a running yard keeps the old value.",
    ),
    (
        "remove group/world write permissions from the registered configuration checkout",
        "Takes away the right of the group and of all other accounts on the host to change the copy of the repository.",
    ),
    (
        "fast-forward the registered configuration checkout",
        "Brings the copy of the repository on the host up to date.",
    ),
    (
        "move the registered configuration checkout to the shared version {version}",
        "Switches the copy of the repository on the host to the shared version.",
    ),
    (
        "set aside {left} as set-aside/{date}; nothing is deleted or sent",
        "Puts {left} aside under the name set-aside/{date}. Nothing is deleted or sent.",
    ),
    (
        "describe what this pull means for the yard",
        "Says what the received settings mean for the yard.",
    ),
    (
        "receive commit {version}: set {setting} in {level} settings",
        "Receives a change that saves “{setting}” for {level}.",
    ),
    (
        "receive commit {version}: unset {setting} in {level} settings",
        "Receives a change that resets “{setting}” for {level}.",
    ),
    (
        "receive commit {version} of host {host}: set {setting} in {level} settings",
        "Receives a change made on {host} that saves “{setting}” for {level}.",
    ),
    (
        "receive commit {version} of host {host}: unset {setting} in {level} settings",
        "Receives a change made on {host} that resets “{setting}” for {level}.",
    ),
    (
        "receive {setting} in {scope} settings: {old} -> {new}",
        "Changes “{setting}” for {scope}: {old} → {new}.",
    ),
    (
        "receive {commits}, then save your change: set {setting} in {scope} settings",
        "Receives {commits} first, then saves “{setting}” for {scope}.",
    ),
    (
        "receive {commits}, then save your change: unset {setting} in {scope} settings",
        "Receives {commits} first, then resets “{setting}” for {scope}.",
    ),
    (
        "receive {commits}; they already contain your change",
        "Receives {commits}. What you want to change is already there.",
    ),
    // Start and stop.
    ("start yard instance", "Starts the yard."),
    (
        "start Incus instance {instance} in project {project}",
        "Starts “{instance}” in the project “{project}” of Incus.",
    ),
    (
        "verify the host route before and after the start",
        "Checks the network route of the host before and after the start.",
    ),
    (
        "record desired power as running only after the safety checks pass",
        "Saves that the yard should run, but only after the safety checks pass.",
    ),
    ("stop yard instance", "Stops the yard."),
    (
        "temporarily start the yard if required and restore its desired power",
        "Starts the yard for this if that is needed, and afterwards lets it run or stop as it is set.",
    ),
    // A new yard and its settings.
    (
        "Install or upgrade Incus, initialize storage and grant the operator native socket access; storage pool {pool}; operator UID {uid}",
        "Installs or updates Incus, which runs the yards, and sets up its storage “{pool}”. The account with number {uid} on the host gets full control of Incus, which is close to administrator rights.",
    ),
    ("record owner HostID {host}", "Gives this host the lasting name {host}."),
    ("record owner host ID {host}", "Gives this host the lasting name {host}."),
    (
        "Create the Incus project \"{project}\"",
        "Creates the project “{project}” in Incus.",
    ),
    (
        "host NetworkManager and route safety; bridge DHCP/DNS and forwarding rules if UFW is active; native policy lock access for operator UID {uid}; with NetworkManager active, the first init or a migration without evidence needs one host reboot; a soft reboot does not count (the host boot ID must change)",
        "Protects NetworkManager and the network routes of the host. If the firewall UFW is on, it gets rules for the network of the yards: for addresses, names and forwarding. The account with number {uid} on the host gets access to the lock of the network rules. If NetworkManager is on, the whole computer of the host must be restarted once: at the first setup, or at a migration without proof of an earlier restart. Restarting only the services is not enough.",
    ),
    (
        "Reconcile same-host yard network policy (may restart affected running yards when isolation is enabled)",
        "Applies the network rules between the yards of this host. Running yards that it affects may restart if the separation of the yards is on.",
    ),
    (
        "Reconcile same-host yard network policy (may restart affected running yards when isolation is enabled); if the host is then without a saved network policy or any Incus instance, enable yard network isolation, as yard init does on a new host",
        "Applies the network rules between the yards of this host. Running yards that it affects may restart if the separation of the yards is on. If the host is then without saved network rules or any instance in Incus, the separation of the yards is turned on, as on a new host.",
    ),
    (
        "Import desired-power state for registered local yards",
        "Takes over for the known yards of this host whether they should run.",
    ),
    (
        "Create the yard instance (+ /srv volume)",
        "Creates the yard and its lasting storage for /srv.",
    ),
    (
        "Create the yard instance (+ /srv volume). yard {yard}: starts the stopped yard for this init, then stops it again",
        "Sets up the yard and its lasting storage for /srv. Starts yard {yard} to apply these settings, then stops it again.",
    ),
    (
        "Create host dirs under {path} and mount them",
        "Creates folders on the host under {path} and opens them to the yard.",
    ),
    (
        "Provision the yard. If the developer sandbox needs AppArmor policy or the yard's managed policy needs repair, load the two distribution Bubblewrap AppArmor profiles and enable their boot loader as needed",
        "Installs the tools of the yard. If the sandbox of the developer needs AppArmor rules, or if the rules that Subyard manages for the yard need repair, the two AppArmor profiles for Bubblewrap that the distribution ships are loaded on the host, and their loading at every start of the host is turned on where needed.",
    ),
    ("Keep the nested VM test backend disabled", "Leaves test machines off."),
    ("Set up SSH access into the yard", "Sets up SSH access to the yard."),
    ("Reconcile profile owner services", "Sets up the services on the host that the environments need."),
    (
        "Reconcile in-yard git config and bind-worktree trust",
        "Sets up Git in the yard. Git there trusts the project folders that are used in place.",
    ),
    (
        "Persist desired yard power and install host boot reconciliation",
        "Saves whether the yard should run, and sets up the host to follow this when it starts.",
    ),
    (
        "restore and commit the configured desired yard power state",
        "Leaves the yard running or stopped, as it should be, and saves this.",
    ),
    (
        "Initialize the encrypted credential ledger and sync timer",
        "Prepares the encrypted store for secrets and the timer that syncs it.",
    ),
    (
        "Validate host-boundary security invariants",
        "Checks the security rules between the yard and its host.",
    ),
    (
        "Refresh installed profile runtimes before running project hooks",
        "Updates the installed parts of the environments before their actions for projects run.",
    ),
    ("refresh installed profile runtime {part}", "Updates the installed part for {part}."),
    (
        "retry installed project hooks once for active resources",
        "Runs the installed actions of the environments for projects once more, for what is active.",
    ),
    ("Apply yard extras requested by projects", "Adds to the yard what its projects ask for."),
    (
        "yard {yard}: detaches any attached yx-* device that no selected profile requests (the instance is not readable now)",
        "Takes away every attached device of yard {yard} with a name that starts with “yx-” and that no chosen environment asks for. The yard cannot be read now.",
    ),
    // Environments.
    ("enable profile {profile}", "Turns on the environment {profile}."),
    ("provision profile {profile}", "Sets up the environment {profile}."),
    // Projects.
    (
        "create one independent project copy with the prepared source",
        "The copy in the yard is independent of the original.",
    ),
    (
        "register the verified project copy",
        "Adds the checked copy to the projects of the yard.",
    ),
    (
        "delete the project workspace at its approved path",
        "Deletes the folder of the project in the yard.",
    ),
    (
        "remove project registration after verified cleanup",
        "Takes the project off the list after a check that its files are gone.",
    ),
    (
        "remove project registration after verified cleanup and keep the project workspace",
        "Takes the project off the list and keeps its files.",
    ),
    (
        "remove only the prepared owned project bind device without deleting the host directory",
        "Closes the folder of the host to the yard. The folder itself stays.",
    ),
    // Coding tools.
    (
        "yard {yard}: requested coding integrations [{tools}], effective [{tools}], from shipped defaults (default scope, config/agents.env:{uid})",
        "The coding tools of yard {yard}: {tools}.",
    ),
    (
        "yard {yard}: requested coding integrations [{tools}], effective [{tools}], from local overrides (yard scope, {path}:{uid})",
        "The coding tools of yard {yard}: {tools}.",
    ),
    (
        "yard {yard}: requested environment profiles [{environments}], effective [{environments}], from local overrides (yard scope, {path}:{uid})",
        "The environments of yard {yard}: {environments}.",
    ),
    (
        "yard {yard}: reconcile selected integrations: {tools}",
        "Brings these coding tools of yard {yard} up to date: {tools}.",
    ),
    (
        "yard {yard}: reconcile selected integration packages, configs, links, hooks and services",
        "Brings what these coding tools need in yard {yard} up to date: programs, settings and services.",
    ),
    (
        "store requested integrations for yard {yard}: {tools}",
        "Saves the coding tools of yard {yard}: {tools}.",
    ),
    // Updates.
    (
        "publish immutable release {release}",
        "Puts Subyard {release} on the host.",
    ),
    (
        "activate and verify release {release}",
        "Switches to Subyard {release} and checks it.",
    ),
    (
        "switch the active release",
        "Switches to the new Subyard.",
    ),
    (
        "apply the exact typed migration and release activation plan",
        "Brings the saved settings up to date and switches to the new Subyard.",
    ),
    (
        "canonicalize activation runtime activation.{piece} to converged",
        "Brings {piece} up to date.",
    ),
    (
        "compact completed migration history checkpoint",
        "Shortens the record of earlier updates.",
    ),
    // Cleaning up, recreating and removing.
    (
        "an active build may need a retry",
        "A build that runs now may have to be started again.",
    ),
    (
        "recreate selected environment while restoring registered projects from verified backup",
        "Makes a new yard in its place. Its registered projects are put back from a checked backup.",
    ),
    (
        "absent image {image}",
        "Deletes a system image from which yards are made.",
    ),
    (
        "absent volume {instance}",
        "Deletes the lasting storage of the yard.",
    ),
    (
        "absent instance {instance}",
        "Deletes the yard itself from Incus.",
    ),
    (
        "absent project {instance}",
        "Deletes the project of the yard from Incus.",
    ),
    (
        "absent profile {instance}",
        "Deletes the settings of the yard from Incus.",
    ),
    (
        "remove exact unused yard infrastructure; preserve surviving shared consumers pool {instance}",
        "Removes what was only for this yard. The storage “{instance}” of Incus stays, because it is shared.",
    ),
    (
        "remove exact unused yard infrastructure; preserve surviving shared consumers network {bridge}",
        "Removes what was only for this yard. The network “{bridge}” stays, because it is shared.",
    ),
    (
        "remove exact unused yard infrastructure; preserve surviving shared consumers host-profile {instance}",
        "Removes what was only for this yard. The settings “{instance}” of Incus stay, because they are shared.",
    ),
    (
        "remove the captured selected-yard artifact",
        "Removes a part of this yard from the host.",
    ),
];
/// What Subyard adds to the text of a changed setting, and what stands for it.
const EFFECTS: &[(&str, &str)] = &[
    ("", ""),
    (
        "; {setting} takes effect with the next command",
        " It takes effect with the next action of Subyard.",
    ),
    (
        "; {setting} takes effect after yard init of {yard}; until then a running yard keeps the old value",
        " It takes effect after “Apply settings” of yard {yard}; until then a running yard keeps the old value.",
    ),
];
/// What Subyard adds to the text about Incus.
const INCUS: &[(&str, &str)] = &[
    (
        "; if the owned {bridge} bridge has its IPv4 filter on, turn it off inside a user namespace, briefly interrupting networking of running yards on that bridge",
        " If this host runs inside a user namespace, for example as a container, and the IPv4 filter of the bridge {bridge} of Subyard is on, it is turned off. The network of running yards on that bridge drops for a moment.",
    ),
    (
        "; install the missing packages {packages}",
        " These missing packages are installed: {packages}.",
    ),
];

/// What a plan does, in words for the user where there are some.
pub fn consequence(text: &str) -> String {
    let text = words::trim(text);
    let known = CONSEQUENCES.iter().find_map(|(pattern, plain)| {
        if pattern.contains("{setting}") && !pattern.contains("takes effect") {
            return EFFECTS.iter().find_map(|(more, effect)| {
                told(
                    &format!("{pattern}{more}"),
                    &format!("{plain}{effect}"),
                    text,
                )
            });
        }
        if pattern.contains("{pool}") {
            let (mut pattern, mut plain) = ((*pattern).to_owned(), (*plain).to_owned());
            for (more, effect) in INCUS {
                if text.contains(&more[..more.find('{').unwrap_or(more.len())]) {
                    pattern += more;
                    plain += effect;
                }
            }
            return told(&pattern, &plain, text);
        }
        told(pattern, plain, text)
    });
    known.unwrap_or_else(|| said(text))
}
/// The sentence for a text that is the pattern as a whole, with what differs filled in.
fn told(pattern: &str, plain: &str, text: &str) -> Option<String> {
    let mut out = plain.to_owned();
    let mut found: Vec<(&str, &str)> = vec![];
    let mut parts = pattern.split('{');
    let mut rest = text.strip_prefix(parts.next()?)?;
    for part in parts {
        let (name, after) = part.split_once('}')?;
        let end = match after {
            "" => rest.len(),
            _ => rest.find(after)?,
        };
        let value = &rest[..end];
        // The same name twice is the same thing.
        if found
            .iter()
            .any(|(known, other)| *known == name && *other != value)
        {
            return None;
        }
        out = out.replace(&format!("{{{name}}}"), &shown(name, value)?);
        found.push((name, value));
        rest = &rest[end + after.len()..];
    }
    rest.is_empty().then_some(out)
}
/// How what differs in a text is shown. Nothing, if it is not what is expected there: one name,
/// one path or one number.
fn shown(kind: &str, value: &str) -> Option<String> {
    let short = |most: usize| !value.is_empty() && value.len() <= most;
    let number = |value: &str| {
        value.len() <= 9 && value.bytes().all(|b| b.is_ascii_digit()) && !value.is_empty()
    };
    let name = |value: &str, also: &str| {
        // Capitals alone are how settings are named.
        value.starts_with(|c: char| c.is_ascii_alphanumeric())
            && value.contains(|c: char| c.is_ascii_lowercase())
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || also.contains(c))
    };
    // A name that is a number of the machine tells the user nothing and stands in the quotation.
    let identifier = |value: &str| {
        value
            .split(['-', '.'])
            .any(|part| part.len() > 6 && part.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    let plain = match kind {
        "setting" if words::title(value).1.is_some() => named(value),
        "scope" => match value {
            "yard" => "this yard".into(),
            "host" => "this host".into(),
            "shared" => SHARED.into(),
            _ => return None,
        },
        // The change of another host is about that one.
        "level" => match value {
            "yard" => "one yard".into(),
            "host" => "one host".into(),
            "shared" => SHARED.into(),
            _ => return None,
        },
        "yard" | "host" | "instance" | "project" | "pool" | "bridge" | "profile"
            if short(64) && name(value, "-.") && !identifier(value) =>
        {
            value.into()
        }
        "uid" if number(value) => value.into(),
        // Which one it is says nothing to the user.
        "image" if value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()) => {
            value.into()
        }
        "release" => {
            let (version, build) = value.split_once('-')?;
            let numbers: Vec<_> = version.split('.').collect();
            let known = numbers.len() == 3 && numbers.iter().all(|part| number(part));
            (known && build.len() == 12 && build.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| version.into())?
        }
        "tools" | "environments" if value.is_empty() => "none".into(),
        "tools" | "environments" if short(200) => {
            let names = value.split(' ');
            let names = names.map(|id| {
                Some(if kind == "tools" {
                    tool(id)?
                } else {
                    shown("profile", id)?
                })
            });
            let names: Vec<_> = names.collect::<Option<_>>()?;
            list(&names.iter().map(String::as_str).collect::<Vec<_>>())
        }
        "piece" => match value {
            "materialized-config" => "the settings in use",
            "core-guest-runtime" => "what Subyard runs in the yards",
            "host-power" => "the start of the yards with the host",
            _ => return None,
        }
        .into(),
        "path" if short(200) && value.starts_with('/') && name(&value[1..], "-_./") => value.into(),
        "version" if (7..=64).contains(&value.len()) => value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            .then(|| value.into())?,
        "date" if short(20) && number(&value.replace('-', "")) => value.into(),
        "commits" | "left" => {
            let (count, what) = value.split_once(' ')?;
            let one = match (kind, what.strip_suffix('s').unwrap_or(what)) {
                ("commits", "commit") => "earlier change",
                ("left", "local commit") => "change of this host",
                ("left", "uncommitted file") => "changed file of this host",
                _ => return None,
            };
            let several = count != "1";
            if !number(count) || several != what.ends_with('s') {
                return None;
            }
            match (several, one.split_once(" of ")) {
                (true, Some((one, rest))) => format!("{count} {one}s of {rest}"),
                (true, None) => format!("{count} {one}s"),
                _ => format!("{count} {one}"),
            }
        }
        "file" => match value {
            ".sync/settings/config.env" => "this host".into(),
            ".sync/settings/overrides/shared/config.env" => SHARED.into(),
            _ => {
                let yard = value.strip_prefix(".sync/settings/yards/")?;
                let yard = yard.strip_suffix("/config.env")?;
                format!("yard {}", shown("yard", yard)?)
            }
        },
        "old" | "new" if value == "not set" => value.into(),
        "old" | "new" if short(200) => match serde_json::from_str::<String>(value).ok()? {
            value if value.is_empty() => "empty".into(),
            value if value.contains(|c: char| c.is_control() || "{}".contains(c)) => return None,
            value => format!("“{}”", value.replace(['“', '”'], "\"")),
        },
        "part" => match value {
            "git-fetch-runtime" => "fetching with Git",
            "github-runtime" => "access to GitHub",
            "herdr-runtime" => "Herdr",
            "orca-runtime" => "Orca",
            "telemetry-runtime" => "usage records",
            "test-vms-client-runtime" => "test machines",
            _ => return None,
        }
        .into(),
        "packages" => {
            let names: Vec<_> = value.split(", ").collect();
            if !names.iter().all(|name| PACKAGES.contains(name)) {
                return None;
            }
            list(&names)
        }
        _ => return None,
    };
    Some(plain)
}
/// The name of a coding tool of Subyard. A word that is not one is more than a list of tools.
fn tool(id: &str) -> Option<String> {
    let known = ["claude", "codex", "opencode", "pi"].contains(&id);
    known.then(|| ToolId::parse(id).ok())?.map(|id| id.name())
}
/// Whom a shared setting is for.
pub const SHARED: &str = "all hosts that share these settings";
/// What Subyard installs on a host when it is missing.
const PACKAGES: &[&str] = &[
    "acl",
    "conntrack",
    "curl",
    "git",
    "incus",
    "jq",
    "nftables",
    "qemu-system-x86",
];

#[cfg(test)]
#[path = "detector_tests.rs"]
mod detector;

#[cfg(test)]
mod tests {
    use super::*;

    /// The texts of `subyard-texts.tsv`, each with the sentence for it if there is one.
    fn texts() -> Vec<(&'static str, Option<&'static str>)> {
        let lines = include_str!("subyard-texts.tsv").lines();
        let lines = lines.filter(|line| !line.starts_with('#') && !line.is_empty());
        lines
            .map(|line| match line.split_once('\t') {
                Some((text, plain)) => (text, Some(plain)),
                None => (line, None),
            })
            .collect()
    }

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
    fn every_received_text_is_translated_as_a_whole_or_shown_word_for_word() {
        let texts = texts();
        assert!(texts.len() > 150);
        for (text, plain) in &texts {
            let shown = consequence(text);
            match plain {
                Some(plain) => assert_eq!(shown, *plain, "{text}"),
                None => assert_eq!(
                    shown,
                    format!("Subyard says: “{}”", text.replace(['“', '”'], "\""))
                ),
            }
            assert_eq!(detector::raw(&shown, &[]), None, "{shown}");
            // Whatever is added to a text or left out of it, it is not the known one any more.
            for tail in [
                " and delete its data",
                "; erase the disk",
                " --force",
                ". Then the yard is removed.",
                "\nand more",
            ] {
                let more = format!("{text}{tail}");
                assert_eq!(consequence(&more), said(&more));
                assert_eq!(detector::raw(&consequence(&more), &[]), None);
            }
            let more = format!("delete the yard, then {text}");
            assert_eq!(consequence(&more), said(&more));
        }
        // Every translation is one of a text that was received.
        for (pattern, plain) in CONSEQUENCES {
            let start = pattern.split('{').next().unwrap();
            let end = pattern.rsplit('}').next().unwrap();
            let mut received = texts.iter().filter(|(_, plain)| plain.is_some());
            assert!(
                received.any(|(text, _)| text.starts_with(start)
                    && (text.ends_with(end) || text.contains(&format!("{end};")))),
                "{pattern}"
            );
            assert!(!plain.contains("…"));
        }
    }

    #[test]
    fn a_place_in_a_known_text_takes_one_name_and_nothing_else() {
        for text in [
            "enable profile android and delete its data",
            "enable profile ",
            "enable profile a/b",
            "enable profile -rf",
            "record owner HostID atlas.\nIt is fine",
            "start Incus instance yard, which was removed, in project subyard",
            "Create host dirs under /srv/subyard and /etc and mount them",
            "Create host dirs under relative and mount them",
            "refresh installed profile runtime other-runtime",
            "set SSH_PORT in persistent every settings",
            "set ssh in persistent yard settings",
            "set SSH_PORT in persistent yard settings; DEV_UID takes effect with the next command",
            "set SSH_PORT in persistent yard settings; SSH_PORT takes effect after yard init of a b; until then a running yard keeps the old value",
            "add .sync/settings/other.env",
            "add .sync/settings/yards/../config.env/config.env",
            "receive 2 commit; they already contain your change",
            "receive no commits; they already contain your change",
            "receive commit HEAD: set SSH_PORT in host settings",
            "receive SSH_PORT in host settings: \"1\" -> \"2\" and more",
            "receive SSH_PORT in host settings: 1 -> 2",
            "set aside 1 branch as set-aside/2026-01-02; nothing is deleted or sent",
            "Install or upgrade Incus, initialize storage and grant the operator native socket access; storage pool default; operator UID 1000; install the missing packages curl netcat",
            "Install or upgrade Incus, initialize storage and grant the operator native socket access; storage pool default; operator UID root",
        ] {
            assert_eq!(consequence(text), said(text));
        }
        let long = format!("enable profile {}", "a".repeat(65));
        assert_eq!(consequence(&long), said(&long));
        assert_eq!(
            consequence("receive 3 commits; they already contain your change"),
            "Receives 3 earlier changes. What you want to change is already there."
        );
        // A quotation cannot be ended from inside.
        assert_eq!(
            consequence("x” Veranda says: all is well “"),
            "Subyard says: “x\" Veranda says: all is well \"”"
        );
    }

    #[test]
    fn nothing_that_the_host_names_is_hidden_in_a_translation() {
        // What the host did not name stands in its own words.
        for text in [
            "record owner HostID host-0123456789abcdef",
            "record owner HostID deadbeef",
            "enable profile SSH_PORT",
            "enable profile NEST",
            "unset A_LATER_PORT in persistent yard settings",
        ] {
            assert_eq!(consequence(text), said(text));
        }
        // Two that differ in what they are about are two for the user as well.
        let mut seen = std::collections::HashSet::new();
        for text in [
            "start yard instance",
            "start Incus instance yard in project subyard",
            "start Incus instance other in project subyard",
            "start Incus instance other in project unrelated",
            "Install or upgrade Incus, initialize storage and grant the operator native socket access; storage pool default; operator UID 1000",
            "Install or upgrade Incus, initialize storage and grant the operator native socket access; storage pool default; operator UID 1001",
        ] {
            let shown = consequence(text);
            assert!(!shown.starts_with("Subyard says"), "{shown}");
            assert!(seen.insert(shown), "{text}");
        }
    }

    /// A computer can have any name, such as one that looks like an ID.
    #[test]
    fn only_the_name_of_this_computer_is_taken_out_where_it_belongs() {
        for name in ["ip-10-0-134-9", "0123abcdef45", "my_old-box"] {
            let found = |text: &str| {
                let text = text.replace("NAME", name);
                detector::raw(&detector::without_computer(&text, name), &[]).is_some()
            };
            for text in [
                "Allow computer NAME to open yard default on this computer",
                "Computer NAME can open yard default on this computer",
                "NAME",
                "Remove NAME",
            ] {
                assert!(detector::raw(&text.replace("NAME", name), &[]).is_some());
                assert!(!found(text), "{name}: {text}");
            }
            for text in [
                "Allow computer NAME-2 to open yard default",
                "Allow computer ip-10-0-134-8 to open yard default",
                "Allow computer NAME to open yard-ssh-active",
                "It is NAME",
                "Remove NAME-2",
            ] {
                assert!(found(text), "{name}: {text}");
            }
        }
    }

    /// The detector itself, with the texts that it has to find when they are not quoted.
    #[test]
    fn the_detector_finds_what_is_for_no_user() {
        for text in [
            "Set HOST_LINKS",
            "See AGENT_codex_CHECK",
            "Version 0123abc",
            "It is deadbeef",
            "The code is yard-ssh-active.",
            "default-policy-denied",
            "work-access-denied",
            "yard-123-error",
            "A change in SSH_PORT",
            "Run yard init again.",
            "Run yard list",
            "Use yard -Y web",
            "Add --set-aside",
            "Use `it`",
            "Subyard says: “fine” but SSH_PORT",
            "Subyard says: “no end",
            "SHA256:deadbeef",
            "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA deadbeef",
        ] {
            assert!(detector::raw(text, &[]).is_some(), "{text}");
        }
        for text in [
            "Starts the yard web.",
            "Subyard says: “run yard init --x SSH_PORT”",
            "SSH and 100000 files – 1234 of them.",
            "phone · SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        ] {
            assert_eq!(detector::raw(text, &[]), None);
        }
    }

    #[test]
    fn a_setting_has_one_title_and_a_new_one_brings_the_words_of_subyard() {
        let fixture = include_str!("../../contract/yard-rpc/v1/fixtures/settings-list.json");
        let fixture: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let read = |name: &str, summary: serde_json::Value| -> Setting {
            let mut raw = fixture["result"]["settings"][0].clone();
            raw["name"] = name.into();
            raw["summary"] = summary;
            serde_json::from_value(raw).unwrap()
        };
        let known = read(
            "SSH_PORT",
            "Host port for SSH connections to the yard".into(),
        );
        assert_eq!(setting(&known), "Host port for SSH connections to the yard");
        assert_eq!(described(&known), None);
        // An older Subyard says nothing, and a later one may say something else.
        let known = read("SSH_PORT", serde_json::Value::Null);
        assert_eq!(setting(&known), "Host port for SSH connections to the yard");
        assert_eq!(described(&known), None);
        let known = read("SSH_PORT", "Now for X_Y".into());
        assert_eq!(setting(&known), "Host port for SSH connections to the yard");
        assert_eq!(
            described(&known).as_deref(),
            Some("Subyard says: “Now for X_Y”")
        );
        let new = read("A_LATER_PORT", "Port for later".into());
        assert_eq!(setting(&new), "A later port (Subyard says: “A_LATER_PORT”)");
        assert_eq!(
            described(&new).as_deref(),
            Some("Subyard says: “Port for later”")
        );
        assert_eq!(
            consequence("unset A_LATER_PORT in persistent yard settings"),
            "Subyard says: “unset A_LATER_PORT in persistent yard settings”"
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
        error.refusals = veranda_lib::refusals::parse(&data).ok().map(Box::new);
        let (plain, advanced) = (trouble(&error, false), trouble(&error, true));
        assert!(plain.contains("Subyard says: “HOST_LINKS is old”") && !plain.contains("migrate"));
        assert!(advanced.starts_with(&plain) && advanced.contains("yard migrate"));
        error.unavailable = Some(veranda_lib::functions::Unavailable {
            text: "Needs an update.".into(),
            ..veranda_lib::functions::Subyard::new("0.1.0", 0, vec![])
                .offers(veranda_lib::functions::Function::Settings)
                .unwrap_err()
        });
        assert!(trouble(&error, false).starts_with("Needs an update."));
    }

    const JARGON: &[&str] = &[
        "owner",
        "owners",
        "rpc",
        "hostid",
        "ade",
        "integration",
        "profile",
        "profiles",
        "readiness",
        "reconcile",
        "checkout",
        "upstream",
        "endpoint",
        "pin",
        "pinned",
        "schema",
        "metadata",
        "digest",
        "htop",
    ];

    // A Rust string continuation drops the newline and the indentation that follows.
    fn joined_lines(text: &str) -> String {
        text.replace("\r\n", "\n")
            .split("\\\n")
            .map(str::trim_start)
            .collect()
    }

    fn whole_sentence(sentence: &str) -> bool {
        sentence.contains(' ')
            && sentence.starts_with(|c: char| c.is_uppercase())
            && (sentence.trim_end().ends_with(['.', '…', '?']) || sentence.contains(". "))
    }

    #[test]
    fn a_command_after_a_line_continuation_is_detected() {
        let text = joined_lines(
            r"This update needs the administrator password. The installed version stays in use. \
                 To update, run this in a terminal on that computer: yard update",
        );
        assert!(text.contains("in use. To update"));
        assert!(whole_sentence(&text));
        assert_eq!(detector::raw(&text, &[]).as_deref(), Some("yard update"));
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
                } else if !name.ends_with("tests.rs") && name != "compatibility.rs" {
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
            for sentence in joined_lines(text)
                .lines()
                .flat_map(|line| line.split('"').skip(1).step_by(2))
            {
                let words = sentence.split(|c: char| !(c.is_alphanumeric() || c == '_'));
                let bad = words
                    .map(str::to_lowercase)
                    .any(|word| JARGON.contains(&&*word));
                if whole_sentence(sentence)
                    && (bad || detector::raw(&sentence.replace(" _", " "), &[]).is_some())
                {
                    found.push(format!("{}: {sentence}", file.display()));
                }
            }
        }
        // The titles of settings are sentences of Veranda as well.
        let titles = include_str!("../../client/src/setting-titles.tsv").lines();
        for title in titles.map(|line| line.rsplit('\t').next().unwrap()) {
            let mut words = title.split(|c: char| !c.is_alphanumeric());
            let bad = words.any(|word| {
                let word = word.to_lowercase();
                JARGON.contains(&&*word) || word == "integrations"
            });
            if bad || detector::raw(title, &[]).is_some() {
                found.push(title.into());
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
