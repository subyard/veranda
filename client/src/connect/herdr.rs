//! Herdr on this computer, through its command `hc`. Only the fields and error kinds of its JSON
//! count, never its texts.
use super::route::{Login, Route};
use super::tool::{self, After, Failure, Ran};
use super::{valid_name, Running};
use crate::local_fleet::NativeError;
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// `hc` starts a stopped Herdr on this computer.
const LIST: Duration = Duration::from_secs(20);
/// It logs in to the yard.
const ADD: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 60 });

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachineState {
    Connecting,
    Connected,
    NeedsLogin,
    NeedsUpdate,
    Unreachable,
    Unknown,
}

/// A machine that Herdr lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub name: String,
    /// The permanent ID of the Herdr service in the yard.
    /// None if Herdr does not tell it, for example before it was connected. Then nobody knows which
    /// yard this is.
    pub id: Option<String>,
    /// How Herdr reaches it.
    pub target: String,
    pub state: MachineState,
}

#[derive(Deserialize)]
struct Listed {
    machines: Vec<Raw>,
}
#[derive(Deserialize)]
struct Raw {
    name: String,
    id: Option<String>,
    target: Option<String>,
    state: Option<String>,
}
#[derive(Deserialize)]
struct Refused {
    error: Fault,
}
#[derive(Deserialize)]
struct Fault {
    kind: String,
}

/// For [`Failed::NeedsLogin`].
pub const OTHER_AGENT: &str = "The yard lets this computer in, but Herdr on this computer still uses an SSH agent of an earlier login. Close Herdr, end its service and open it again.";
/// For [`Herdr::end_service`].
pub const SERVICE_ENDS: &str = "All terminals that Herdr runs on this computer end.";

/// The answer of [`Herdr::here`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Here {
    Connected(Machine),
    NotConnected,
    Unknown,
}

/// Why Herdr was not asked, or did not do it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failed {
    /// `hc` is not on this computer.
    NotInstalled,
    /// It did not answer in time. For a change this says nothing about the result.
    TimedOut,
    /// The Herdr of this computer did not start.
    NotRunning,
    /// Its answer is not one that Veranda knows.
    Unclear,
    /// Herdr cannot log in, although Veranda just did. Say [`OTHER_AGENT`].
    NeedsLogin,
    /// Herdr did not reach the yard.
    Unreachable,
    /// The versions of Herdr here and in the yard do not fit.
    NeedsUpdate,
    /// The yard has no Herdr.
    NotInYard,
    /// Herdr says that it has the yard, but its list does not show it.
    AlreadyAdded,
    /// Herdr has a machine at the place of this yard and does not tell which yard it is.
    NoIdentity,
}

/// What became of the wish to have the yard in Herdr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connected {
    Added {
        name: String,
    },
    /// Herdr had it already, maybe under another name. Nothing was changed.
    Already {
        name: String,
    },
    /// Another machine has this name. Nothing was changed; ask for another name.
    NameTaken,
    /// The entry of a yard that was there before. Nothing was changed. [`Herdr::remove`] takes it
    /// away once the user agrees.
    Earlier(Machine),
    NameInvalid,
    /// The yard or its Herdr does not run, or nobody knows. Herdr was not asked, because connecting
    /// would start it in the yard.
    NotRunning(Running),
    /// The yard did not let this computer in, so Herdr was not asked.
    NoLogin(Login),
    Failed(Failed),
}

pub struct Herdr {
    program: PathBuf,
}

impl Herdr {
    /// None if it is not in the usual places.
    pub fn find() -> Result<Option<Self>, NativeError> {
        let home = std::env::home_dir().filter(|home| home.is_absolute());
        let places: Vec<_> = home
            .map(|home| home.join(".local/bin/hc"))
            .into_iter()
            .collect();
        Ok(tool::find("hc", &places)?.map(Self::at))
    }
    pub(super) fn at(program: PathBuf) -> Self {
        Self { program }
    }

    fn run(&self, arguments: &[&str], limit: Duration) -> Result<Ran, Failed> {
        let mut command = Command::new(&self.program);
        command.args(arguments).arg("--json");
        tool::run(&mut command, None, limit, After::Leave).map_err(|failure| match failure {
            Failure::NotStarted => Failed::NotInstalled,
            Failure::TimedOut => Failed::TimedOut,
        })
    }

    /// Reads the machines. This starts a stopped Herdr, so do it only when the user asks for it.
    pub fn machines(&self) -> Result<Vec<Machine>, Failed> {
        let ran = self.run(&["machine", "ls"], LIST)?;
        let listed: Listed = match ran.json() {
            Some(listed) if ran.code == Some(0) => listed,
            _ => return Err(failed(&ran)),
        };
        let machine = |raw: Raw| Machine {
            name: raw.name,
            id: raw.id.filter(|id| !id.is_empty()),
            target: raw.target.unwrap_or_default(),
            state: match raw.state.as_deref() {
                Some("connecting") => MachineState::Connecting,
                Some("connected") => MachineState::Connected,
                Some("needs_login") => MachineState::NeedsLogin,
                Some("needs_update") => MachineState::NeedsUpdate,
                Some("unreachable") => MachineState::Unreachable,
                _ => MachineState::Unknown,
            },
        };
        Ok(listed.machines.into_iter().map(machine).collect())
    }

    /// Adds the yard as `name`, if Herdr does not have it and the app of the yard is up.
    pub fn connect(&self, route: &Route, name: &str, running: Running) -> Connected {
        if running != Running::Yes {
            return Connected::NotRunning(running);
        }
        self.connect_as(route, name, route.login())
    }
    pub(super) fn connect_as(&self, route: &Route, name: &str, login: Login) -> Connected {
        if !valid_name(name) {
            return Connected::NameInvalid;
        }
        let Login::Accepted { core: Some(core) } = login else {
            return Connected::NoLogin(login);
        };
        let machines = match self.machines() {
            Ok(machines) => machines,
            Err(error) => return Connected::Failed(error),
        };
        if let Some(machine) = by_id(&machines, &core) {
            return Connected::Already {
                name: machine.name.clone(),
            };
        }
        if let Some(machine) = earlier(&machines, route, &core).next() {
            return Connected::Earlier(machine.clone());
        }
        if nameless(&machines, route).next().is_some() {
            return Connected::Failed(Failed::NoIdentity);
        }
        if machines.iter().any(|machine| machine.name == name) {
            return Connected::NameTaken;
        }
        let add = ["machine", "add", "--name", name, "--via", route.via()];
        let error = match self.run(&add, ADD) {
            Ok(ran) => match kind(&ran).as_deref() {
                Some("name_taken") => return Connected::NameTaken,
                Some("already_added") => Failed::AlreadyAdded,
                _ if ran.code == Some(0) => Failed::Unclear,
                _ => return Connected::Failed(failed(&ran)),
            },
            Err(Failed::TimedOut) => Failed::TimedOut,
            Err(error) => return Connected::Failed(error),
        };
        // The list has the last word, also about a success and about a call without an answer.
        let machines = self.machines().unwrap_or_default();
        match by_id(&machines, &core) {
            Some(machine) if machine.target == route.via() => Connected::Added {
                name: machine.name.clone(),
            },
            Some(machine) => Connected::Already {
                name: machine.name.clone(),
            },
            None if nameless(&machines, route).next().is_some() => {
                Connected::Failed(Failed::NoIdentity)
            }
            None => Connected::Failed(error),
        }
    }

    /// Whether this computer keeps the yard from being stopped or deleted, and its Herdr from being
    /// turned off. If it does, offer [`Self::remove`] first. Another computer can do so as well,
    /// which only the refusal of the owner tells. Like [`Self::machines`], this starts a stopped
    /// Herdr on this computer.
    pub fn here(&self, route: &Route, login: Option<&Login>) -> Here {
        let Ok(machines) = self.machines() else {
            return Here::Unknown;
        };
        let core = match login {
            Some(Login::Accepted { core }) => core.as_deref(),
            _ => None,
        };
        let open = |machine: &&Machine| {
            use MachineState::{Connected, Connecting, Unknown};
            matches!(machine.state, Connected | Connecting | Unknown)
        };
        let mut open = machines.iter().filter(open).peekable();
        let ours = |machine: &&Machine| {
            route.owns(&machine.target) || core.is_some() && machine.id.as_deref() == core
        };
        if open.peek().is_none() {
            return Here::NotConnected;
        }
        match open.find(ours) {
            Some(machine) if machine.state == MachineState::Unknown => Here::Unknown,
            Some(machine) => Here::Connected(machine.clone()),
            // One of the others can be this yard under a target that the user made.
            None if core.is_none() => Here::Unknown,
            None => Here::NotConnected,
        }
    }

    /// Ends the Herdr service of this computer, so that the next start takes the SSH agent of this
    /// login. The user has to close Herdr first. Only on a click, with [`SERVICE_ENDS`] beside it.
    pub fn end_service(&self) -> Result<(), Failed> {
        #[derive(Deserialize)]
        struct Stopped {
            stopped: bool,
        }
        let ran = self.run(&["server", "stop"], LIST)?;
        match ran.json::<Stopped>() {
            Some(Stopped { stopped: true }) if ran.code == Some(0) => Ok(()),
            _ => Err(failed(&ran)),
        }
    }

    /// Removes one machine from Herdr on this computer, if it is still the one that was shown. Its
    /// terminals in the yard keep running.
    pub fn remove(&self, machine: &Machine) -> Result<(), Failed> {
        if machine.id.is_none() {
            return Err(Failed::NoIdentity);
        }
        let listed = |machines: Vec<Machine>| {
            machines
                .iter()
                .any(|other| other.name == machine.name && other.id == machine.id)
        };
        if !listed(self.machines()?) {
            return Ok(());
        }
        let ran = self.run(&["machine", "rm", &machine.name], LIST)?;
        if ran.code == Some(0) || !listed(self.machines()?) {
            Ok(())
        } else {
            Err(failed(&ran))
        }
    }
}

pub(super) fn by_id<'a>(machines: &'a [Machine], core: &str) -> Option<&'a Machine> {
    machines
        .iter()
        .find(|machine| machine.id.as_deref() == Some(core))
}
/// The machines that Veranda added for this yard name and that are another yard, by their ID.
pub(super) fn earlier<'a>(
    machines: &'a [Machine],
    route: &'a Route,
    core: &'a str,
) -> impl Iterator<Item = &'a Machine> {
    machines.iter().filter(move |machine| {
        machine.id.as_deref().is_some_and(|id| id != core) && ours(machine, route)
    })
}
/// Those of them that have no ID, so that nothing can be said about them.
pub(super) fn nameless<'a>(
    machines: &'a [Machine],
    route: &'a Route,
) -> impl Iterator<Item = &'a Machine> {
    machines
        .iter()
        .filter(move |machine| machine.id.is_none() && ours(machine, route))
}
fn ours(machine: &Machine, route: &Route) -> bool {
    route.owns(&machine.target) || route.is_earlier(&machine.target)
}

fn kind(ran: &Ran) -> Option<String> {
    // `hc` writes it to the error output.
    let refused = ran.error_json::<Refused>().or_else(|| ran.json());
    refused.map(|refused| refused.error.kind)
}
fn failed(ran: &Ran) -> Failed {
    match kind(ran).as_deref() {
        Some("needs_login") => Failed::NeedsLogin,
        Some("unreachable") => Failed::Unreachable,
        Some("incompatible" | "needs_update") => Failed::NeedsUpdate,
        Some("hc_missing") => Failed::NotInYard,
        Some("unavailable") => Failed::NotRunning,
        _ => Failed::Unclear,
    }
}
