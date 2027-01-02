//! Why an app does not show the yard: always the same checks in the same order, each with one repair
//! at most, or two if nothing tells which place it is. A check passes only if something proves it;
//! what could not be asked is unknown. While the yard or the app does not run, that comes first and
//! no other check offers what cannot work then.
use super::herdr::{self, Entry, Linked, Owned};
use super::keys::{Access, Agent, ComputerKey, Keys, Listed};
use super::orca::{self, Reach, Server};
use super::route::{EarlierServers, Login, Recorded, Route};
use super::Running;
use crate::local_fleet::NativeError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    Running,
    KeyAccepted,
    AddressReachable,
    YardKnown,
    ProjectsVisible,
    NoOldEntry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Passed,
    Failed,
    Unknown,
}

/// What the button of a check does. Each is a call of its own that the user starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repair {
    /// The plan of `start`.
    StartYard,
    /// The plan of `stop`, then the plan of `start`. Show [`WORK_ENDS`].
    RestartYard,
    /// Reads the yards of the host again.
    Refresh,
    /// The plan of the resource's `bring_up`.
    StartApp,
    /// `Client::create_computer_key`
    CreateKey,
    /// `Client::plan_access_add`
    AllowComputer,
    /// Another key than that of the way: `Client::plan_access_add`, unless the yard lists it as active,
    /// then `Routes::put` with it. Show its fingerprint.
    UseKey(ComputerKey),
    /// The plan of `init`.
    Reconcile,
    /// Opens the connection to the server again.
    Reconnect,
    /// Prepares the way again, with the key that it has, and connects, or issues a new link.
    Connect,
    /// `Herdr::end_service`, after the user has closed Herdr. Show `herdr::SERVICE_ENDS`.
    EndHerdrService,
    /// The plan of the verb `sync`.
    RefreshProjects,
    /// `Herdr::remove`, then `Routes::forget_earlier_route` with the route of these facts.
    RemoveMachine(Owned),
    /// `Orca::remove`, then `Routes::forget_earlier_server`.
    RemoveServer(Recorded),
}

/// For [`Repair::RestartYard`].
pub const WORK_ENDS: &str = "All work that runs in the yard ends.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub id: Id,
    pub answer: Answer,
    /// Why it did not pass.
    pub cause: Option<&'static str>,
    pub repair: Option<Repair>,
    /// The repair of the second place that it can be.
    pub other: Option<Repair>,
    /// The name in the app of the entry that this is about, if it is one that the user made or one to
    /// remove.
    pub entry: Option<String>,
}
fn passed(id: Id) -> Check {
    Check {
        id,
        answer: Answer::Passed,
        cause: None,
        repair: None,
        other: None,
        entry: None,
    }
}
fn failed(id: Id, cause: &'static str, repair: impl Into<Option<Repair>>) -> Check {
    Check {
        id,
        answer: Answer::Failed,
        cause: Some(cause),
        repair: repair.into(),
        other: None,
        entry: None,
    }
}
fn unknown(id: Id, cause: &'static str, repair: impl Into<Option<Repair>>) -> Check {
    Check {
        answer: Answer::Unknown,
        ..failed(id, cause, repair)
    }
}

/// What was read for Herdr. None is a question that nobody asked, or that had no answer.
#[derive(Default)]
pub struct HerdrFacts<'a> {
    pub running: Running,
    /// Why the last `start` of the yard was refused, if it was.
    pub start_refused: Option<&'a NativeError>,
    /// Whether the yard was restarted after a login had ended before the yard, and none succeeded since.
    pub restarted: bool,
    /// The keys of this computer.
    pub keys: Option<&'a Keys>,
    pub listed: Option<&'a Listed>,
    pub route: Option<&'a Route>,
    /// The answer of `Route::login` for this route.
    pub login: Option<&'a Result<Login, NativeError>>,
    /// The answer of `Herdr::linked` for this route and login.
    pub linked: Option<&'a Result<Linked, herdr::Failed>>,
    /// Why the last `Herdr::connect` failed, if it did.
    pub refused: Option<&'a herdr::Failed>,
    /// Whether the last current check of the yard found its projects in the app.
    pub projects: Option<bool>,
}

const UNREADABLE: &str = "Veranda could not read all its files about earlier yards.";
const NOT_CURRENT: &str =
    "Another window has changed the way to the yard, or it cannot be read. Check again.";
const NOT_ASKED: &str = "Herdr on this computer was not asked.";

pub fn herdr(facts: &HerdrFacts) -> Vec<Check> {
    let known = machine_known(facts);
    let checks = vec![
        running(facts.running, facts.start_refused),
        key_accepted(facts),
        address_reachable(facts),
        known.clone(),
        projects_visible(&known, facts.projects),
        no_old_machine(facts),
    ];
    let mut checks = waiting(facts.running, checks);
    // `Herdr::connect` refuses while nobody knows whether the app runs. A key that Veranda does not find
    // cannot make the way again, and only the user chooses another one.
    let logged_in = matches!(
        facts.login,
        Some(Ok(Login::Accepted { .. } | Login::NoHerdr))
    );
    let missing = facts.route.zip(facts.keys);
    let missing = missing.is_some_and(|(route, keys)| !keys.has(route.fingerprint()));
    if facts.running == Running::Unknown || missing && !logged_in {
        for check in &mut checks {
            check.repair.take_if(|repair| *repair == Repair::Connect);
        }
    }
    checks
}

fn running(running: Running, start_refused: Option<&NativeError>) -> Check {
    let id = Id::Running;
    match running {
        Running::Yes => passed(id),
        // No typed fact of the contract tells a deleted yard, and this is the code of any failure.
        Running::YardStopped if start_refused.is_some_and(|e| e.code == "owner_request_failed") => {
            Check {
                other: Some(Repair::Refresh),
                ..failed(
                    id,
                    "The yard could not be started. It may be gone. Refresh to see whether it still exists.",
                    Repair::StartYard,
                )
            }
        }
        Running::YardStopped => failed(id, "The yard is stopped.", Repair::StartYard),
        Running::AppOff => failed(id, "The app is turned off in the yard.", Repair::StartApp),
        Running::Unknown => unknown(id, "Veranda does not know whether the app runs.", None),
    }
}
/// What cannot succeed now is no failure of its own.
fn waiting(running: Running, checks: Vec<Check>) -> Vec<Check> {
    let waits = |check: &Check| {
        if check.id == Id::Running || check.answer == Answer::Passed {
            return false;
        }
        let local = matches!(
            check.repair,
            Some(Repair::CreateKey | Repair::RemoveMachine(_) | Repair::RemoveServer(_))
        );
        let access = matches!(
            check.repair,
            Some(Repair::AllowComputer | Repair::UseKey(_) | Repair::Reconcile)
        );
        match running {
            Running::YardStopped => !local,
            // The login does not need the app.
            Running::AppOff => {
                let login = matches!(check.repair, Some(Repair::RestartYard | Repair::Reconnect))
                    || matches!(check.cause, Some(SSH_OFF | SSH_OFF_OR_FORBIDDEN))
                    || check.id == Id::KeyAccepted && check.repair.is_none();
                !local && !access && !login
            }
            Running::Yes | Running::Unknown => false,
        }
    };
    let checks = checks.into_iter();
    checks
        .map(|check| {
            if waits(&check) {
                unknown(check.id, "This can be checked once the app runs.", None)
            } else {
                check
            }
        })
        .collect()
}

/// The key of the way. It can still be in a file that Veranda does not look at, or in no agent now.
pub const KEY_NOT_FOUND: &str =
    "Veranda does not find the key of this connection on this computer.";
pub const NO_KEY: &str = "This computer has no SSH key that Veranda can use.";

fn key_accepted(facts: &HerdrFacts) -> Check {
    let id = Id::KeyAccepted;
    match facts.login {
        Some(Ok(Login::Accepted { .. } | Login::NoHerdr)) => return passed(id),
        Some(Err(_)) => return unknown(id, NOT_CURRENT, None),
        _ => {}
    }
    let offered = facts.keys.and_then(|keys| keys.offered(facts.listed));
    let fingerprint = match (facts.route, facts.keys) {
        (Some(route), keys) => {
            let found = keys.and_then(|keys| unusable_key(facts, route.fingerprint(), keys));
            if let Some(check) = found {
                return check;
            }
            route.fingerprint()
        }
        (None, None) => return unknown(id, "Veranda has not looked for an SSH key.", None),
        (None, Some(_)) => match offered {
            Some(key) => &key.fingerprint,
            None => return failed(id, NO_KEY, Repair::CreateKey),
        },
    };
    let access = facts
        .listed
        .map_or(Access::Unknown, |listed| listed.access(fingerprint));
    let refused = matches!(facts.login, Some(Ok(Login::KeyRefused)));
    // A key that is not found cannot be let in.
    let here = facts.keys.is_none_or(|keys| keys.has(fingerprint));
    let let_in = |cause| match here {
        true => failed(id, cause, Repair::AllowComputer),
        false => failed(id, KEY_NOT_FOUND, Repair::CreateKey),
    };
    match access {
        Access::Stale => failed(
            id,
            "The address of the server has changed, so the yard refuses the key of this computer.",
            Repair::Reconcile,
        ),
        Access::Changed => let_in("Someone changed the entry of this computer in the yard."),
        Access::NotListed => let_in("The yard does not accept the key of this computer yet."),
        // Deleting a key here does not change the list of the yard.
        Access::Active if refused && !here => failed(id, KEY_NOT_FOUND, Repair::CreateKey),
        Access::Active if refused => failed(
            id,
            "The yard lists the key of this computer but refused it. The key may be locked, or missing in the SSH agent.",
            None,
        ),
        Access::Unknown if refused => let_in("The yard refused the key of this computer."),
        Access::Active => unknown(
            id,
            "The yard lists the key of this computer. A login was not possible yet.",
            facts.route.is_none().then_some(Repair::Connect),
        ),
        Access::Unknown => unknown(
            id,
            "Veranda cannot tell whether the yard accepts the key of this computer.",
            None,
        ),
    }
}

/// The key of the way, if nothing shows that this computer can use it.
fn unusable_key(facts: &HerdrFacts, fingerprint: &str, keys: &Keys) -> Option<Check> {
    let id = Id::KeyAccepted;
    let refused = matches!(facts.login, Some(Ok(Login::KeyRefused)));
    let found = keys.has(fingerprint);
    // The yard has said what is wrong with a key that is here.
    let known_cause = facts.listed.is_some_and(|listed| {
        matches!(
            listed.access(fingerprint),
            Access::Stale | Access::Changed | Access::NotListed
        )
    });
    if keys.usable(fingerprint) || found && (known_cause || !refused) {
        return None;
    }
    let cause = match keys.agent {
        Agent::Ready | Agent::Empty => {
            // Not that of the way, which is not usable.
            let other = keys.any_usable(facts.listed)?;
            return Some(failed(
                id,
                "Veranda could not use the key of this connection. The SSH agent does not have it. Another key of this computer can be used instead.",
                Repair::UseKey(other.clone()),
            ));
        }
        Agent::TooMany => "Veranda could not use the key of this connection. The SSH agent has more keys than Veranda reads.",
        Agent::Unavailable => "Veranda could not use the key of this connection. The SSH agent of this computer did not answer.",
    };
    Some(if refused {
        failed(id, cause, None)
    } else {
        unknown(id, cause, None)
    })
}

const SSH_OFF: &str = "SSH is turned off inside the yard. Veranda cannot turn it on.";
const SSH_OFF_OR_FORBIDDEN: &str = "The connection still ends before the yard answers. Either SSH is turned off inside the yard, or the server does not allow connections through it. Veranda can change neither.";

fn address_reachable(facts: &HerdrFacts) -> Check {
    let id = Id::AddressReachable;
    match facts.login {
        // The yard has proved its host key before it looks at the key of this computer.
        Some(Ok(Login::Accepted { .. } | Login::NoHerdr | Login::KeyRefused)) => passed(id),
        Some(Err(_)) => unknown(id, NOT_CURRENT, None),
        Some(Ok(Login::Unreachable)) => failed(
            id,
            "Nothing answers at the SSH address of the yard.",
            Repair::Connect,
        ),
        Some(Ok(Login::OtherHostKey)) => failed(
            id,
            "The yard has another SSH key than before. It was probably created anew.",
            Repair::Connect,
        ),
        Some(Ok(Login::ServerFailed)) => failed(
            id,
            "The server before the yard does not answer, refuses this computer or does not let it through. See the page of the server.",
            Repair::Reconnect,
        ),
        Some(Ok(Login::YardClosed)) if facts.restarted => failed(id, SSH_OFF, None),
        Some(Ok(Login::YardClosed)) => failed(
            id,
            "The yard closes the connection before it answers. SSH in the yard has probably stopped.",
            Repair::RestartYard,
        ),
        Some(Ok(Login::Closed)) if facts.restarted => failed(id, SSH_OFF_OR_FORBIDDEN, None),
        // Restarting ends work, so it comes second.
        Some(Ok(Login::Closed)) => Check {
            other: Some(Repair::RestartYard),
            ..failed(
                id,
                "The connection ends before the yard answers. Either the server does not let it through, or SSH in the yard has stopped.",
                Repair::Reconnect,
            )
        },
        Some(Ok(Login::Unknown)) => unknown(id, "The login gave no clear answer.", None),
        None => unknown(
            id,
            "This was not tried yet.",
            facts.route.is_none().then_some(Repair::Connect),
        ),
    }
}

fn machine_known(facts: &HerdrFacts) -> Check {
    let id = Id::YardKnown;
    let linked = match facts.linked {
        Some(Ok(linked)) => linked,
        Some(Err(herdr::Failed::NotInstalled)) => {
            return unknown(
                id,
                "The command of Herdr was not found on this computer.",
                None,
            )
        }
        Some(Err(_)) => return unknown(id, "Herdr on this computer gave no clear answer.", None),
        None => return unknown(id, NOT_ASKED, None),
    };
    let logged_in = matches!(facts.login, Some(Ok(Login::Accepted { .. })));
    // `Herdr::connect` refuses after any other login. What repairs the login is at its own check.
    let connect = (logged_in || facts.login.is_none()).then_some(Repair::Connect);
    let other_agent =
        |failed: Option<&herdr::Failed>| logged_in && failed == Some(&herdr::Failed::NeedsLogin);
    let check = match linked {
        Linked::Yes(_) => passed(id),
        Linked::No(_, why) if other_agent(Some(why)) => {
            failed(id, herdr::OTHER_AGENT, Repair::EndHerdrService)
        }
        Linked::No(_, herdr::Failed::NeedsUpdate) => failed(
            id,
            "Herdr on this computer has the yard, but the versions of Herdr here and in the yard do not fit. Update the older one.",
            None,
        ),
        Linked::No(..) => failed(
            id,
            "Herdr on this computer has the yard but cannot connect to it. Connect it again in Herdr.",
            None,
        ),
        // `Herdr::connect` changes nothing while that entry is there.
        Linked::Earlier(own) => Check {
            entry: Some(own.name().to_owned()),
            ..failed(
                id,
                "Herdr on this computer has only the yard that was here before. Remove its entry, then connect.",
                Repair::RemoveMachine(own.clone()),
            )
        },
        // `hc` keeps no entry that it could not add.
        Linked::Absent | Linked::Unresolved(None) if other_agent(facts.refused) => {
            failed(id, herdr::OTHER_AGENT, Repair::EndHerdrService)
        }
        Linked::Absent if matches!(facts.login, Some(Ok(Login::NoHerdr))) => {
            failed(id, "The yard has no Herdr.", None)
        }
        Linked::Absent => failed(
            id,
            "Herdr on this computer does not list the yard.",
            connect,
        ),
        Linked::Unresolved(Some(_)) => unknown(
            id,
            "Herdr on this computer has the yard and does not say that it is connected.",
            None,
        ),
        Linked::Unresolved(None) => unknown(
            id,
            "Herdr lists other machines. Veranda cannot tell whether one of them is this yard.",
            connect,
        ),
    };
    let entry = match linked {
        Linked::Yes(entry) | Linked::No(entry, _) | Linked::Unresolved(Some(entry)) => entry,
        _ => return check,
    };
    Check {
        entry: match entry {
            Entry::Users(name) => Some(name.clone()),
            Entry::Ours(_) => None,
        },
        ..check
    }
}

fn projects_visible(known: &Check, projects: Option<bool>) -> Check {
    let id = Id::ProjectsVisible;
    match projects {
        _ if known.answer != Answer::Passed => {
            unknown(id, "This can be checked once the app has the yard.", None)
        }
        Some(true) => passed(id),
        Some(false) => failed(
            id,
            "The app does not have all projects of the yard.",
            Repair::RefreshProjects,
        ),
        None => unknown(id, "The yard has not been checked for this.", None),
    }
}

fn no_old_machine(facts: &HerdrFacts) -> Check {
    let id = Id::NoOldEntry;
    let Some(Ok(linked)) = facts.linked else {
        return unknown(id, NOT_ASKED, None);
    };
    match linked {
        Linked::Earlier(own) => Check {
            entry: Some(own.name().to_owned()),
            ..failed(
                id,
                "Herdr still has the yard that was here before.",
                Repair::RemoveMachine(own.clone()),
            )
        },
        Linked::Unresolved(Some(Entry::Ours(_))) => unknown(
            id,
            "Herdr has an entry for this yard and does not say whether it is still the same yard.",
            None,
        ),
        // Only a route knows the entries of earlier yards.
        Linked::Unresolved(None) if facts.route.is_none() => unknown(
            id,
            "Herdr lists other machines. Before the first connection Veranda cannot tell whose they are.",
            None,
        ),
        _ if facts.route.is_some_and(|route| !route.knows_all_earlier()) => {
            unknown(id, UNREADABLE, None)
        }
        _ => passed(id),
    }
}

/// What was read for Orca.
#[derive(Default)]
pub struct OrcaFacts<'a> {
    pub running: Running,
    /// As in [`HerdrFacts`].
    pub start_refused: Option<&'a NativeError>,
    /// The answer of [`orca::port_answers`].
    pub port: Option<bool>,
    /// `Routes::orca`
    pub own: Option<&'a Recorded>,
    /// `Routes::earlier_orca`
    pub earlier: Option<&'a EarlierServers>,
    pub servers: Option<&'a Result<Vec<Server>, orca::Failed>>,
    /// The answer of `Orca::reach` for `own`.
    pub reach: Option<Reach>,
    pub projects: Option<bool>,
}

/// Orca needs no SSH key, so that check is not among them.
pub fn orca(facts: &OrcaFacts) -> Vec<Check> {
    let known = server_known(facts);
    let checks = vec![
        running(facts.running, facts.start_refused),
        port_reachable(facts),
        known.clone(),
        projects_visible(&known, facts.projects),
        no_old_server(facts),
    ];
    waiting(facts.running, checks)
}

fn port_reachable(facts: &OrcaFacts) -> Check {
    let id = Id::AddressReachable;
    match (facts.reach, facts.port) {
        (Some(Reach::Connected), _) | (_, Some(true)) => passed(id),
        (_, Some(false)) => failed(
            id,
            "Orca in the yard does not answer this computer. Check that Tailscale runs here and that its rules allow the port.",
            None,
        ),
        (_, None) => unknown(id, "The port of Orca was not tried.", None),
    }
}

fn server_known(facts: &OrcaFacts) -> Check {
    let id = Id::YardKnown;
    let servers = match facts.servers {
        Some(Ok(servers)) => servers,
        Some(Err(orca::Failed::NotInstalled)) => {
            return unknown(
                id,
                "The command of Orca was not found on this computer.",
                None,
            )
        }
        Some(Err(_)) => return unknown(id, "Orca on this computer gave no clear answer.", None),
        None => return unknown(id, "Orca on this computer was not asked.", None),
    };
    let missing = "Orca on this computer does not have the yard.";
    let own = facts
        .own
        .map(|own| servers.iter().any(|server| server.id == own.id()));
    match (own, facts.reach) {
        (Some(true), Some(Reach::Connected)) => passed(id),
        (Some(true), Some(Reach::Refused)) => failed(
            id,
            "The yard does not accept Orca on this computer any more.",
            Repair::Connect,
        ),
        (Some(true), Some(Reach::Unreachable)) if facts.port == Some(true) => failed(
            id,
            "Orca has the yard but cannot connect to it.",
            Repair::Connect,
        ),
        (Some(true), _) => unknown(
            id,
            "Orca has the yard. Whether it can connect is not known.",
            None,
        ),
        (Some(false), _) => failed(id, missing, Repair::Connect),
        (None, _) if servers.is_empty() => failed(id, missing, Repair::Connect),
        (None, _) => unknown(
            id,
            "Orca has servers that Veranda did not add. One of them may be this yard.",
            Repair::Connect,
        ),
    }
}

fn no_old_server(facts: &OrcaFacts) -> Check {
    let id = Id::NoOldEntry;
    let Some(Ok(servers)) = facts.servers else {
        return unknown(id, "Orca on this computer was not asked.", None);
    };
    let known = facts.earlier.map_or(&[][..], |earlier| &earlier.servers);
    let old = servers.iter().find_map(|server| {
        let earlier = known.iter().find(|earlier| earlier.id() == server.id)?;
        Some((server, earlier))
    });
    match old {
        Some((server, earlier)) => Check {
            entry: Some(server.name.clone()),
            ..failed(
                id,
                "Orca still has the yard that had this name before.",
                Repair::RemoveServer(earlier.clone()),
            )
        },
        None if servers.is_empty() => passed(id),
        None if !facts.earlier.is_some_and(|earlier| earlier.complete) => {
            unknown(id, UNREADABLE, None)
        }
        None if facts.own.is_some() => passed(id),
        None => unknown(
            id,
            "Orca has servers that Veranda did not add. One of them may be an earlier yard.",
            None,
        ),
    }
}
