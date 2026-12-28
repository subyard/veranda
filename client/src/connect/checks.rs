//! Why an app does not show the yard: always the same checks in the same order, each with at most
//! one repair. A check passes only if something proves it; what could not be asked is unknown.
use super::herdr::{self, Machine};
use super::keys::{Access, ComputerKey, Listed};
use super::orca::{self, Reach};
use super::route::{EarlierServers, Login, Route, Server};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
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
    /// `Client::create_computer_key`
    CreateKey,
    /// `Client::plan_access_add`
    AllowComputer,
    /// The plan of `init`.
    Reconcile,
    /// Opens the connection to the server again.
    Reconnect,
    /// Prepares the way again and connects, or issues a new link.
    Connect,
    /// The plan of the verb `sync`.
    RefreshProjects,
    /// `Herdr::remove`, then `Routes::forget_earlier_route` with the route of these facts.
    RemoveMachine(Machine),
    /// `Orca::remove`, then `Routes::forget_earlier_server`.
    RemoveServer(Server),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub id: Id,
    pub answer: Answer,
    /// Why it did not pass.
    pub cause: Option<&'static str>,
    pub repair: Option<Repair>,
}
fn passed(id: Id) -> Check {
    Check {
        id,
        answer: Answer::Passed,
        cause: None,
        repair: None,
    }
}
fn failed(id: Id, cause: &'static str, repair: impl Into<Option<Repair>>) -> Check {
    Check {
        id,
        answer: Answer::Failed,
        cause: Some(cause),
        repair: repair.into(),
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
    /// The key to offer while there is no route.
    pub key: Option<&'a ComputerKey>,
    pub listed: Option<&'a Listed>,
    /// The yard is on this computer. Its list leaves out the key of its own host.
    pub local: bool,
    pub route: Option<&'a Route>,
    /// The answer of `Route::login` for this route.
    pub login: Option<&'a Login>,
    pub machines: Option<&'a Result<Vec<Machine>, herdr::Failed>>,
    /// Whether the last current check of the yard found its projects in the app.
    pub projects: Option<bool>,
}

const UNREADABLE: &str = "Veranda could not read all its files about earlier yards.";
const NOT_ASKED: &str = "Herdr on this computer was not asked.";

pub fn herdr(facts: &HerdrFacts) -> Vec<Check> {
    let known = machine_known(facts);
    vec![
        key_accepted(facts),
        address_reachable(facts.login, facts.route),
        known.clone(),
        projects_visible(&known, facts.projects),
        no_old_machine(facts),
    ]
}

fn key_accepted(facts: &HerdrFacts) -> Check {
    let id = Id::KeyAccepted;
    if matches!(facts.login, Some(Login::Accepted { .. } | Login::NoHerdr)) {
        return passed(id);
    }
    let fingerprint = facts
        .route
        .map(Route::fingerprint)
        .or(facts.key.map(|key| key.fingerprint.as_str()));
    let Some(fingerprint) = fingerprint else {
        return failed(
            id,
            "This computer has no SSH key that Veranda can use.",
            Repair::CreateKey,
        );
    };
    let access = facts
        .listed
        .map_or(Access::Unknown, |listed| listed.access(fingerprint));
    let refused = facts.login == Some(&Login::KeyRefused);
    match access {
        Access::Stale => failed(
            id,
            "The address of the server has changed, so the yard refuses the key of this computer.",
            Repair::Reconcile,
        ),
        Access::Changed => failed(
            id,
            "Someone changed the entry of this computer in the yard.",
            Repair::AllowComputer,
        ),
        Access::NotListed if facts.local && !refused => unknown(
            id,
            "The yard does not list the key of this computer. It can still accept it as the key of its own host.",
            facts.route.is_none().then_some(Repair::Connect),
        ),
        Access::NotListed => failed(
            id,
            "The yard does not accept the key of this computer yet.",
            Repair::AllowComputer,
        ),
        Access::Active if refused => failed(
            id,
            "The yard lists the key of this computer but refused it. The key may be locked, or missing in the SSH agent.",
            None,
        ),
        Access::Unknown if refused => failed(
            id,
            "The yard refused the key of this computer.",
            Repair::AllowComputer,
        ),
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

fn address_reachable(login: Option<&Login>, route: Option<&Route>) -> Check {
    let id = Id::AddressReachable;
    match login {
        // The yard has proved its host key before it looks at the key of this computer.
        Some(Login::Accepted { .. } | Login::NoHerdr | Login::KeyRefused) => passed(id),
        Some(Login::Unreachable) => failed(
            id,
            "Nothing answers at the SSH address of the yard.",
            Repair::Connect,
        ),
        Some(Login::OtherHostKey) => failed(
            id,
            "The yard has another SSH key than before. It was probably created anew.",
            Repair::Connect,
        ),
        Some(Login::ServerRefused) => failed(
            id,
            "The connection ends at the server, before the yard.",
            Repair::Reconnect,
        ),
        Some(Login::Unknown) => unknown(id, "The login gave no clear answer.", None),
        None => unknown(
            id,
            "This was not tried yet.",
            route.is_none().then_some(Repair::Connect),
        ),
    }
}

fn core<'a>(facts: &HerdrFacts<'a>) -> Option<&'a str> {
    match facts.login {
        Some(Login::Accepted { core }) => core.as_deref(),
        _ => None,
    }
}

fn machine_known(facts: &HerdrFacts) -> Check {
    let id = Id::YardKnown;
    let machines = match facts.machines {
        Some(Ok(machines)) => machines,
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
    let missing = "Herdr on this computer does not list the yard.";
    match core(facts) {
        Some(core) if herdr::by_id(machines, core).is_some() => passed(id),
        Some(_) => failed(id, missing, Repair::Connect),
        None if machines.is_empty() => failed(id, missing, Repair::Connect),
        None => unknown(
            id,
            "Herdr lists other machines. Without a login to the yard Veranda cannot tell whether one of them is this yard.",
            Repair::Connect,
        ),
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
    let Some(Ok(machines)) = facts.machines else {
        return unknown(id, NOT_ASKED, None);
    };
    if machines.is_empty() {
        return passed(id);
    }
    let (Some(route), Some(core)) = (facts.route, core(facts)) else {
        return unknown(
            id,
            "Without a login to the yard Veranda cannot tell its entries apart.",
            None,
        );
    };
    if let Some(machine) = herdr::earlier(machines, route, core).next() {
        failed(
            id,
            "Herdr still has the yard that had this name before.",
            Repair::RemoveMachine(machine.clone()),
        )
    } else if herdr::nameless(machines, route).next().is_some() {
        unknown(
            id,
            "Herdr has an entry for this yard and does not tell which yard it reached.",
            None,
        )
    } else if !route.knows_all_earlier() {
        unknown(id, UNREADABLE, None)
    } else {
        passed(id)
    }
}

/// What was read for Orca.
#[derive(Default)]
pub struct OrcaFacts<'a> {
    /// The answer of [`orca::port_answers`].
    pub port: Option<bool>,
    /// `Routes::orca`
    pub own: Option<&'a Server>,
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
    vec![
        port_reachable(facts),
        known.clone(),
        projects_visible(&known, facts.projects),
        no_old_server(facts),
    ]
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
        .map(|own| servers.iter().any(|server| server.id == own.id));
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
    let old = servers
        .iter()
        .find(|server| known.iter().any(|earlier| earlier.id == server.id));
    match old {
        Some(server) => failed(
            id,
            "Orca still has the yard that had this name before.",
            Repair::RemoveServer(server.clone()),
        ),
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
