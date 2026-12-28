//! Herdr on this computer, through its command `hc`. Only the fields and error kinds of its JSON
//! count, never its texts.
//!
//! Three sources have one job each. The record of Veranda says which entry is its own: the one whose
//! target is the recorded command, byte for byte. Only that permits a removal. The state that Herdr
//! gives a machine is the only source of "connected". The ID that a yard tells is not trusted: it
//! tells an earlier yard from a failing one and names an entry of the user, but permits no change.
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
pub const SERVICE_ENDS: &str = "All terminals that Herdr runs on this computer end. Close Herdr first: while it is open, it starts its service again and nothing changes. Veranda cannot see that, the next check shows it.";

/// An entry of Herdr that Veranda made. Only [`linked`] makes this value, and only [`Herdr::remove`]
/// takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owned {
    name: String,
    id: Option<String>,
    target: String,
}
impl Owned {
    fn of(machine: &Machine) -> Self {
        Self {
            name: machine.name.clone(),
            id: machine.id.clone(),
            target: machine.target.clone(),
        }
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub(super) fn target(&self) -> &str {
        &self.target
    }
}

/// The entry of a yard in Herdr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Ours(Owned),
    /// One that the user made, by its name. Veranda never changes it.
    Users(String),
}

/// What Herdr on this computer has for a yard. While it is connected, the yard cannot be stopped or
/// deleted, nor its Herdr turned off. So before such a plan offer to remove an entry of
/// Veranda, or name that of the user, if this is `Yes` or `Unresolved(Some(_))`. Another computer
/// can be in the way too, which only the refusal of the owner tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Linked {
    /// Herdr says that it is connected. Nothing else is taken for that.
    Yes(Entry),
    /// Herdr has it and cannot connect.
    No(Entry, Failed),
    /// Veranda added it for a yard that is gone. After the user agreed: [`Herdr::remove`], then
    /// `Routes::forget_earlier_route`, then connect again.
    Earlier(Owned),
    Absent,
    /// Without an entry: one of the other machines can be this yard.
    Unresolved(Option<Entry>),
}

/// The only place that decides whose an entry is and whether it is connected.
pub fn linked(machines: &[Machine], route: Option<&Route>, core: Option<&str>) -> Linked {
    use MachineState::{Connected, Connecting, NeedsLogin, NeedsUpdate, Unknown, Unreachable};
    // Of several the first that is not connected.
    let first = |fits: &dyn Fn(&Machine) -> bool| {
        let mut found = machines.iter().filter(|machine| fits(machine));
        let one = found.next()?;
        let mut all = [one].into_iter().chain(found);
        Some(
            all.find(|machine| machine.state != Connected)
                .unwrap_or(one),
        )
    };
    let by_state = |machine: &Machine, entry| match machine.state {
        Connected => Linked::Yes(entry),
        Connecting | Unknown => Linked::Unresolved(Some(entry)),
        NeedsLogin => Linked::No(entry, Failed::NeedsLogin),
        NeedsUpdate => Linked::No(entry, Failed::NeedsUpdate),
        Unreachable => Linked::No(entry, Failed::Unreachable),
    };
    if let Some(route) = route {
        if let Some(machine) = first(&|machine| machine.target == route.via()) {
            let own = Owned::of(machine);
            return match by_state(machine, Entry::Ours(own.clone())) {
                Linked::No(entry, failed) => match (machine.id.as_deref(), core) {
                    (Some(id), Some(core)) if id == core => Linked::No(entry, failed),
                    (Some(_), Some(_)) => Linked::Earlier(own),
                    _ => Linked::Unresolved(Some(entry)),
                },
                linked => linked,
            };
        }
        if let Some(machine) = first(&|machine| route.is_earlier(&machine.target)) {
            return Linked::Earlier(Owned::of(machine));
        }
    }
    let same = |machine: &Machine| core.is_some() && machine.id.as_deref() == core;
    if let Some(machine) = first(&same) {
        return by_state(machine, Entry::Users(machine.name.clone()));
    }
    let known = core.is_some() && machines.iter().all(|machine| machine.id.is_some());
    if machines.is_empty() || known {
        Linked::Absent
    } else {
        Linked::Unresolved(None)
    }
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
    /// The entry is not the one that was shown, or Herdr has a second one for this yard. Read the
    /// list again and ask again.
    Changed,
}

/// What became of the wish to have the yard in Herdr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connected {
    /// What Herdr has now. If it had something before, nothing was changed. `added` says only that
    /// Veranda made the entry just now, not that it is connected.
    Is {
        linked: Linked,
        added: bool,
    },
    /// Another machine has this name. Nothing was changed; ask for another name.
    NameTaken,
    NameInvalid,
    /// The yard or its Herdr does not run, or nobody knows. Herdr was not asked, because connecting
    /// would start it in the yard.
    NotRunning(Running),
    /// The yard did not let this computer in, so Herdr was not asked.
    NoLogin(Login),
    /// The saved way is another one now or cannot be read, so Herdr was not told to add it. Read it
    /// again.
    NotCurrent(NativeError),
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
        match route.login() {
            Ok(login) => self.connect_as(route, name, login),
            Err(error) => Connected::NotCurrent(error),
        }
    }
    pub(super) fn connect_as(&self, route: &Route, name: &str, login: Login) -> Connected {
        if !valid_name(name) {
            return Connected::NameInvalid;
        }
        let Login::Accepted { core } = login else {
            return Connected::NoLogin(login);
        };
        // A yard that does not tell the ID of its Herdr has let this computer in all the same.
        let core = core.as_deref();
        let machines = match self.machines() {
            Ok(machines) => machines,
            Err(error) => return Connected::Failed(error),
        };
        let found = linked(&machines, Some(route), core);
        if !matches!(found, Linked::Absent | Linked::Unresolved(None)) {
            return Connected::Is {
                linked: found,
                added: false,
            };
        }
        if machines.iter().any(|machine| machine.name == name) {
            return Connected::NameTaken;
        }
        // Herdr reads the file too.
        if let Err(error) = route.current() {
            return Connected::NotCurrent(error);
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
        let Ok(machines) = self.machines() else {
            return Connected::Failed(error);
        };
        match linked(&machines, Some(route), core) {
            Linked::Absent | Linked::Unresolved(None) => Connected::Failed(error),
            linked => Connected::Is {
                added: error != Failed::AlreadyAdded
                    && machines.iter().any(|machine| machine.target == route.via()),
                linked,
            },
        }
    }

    /// Reads what Herdr has for a yard. Without a route no entry is Veranda's. Like
    /// [`Self::machines`], this starts a stopped Herdr on this computer.
    pub fn linked(&self, route: Option<&Route>, login: Option<&Login>) -> Result<Linked, Failed> {
        let core = match login {
            Some(Login::Accepted { core }) => core.as_deref(),
            _ => None,
        };
        Ok(linked(&self.machines()?, route, core))
    }

    /// Ends the Herdr service of this computer, so that the next start takes the SSH agent of this
    /// login. The user has to close Herdr first. Only on a click, with [`SERVICE_ENDS`] beside it.
    /// Ok says that it ended, not that it is gone: an open Herdr starts it again. `hc` has no look that
    /// surely starts nothing, so the next check of the yard decides.
    pub fn end_service(&self) -> Result<(), Failed> {
        #[derive(Deserialize)]
        struct Stopped {
            stopped: bool,
        }
        let ran = self.run(&["server", "stop"], LIST)?;
        match ran.json::<Stopped>() {
            Some(Stopped { stopped: true }) if ran.code == Some(0) => Ok(()),
            // None was running.
            Some(Stopped { stopped: false }) => Ok(()),
            _ => Err(failed(&ran)),
        }
    }

    /// Removes an entry of Veranda from Herdr on this computer, if it is still the one that was shown.
    /// Its terminals in the yard keep running. `hc` removes by name, so another program can still
    /// change the machine of this name between the last look and the removal.
    pub fn remove(&self, own: &Owned) -> Result<(), Failed> {
        if !self.has(own)? {
            return Ok(());
        }
        let ran = self.run(&["machine", "rm", &own.name], LIST);
        // The list has the last word here too.
        if self.has(own)? {
            Err(ran.map_or_else(|error| error, |ran| failed(&ran)))
        } else {
            Ok(())
        }
    }
    /// An entry with the same name or target that differs is `Changed`: the record of the way is the
    /// proof for it and must not be forgotten while Herdr uses it.
    fn has(&self, own: &Owned) -> Result<bool, Failed> {
        let machines = self.machines()?;
        let mut like = machines
            .iter()
            .filter(|machine| machine.name == own.name || machine.target == own.target)
            .map(Owned::of)
            .peekable();
        if like.peek().is_none() {
            return Ok(false);
        }
        like.any(|machine| machine == *own)
            .then_some(true)
            .ok_or(Failed::Changed)
    }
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
