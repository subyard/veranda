//! Connects the apps of this computer to a yard: what is read for it, what a button does and what
//! came of it. The checks themselves are `veranda_lib::connect::checks`.
//!
//! Everything here that asks blocks, so the worker runs it on a thread of its own. Herdr on this
//! computer starts when it is asked, so that happens only after a press of the user.
use crate::apps::{Connections, Link};
use crate::wording::app;
use std::sync::Arc;
use veranda_lib::client::Client;
use veranda_lib::connect::checks::{self, HerdrFacts, OrcaFacts};
use veranda_lib::connect::herdr::{self, Connected, Entry, Herdr, Linked, Owned};
use veranda_lib::connect::keys::{self, ComputerKey, Keys, Listed};
use veranda_lib::connect::orca::{self, Orca, Paired, Pairing, Reach, Server};
use veranda_lib::connect::route::{EarlierServers, Login, Recorded, Route};
use veranda_lib::connect::{open, OtherDevice, Running, YardRef, NAME_FORM};
use veranda_lib::local_fleet::NativeError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Herdr,
    Orca,
}
impl App {
    pub fn of(profile: &str) -> Option<Self> {
        match profile {
            "herdr" => Some(Self::Herdr),
            "orca" => Some(Self::Orca),
            _ => None,
        }
    }
    pub fn name(self) -> String {
        app(Some(match self {
            Self::Herdr => "herdr",
            Self::Orca => "orca",
        }))
    }
}

/// What a button starts on this computer. What needs the host leads to a plan after that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    /// Asks the app of this computer too.
    Look,
    CreateKey,
    /// Lets this computer into the yard.
    Allow,
    /// Connects with another key than before.
    UseKey(ComputerKey),
    Connect(App),
    Open(App),
    Disconnect(App),
    /// An entry of an earlier yard.
    RemoveMachine(Owned),
    RemoveServer(Recorded),
    EndService,
    /// A phone or another computer.
    Device(App),
}
impl Do {
    /// It changes the yard, so it needs the host.
    pub fn needs_host(&self) -> bool {
        matches!(
            self,
            Self::Allow | Self::UseKey(_) | Self::Connect(_) | Self::Device(_)
        )
    }
}

/// What goes on by itself after an operation succeeded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    /// This computer was let in, and the user had asked for the connection.
    Connect {
        key: ComputerKey,
        name: Option<String>,
    },
    /// The plan of the start follows the stop.
    Start,
    Restarted,
}

/// Where a pairing link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum To {
    /// Orca on this computer gets it, under this name.
    Orca(String),
    /// The clipboard, for another device.
    Clipboard,
}
/// A plan for a link. The host names the command.
#[derive(Clone, Debug)]
pub struct Pair {
    pub pairing: Pairing,
    pub to: To,
}

/// The yard that something is done for, and what its host said last.
#[derive(Clone)]
pub struct Target {
    pub connection: Option<String>,
    pub name: String,
    pub yard: YardRef,
    pub herdr: Running,
    pub orca: Running,
    pub listed: Option<Listed>,
    /// Where Orca answers through Tailscale.
    pub port: Option<(String, u16)>,
}

/// What this computer knows about one yard. None is a question that nobody asked.
#[derive(Clone, Default)]
pub struct Look {
    pub keys: Option<Keys>,
    pub route: Option<Route>,
    pub login: Option<Result<Login, NativeError>>,
    pub linked: Option<Result<Linked, herdr::Failed>>,
    pub own: Option<Recorded>,
    pub earlier: Option<EarlierServers>,
    pub servers: Option<Result<Vec<Server>, orca::Failed>>,
    pub reach: Option<Reach>,
    pub port: Option<bool>,
    /// The files of Veranda about this yard could not be read.
    pub trouble: Option<NativeError>,
}
impl Look {
    fn take(client: &Client, target: &Target, ask: bool) -> Self {
        let mut look = Self {
            keys: client.computer_keys().ok(),
            ..Self::default()
        };
        let routes = match client.routes() {
            Ok(routes) => routes,
            Err(error) => {
                look.trouble = Some(error);
                return look;
            }
        };
        match routes.route(&target.yard) {
            Ok(route) => look.route = route,
            Err(error) => look.trouble = Some(error),
        }
        if target.herdr != Running::YardStopped {
            look.login = look.route.as_ref().map(Route::login);
        }
        if ask && target.herdr == Running::Yes {
            let login = look.login.as_ref().and_then(|login| login.as_ref().ok());
            look.linked = match Herdr::find() {
                Ok(Some(herdr)) => Some(herdr.linked(look.route.as_ref(), login)),
                Ok(None) => Some(Err(herdr::Failed::NotInstalled)),
                Err(_) => None,
            };
        }
        if target.orca == Running::Yes {
            look.own = routes.orca(&target.yard).unwrap_or_default();
            look.earlier = routes.earlier_orca(&target.yard).ok();
            if let Some((host, port)) = &target.port {
                look.port = orca::port_answers(host, *port);
            }
            match Orca::find() {
                Ok(Some(orca)) => {
                    look.reach = look.own.as_ref().map(|own| orca.reach(own));
                    look.servers = Some(orca.servers());
                }
                Ok(None) => look.servers = Some(Err(orca::Failed::NotInstalled)),
                Err(_) => {}
            }
        }
        look
    }
    /// A look that did not ask Herdr keeps its last answer about the same way.
    pub fn after(mut self, before: Option<&Self>) -> Self {
        if let Some(before) = before.filter(|before| before.route == self.route) {
            if self.linked.is_none() {
                self.linked.clone_from(&before.linked);
            }
        }
        self
    }
    /// The key for a connection: the chosen one, that of the way, or the best one to offer.
    pub fn key(&self, listed: Option<&Listed>) -> Option<ComputerKey> {
        let keys = self.keys.as_ref()?;
        let way = self.route.as_ref().map(|route| route.fingerprint());
        match way {
            Some(way) => keys.get(way).cloned(),
            None => keys.offered(listed).cloned(),
        }
    }
    /// The entry of Veranda in Herdr that keeps the yard in use.
    pub fn holds(&self) -> Option<&Owned> {
        match self.linked.as_ref()?.as_ref().ok()? {
            Linked::Yes(Entry::Ours(own)) | Linked::Unresolved(Some(Entry::Ours(own))) => Some(own),
            _ => None,
        }
    }
}

/// What the window keeps about the open yard.
#[derive(Default)]
pub struct Memory {
    pub look: Option<Look>,
    /// Why Herdr refused the last connection.
    pub refused: Option<herdr::Failed>,
    /// The yard was restarted because of its SSH.
    pub restarted: bool,
    /// Why its last start was refused.
    pub start_refused: Option<NativeError>,
    /// What is done now, for which app.
    pub working: Option<(App, String)>,
    /// What came of it, if there is something to do.
    pub said: Option<(App, String)>,
}
impl Memory {
    pub fn looked(&mut self, look: Look) {
        let accepted = matches!(
            look.login,
            Some(Ok(Login::Accepted { .. } | Login::NoHerdr))
        );
        self.restarted &= !accepted;
        self.look = Some(look.after(self.look.as_ref()));
    }
    /// In the form of the page.
    pub fn connections(&self, target: &Target) -> Connections {
        let mut now = Connections {
            herdr: Link::Looking,
            orca: Link::Looking,
            start_refused: self.start_refused.clone(),
            working: self.working.clone(),
            said: self.said.clone(),
            ..Connections::default()
        };
        let Some(look) = &self.look else {
            return now;
        };
        if let (Some(error), None) = (&look.trouble, &now.said) {
            now.said = Some((App::Herdr, error.plain()));
        }
        let keys = look.keys.as_ref();
        now.keys = keys.map(|keys| {
            let keys = keys.keys.iter();
            keys.map(|key| key.fingerprint.clone()).collect()
        });
        now.herdr = match &look.linked {
            Some(Ok(Linked::Yes(Entry::Ours(own)))) => Link::Connected(own.name().into()),
            Some(Ok(Linked::Yes(Entry::Users(name)))) => Link::Connected(name.clone()),
            Some(Ok(Linked::Absent | Linked::Unresolved(None))) => Link::NotConnected,
            Some(_) => Link::Unknown,
            None if look.route.is_some() => Link::Unasked,
            None => Link::Never,
        };
        now.ours = look.holds().is_some() || look.route.is_some();
        now.herdr_checks = checks::herdr(&HerdrFacts {
            running: target.herdr,
            start_refused: self.start_refused.as_ref(),
            restarted: self.restarted,
            keys,
            listed: target.listed.as_ref(),
            route: look.route.as_ref(),
            login: look.login.as_ref(),
            linked: look.linked.as_ref(),
            refused: self.refused.as_ref(),
            projects: None,
        });
        let servers = look
            .servers
            .as_ref()
            .and_then(|servers| servers.as_ref().ok());
        now.orca_port = look.port;
        now.orca = match (servers, &look.own) {
            (None, _) => Link::Unknown,
            (Some(servers), Some(own)) => {
                let listed = servers.iter().find(|server| server.id == own.id());
                match listed {
                    Some(server) if look.reach == Some(Reach::Connected) => {
                        Link::Connected(server.name.clone())
                    }
                    Some(_) => Link::Unknown,
                    None => Link::NotConnected,
                }
            }
            (Some(servers), None) if servers.is_empty() => Link::NotConnected,
            (Some(_), None) => Link::Never,
        };
        now.orca_checks = checks::orca(&OrcaFacts {
            running: target.orca,
            start_refused: self.start_refused.as_ref(),
            port: look.port,
            own: look.own.as_ref(),
            earlier: look.earlier.as_ref(),
            servers: look.servers.as_ref(),
            reach: look.reach,
            projects: None,
        });
        now
    }
}

/// One thing at a time that the worker does on this computer.
#[derive(Clone)]
pub enum Job {
    Look {
        ask: bool,
    },
    CreateKey,
    /// Puts the yard into Herdr. Without a name the user is asked for one.
    Connect {
        key: ComputerKey,
        name: Option<String>,
    },
    /// What a disconnection would remove.
    Find(App),
    RemoveMachine {
        own: Owned,
        earlier: bool,
    },
    RemoveServer {
        server: Recorded,
        earlier: bool,
    },
    EndService,
    /// What another device needs to reach the yard.
    Device,
    /// A public key from another device.
    Paste(String),
    Open(App),
}
impl Job {
    /// What the row says meanwhile.
    pub fn working(&self) -> Option<(App, String)> {
        Some(match self {
            Self::CreateKey => (App::Herdr, "Creating a key…".into()),
            Self::Connect { .. } => (App::Herdr, "Connecting Herdr on this computer…".into()),
            Self::RemoveMachine { .. } => (App::Herdr, "Removing the entry from Herdr…".into()),
            Self::RemoveServer { .. } => (App::Orca, "Removing the server from Orca…".into()),
            Self::EndService => (App::Herdr, "Ending the Herdr service…".into()),
            Self::Look { ask: true } => (App::Herdr, "Asking Herdr on this computer…".into()),
            _ => return None,
        })
    }
}

/// How a job ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The look says the rest.
    Looked,
    Done(String),
    /// The user has to do something; the row shows it.
    Problem(App, String),
    /// Herdr refused the connection.
    Refused(herdr::Failed),
    /// The yard needs another name in Herdr, and why.
    Name(&'static str),
    /// What a disconnection removes.
    Machine(Linked),
    Server(Option<Recorded>),
    Device(OtherDevice),
    NoDevice(String),
    Key {
        public: String,
        fingerprint: String,
    },
    NoKey(String),
}
pub struct Answer {
    pub outcome: Outcome,
    /// How things are after it.
    pub look: Option<Look>,
}

pub fn run(client: &Arc<Client>, target: &Target, job: Job) -> Answer {
    // A look that follows a press may ask Herdr, and what was done needs its last word.
    let ask = match &job {
        Job::Look { ask } => Some(*ask),
        Job::CreateKey => Some(false),
        Job::Connect { .. } | Job::RemoveMachine { .. } => Some(true),
        Job::RemoveServer { .. } => Some(false),
        // A look would start the service at once again.
        Job::EndService | Job::Find(_) | Job::Device | Job::Paste(_) | Job::Open(_) => None,
    };
    let outcome = carry_out(client, target, job);
    Answer {
        outcome,
        look: ask.map(|ask| Look::take(client, target, ask)),
    }
}

fn carry_out(client: &Arc<Client>, target: &Target, job: Job) -> Outcome {
    let problem = |app: App| move |error: NativeError| Outcome::Problem(app, error.plain());
    let scope = || (target.connection.clone(), target.name.clone());
    match job {
        Job::Look { .. } => Outcome::Looked,
        Job::CreateKey => client
            .create_computer_key()
            .map_or_else(problem(App::Herdr), |_| {
                Outcome::Done("This computer has a key for yards now.".into())
            }),
        Job::Connect { name: None, .. } => Outcome::Name(NO_NAME),
        Job::Connect {
            key,
            name: Some(name),
        } => {
            let herdr = match Herdr::find() {
                Ok(Some(herdr)) => herdr,
                Ok(None) => return Outcome::Refused(herdr::Failed::NotInstalled),
                Err(error) => return problem(App::Herdr)(error),
            };
            let (connection, yard) = scope();
            match client.prepare_route(connection, yard, &key) {
                Ok(route) => connected(herdr.connect(&route, &name, target.herdr), &target.name),
                Err(error) => problem(App::Herdr)(error),
            }
        }
        Job::Find(App::Herdr) => {
            let route = client
                .routes()
                .and_then(|routes| routes.route(&target.yard));
            let route = match route {
                Ok(route) => route,
                Err(error) => return problem(App::Herdr)(error),
            };
            let login = route.as_ref().and_then(|route| route.login().ok());
            match Herdr::find() {
                Ok(Some(herdr)) => herdr
                    .linked(route.as_ref(), login.as_ref())
                    .map_or_else(Outcome::Refused, Outcome::Machine),
                Ok(None) => Outcome::Refused(herdr::Failed::NotInstalled),
                Err(error) => problem(App::Herdr)(error),
            }
        }
        Job::Find(App::Orca) => client
            .routes()
            .and_then(|routes| routes.orca(&target.yard))
            .map_or_else(problem(App::Orca), Outcome::Server),
        Job::RemoveMachine { own, earlier } => remove_machine(client, target, &own, earlier),
        Job::RemoveServer { server, earlier } => remove_server(client, target, &server, earlier),
        Job::EndService => match Herdr::find() {
            Ok(Some(herdr)) => herdr.end_service().map_or_else(Outcome::Refused, |()| {
                Outcome::Done(
                    "The Herdr service ended. Open Herdr, then choose “Check again”.".into(),
                )
            }),
            Ok(None) => Outcome::Refused(herdr::Failed::NotInstalled),
            Err(error) => problem(App::Herdr)(error),
        },
        Job::Device => {
            let (connection, yard) = scope();
            client
                .other_device(connection, yard)
                .map_or_else(|error| Outcome::NoDevice(error.plain()), Outcome::Device)
        }
        Job::Paste(text) => keys::pasted(&text).map_or_else(
            |error| Outcome::NoKey(error.plain()),
            |(public, fingerprint)| Outcome::Key {
                public,
                fingerprint,
            },
        ),
        Job::Open(app) => match app {
            App::Herdr => open::herdr(),
            App::Orca => open::orca(),
        }
        .map_or_else(problem(app), |()| Outcome::Looked),
    }
}

/// The record is the proof that the entry is one of Veranda, so it goes last.
fn remove_machine(client: &Client, target: &Target, own: &Owned, earlier: bool) -> Outcome {
    let problem = |error: NativeError| Outcome::Problem(App::Herdr, error.plain());
    let (herdr, routes) = match (Herdr::find(), client.routes()) {
        (Ok(Some(herdr)), Ok(routes)) => (herdr, routes),
        (Ok(None), _) => return Outcome::Refused(herdr::Failed::NotInstalled),
        (Err(error), _) | (_, Err(error)) => return problem(error),
    };
    // The way that was there when the entry was.
    let route = match routes.route(&target.yard) {
        Ok(route) => route,
        Err(error) => return problem(error),
    };
    if let Err(failed) = herdr.remove(own) {
        return Outcome::Refused(failed);
    }
    let forgotten = match &route {
        Some(route) if earlier => routes.forget_earlier_route(route, own),
        Some(route) => routes.forget(route),
        None => Ok(()),
    };
    match forgotten {
        Ok(()) if earlier => Outcome::Done(format!("Removed “{}” from Herdr.", own.name())),
        Ok(()) => Outcome::Done(disconnected(App::Herdr, &target.name)),
        Err(error) => problem(error),
    }
}
fn remove_server(client: &Client, target: &Target, server: &Recorded, earlier: bool) -> Outcome {
    let problem = |text: String| Outcome::Problem(App::Orca, text);
    let (orca, routes) = match (Orca::find(), client.routes()) {
        (Ok(Some(orca)), Ok(routes)) => (orca, routes),
        (Ok(None), _) => return problem(orca_failed(&orca::Failed::NotInstalled).into()),
        (Err(error), _) | (_, Err(error)) => return problem(error.plain()),
    };
    if let Err(failed) = orca.remove(server) {
        return problem(orca_failed(&failed).into());
    }
    let forgotten = if earlier {
        routes.forget_earlier_server(&target.yard, server)
    } else {
        routes.forget_server(&target.yard, server)
    };
    match forgotten {
        Ok(()) if earlier => Outcome::Done(format!("Removed “{}” from Orca.", server.name())),
        Ok(()) => Outcome::Done(disconnected(App::Orca, &target.name)),
        Err(error) => problem(error.plain()),
    }
}
fn disconnected(app: App, yard: &str) -> String {
    format!(
        "{} on this computer is disconnected from yard {yard}.",
        app.name()
    )
}

const NO_NAME: &str = "Choose a name for this yard in Herdr.";

/// What Herdr made of the wish to connect.
pub fn connected(answer: Connected, yard: &str) -> Outcome {
    let problem = |text: &str| Outcome::Problem(App::Herdr, text.into());
    match answer {
        Connected::Is { linked, added } => match linked {
            Linked::Yes(entry) => {
                let name = match &entry {
                    Entry::Ours(own) => own.name(),
                    Entry::Users(name) => name,
                };
                Outcome::Done(if added {
                    format!("Connected yard {yard} to Herdr as “{name}”.")
                } else {
                    format!("Herdr has yard {yard} already, as “{name}”.")
                })
            }
            Linked::Unresolved(Some(_)) => {
                problem("Herdr has the yard and is still connecting to it. Choose “Check again” in a moment.")
            }
            // The checks name what is in the way, with the button for it.
            Linked::No(..) | Linked::Earlier(_) | Linked::Absent | Linked::Unresolved(None) => {
                Outcome::Looked
            }
        },
        Connected::NameTaken => Outcome::Name("Herdr has another machine with this name. Choose another one."),
        Connected::NameInvalid => Outcome::Name(NAME_FORM),
        Connected::NotRunning(_) => problem("Herdr does not run in this yard, so nothing was connected."),
        Connected::NoLogin(_) => Outcome::Looked,
        Connected::NotCurrent(error) => Outcome::Problem(App::Herdr, error.plain()),
        Connected::Failed(failed) => Outcome::Refused(failed),
    }
}

/// Why Herdr did not do it. None if a check says it with its button.
pub fn refused(failed: &herdr::Failed) -> Option<&'static str> {
    use herdr::Failed;
    Some(match failed {
        Failed::NeedsLogin => return None,
        Failed::NotInstalled => {
            "The command of Herdr was not found on this computer. Install Herdr again."
        }
        Failed::TimedOut => {
            "Herdr did not answer in time. Choose “Check again” to see what it did."
        }
        Failed::NotRunning => "Herdr on this computer did not start. Open it, then try again.",
        Failed::Unclear => "Herdr gave no clear answer. Choose “Check again” to see what it did.",
        Failed::Unreachable => "Herdr could not reach the yard.",
        Failed::NeedsUpdate => {
            "The versions of Herdr here and in the yard do not fit. Update the older one."
        }
        Failed::NotInYard => "The yard has no Herdr.",
        Failed::AlreadyAdded => {
            "Herdr says that it has this yard, but does not list it. Open Herdr to see it."
        }
        Failed::Changed => {
            "The entry in Herdr has changed since it was shown. Nothing was done with it."
        }
    })
}
fn orca_failed(failed: &orca::Failed) -> &'static str {
    match failed {
        orca::Failed::NotInstalled => "The command of Orca was not found on this computer.",
        orca::Failed::TimedOut => "Orca did not answer in time.",
        orca::Failed::Unclear => "Orca gave no clear answer.",
    }
}

/// What a link did after the yard had issued it.
pub fn paired(answer: &Paired, yard: &str) -> Outcome {
    let problem = |text: String| Outcome::Problem(App::Orca, text);
    match answer {
        Paired::Added(_) => Outcome::Done(format!("Added yard {yard} to Orca on this computer.")),
        // The operation says it.
        Paired::Unchanged(_) | Paired::Unknown(_) => Outcome::Looked,
        Paired::Unconfirmed(error) => problem(error.plain()),
        Paired::NotAdded(failed) => problem(format!(
            "{} The yard was not added. {}",
            orca_failed(failed),
            orca::LINK_STILL_VALID
        )),
        Paired::NotNoted(server, error) => problem(format!(
            "Orca has it as “{}”. {}",
            server.name,
            error.plain()
        )),
    }
}

/// The name that Orca gets for a yard; Veranda adds an ending to it.
pub fn orca_name(yard: &str) -> String {
    let fits = |character: char| match character.to_ascii_lowercase() {
        plain @ ('a'..='z' | '0'..='9' | '.' | '_' | '-') => plain,
        _ => '-',
    };
    let name: String = yard.chars().map(fits).take(32).collect();
    let name = name.trim_start_matches(['.', '_', '-']);
    if name.is_empty() { "yard" } else { name }.into()
}

/// What a disconnection asks before it does anything, or why there is nothing to remove.
pub fn leaving(found: &Linked, yard: &str) -> Result<Owned, String> {
    match found {
        Linked::Yes(Entry::Ours(own))
        | Linked::No(Entry::Ours(own), _)
        | Linked::Unresolved(Some(Entry::Ours(own))) => Ok(own.clone()),
        Linked::Yes(Entry::Users(name))
        | Linked::No(Entry::Users(name), _)
        | Linked::Unresolved(Some(Entry::Users(name))) => Err(format!(
            "You added yard {yard} to Herdr yourself, as “{name}”. Remove it there."
        )),
        Linked::Earlier(_) | Linked::Absent => Err(format!(
            "Herdr on this computer is not connected to yard {yard}. Close VS Code windows and terminals of the yard, and look at the other computers that use it."
        )),
        Linked::Unresolved(None) => Err(format!(
            "Veranda did not connect yard {yard} to Herdr on this computer. Look at the machines that Herdr lists."
        )),
    }
}

#[cfg(test)]
#[path = "linking_tests.rs"]
mod tests;
