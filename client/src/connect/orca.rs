//! Orca on this computer, through its command `orca-ide`, and the link that connects it.
//!
//! The link gives access to the yard. It passes from the protected stream to Orca in one call and is
//! never shown, logged, stored or part of an error. Orca takes it only as an argument, so other
//! users of this computer can see it for the length of that call; this is accepted.
use super::route::{Routes, Server};
use super::tool::{self, After, Failure, Ran};
use super::{valid_name, YardRef};
use crate::client::OperationPlan;
use crate::local_fleet::NativeError;
use crate::protected::{self, Outcome, Secret};
use serde::Deserialize;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const LIST: Duration = Duration::from_secs(20);
const ADD: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 40 });
const PORT: Duration = Duration::from_secs(5);
/// The link of a stream can be longer; one that Orca takes is far shorter.
const MAX_LINK: usize = 16 * 1024;

/// What the confirmation of the plan has to say, because the owner's plan may not.
pub const ENDS: &str =
    "Orca restarts in the yard. Agents and terminals that run inside its service end.";
/// Only for [`Paired::NotAdded`].
pub const LINK_STILL_VALID: &str = "The link that the yard issued for this is still valid.";

/// What `resource.list` says about an app that connects with a link.
#[derive(Clone, Debug)]
pub struct Pairing {
    pub command: String,
    pub verb: String,
    /// `client.endpoint.route`
    pub route: Option<String>,
}
impl Pairing {
    pub(crate) fn require(&self) -> Result<(), NativeError> {
        if self.route.as_deref() == Some("tailscale") {
            Ok(())
        } else {
            Err(NativeError::new(
                "pairing_needs_tailscale",
                "Orca connects only through Tailscale. This server has no Tailscale address for it.",
            ))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failed {
    /// `orca-ide` is not on this computer.
    NotInstalled,
    TimedOut,
    /// Orca refused, or its answer is not one that Veranda knows.
    Unclear,
}

/// Whether Orca reaches a server. Only this proves a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Connected,
    Unreachable,
    /// The server does not accept this computer any more.
    Refused,
    Unknown,
}

#[derive(Deserialize)]
struct Answer<T> {
    ok: bool,
    result: Option<T>,
    error: Option<Fault>,
}
#[derive(Deserialize)]
struct Fault {
    code: Option<String>,
}
#[derive(Deserialize)]
struct Listed {
    environments: Vec<Saved>,
}
/// Orca sends more about a server than the entry of Veranda keeps.
#[derive(Deserialize)]
struct Saved {
    id: String,
    name: String,
}

/// The answer to `add`. Its other members are skipped, not kept.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Added {
    #[serde(default)]
    updated_existing: bool,
    environment: Saved,
}
/// The answer to `status` about a saved server. The one about Orca on this computer has the same
/// form and another kind of target.
#[derive(Deserialize)]
struct Status {
    target: Target,
    runtime: Runtime,
}
#[derive(Deserialize)]
struct Target {
    kind: String,
    /// The name that was asked for.
    environment: Option<String>,
}
#[derive(Deserialize)]
struct Runtime {
    reachable: bool,
}

/// A reviewed plan for a new link and what to do with it.
pub struct Plan {
    pub(crate) plan: protected::Plan,
    pub(crate) yard: YardRef,
    pub(crate) routes: Routes,
}

/// How a confirmed connection ended.
pub enum Paired {
    /// Orca saved the server. That it is reachable needs [`Orca::reach`]; until then the link may
    /// still be valid.
    Added(Server),
    /// No link was issued and nothing changed.
    Unchanged(NativeError),
    /// The yard may have restarted Orca, and no link arrived. Read the apps of the yard again.
    Unknown(NativeError),
    /// Orca was given the link, and nothing proves what it did with it. The error says where to
    /// look. Say nothing about the link.
    Unconfirmed(NativeError),
    /// The link was never given to Orca. Say [`LINK_STILL_VALID`].
    NotAdded(Failed),
    /// Orca has the server, but Veranda could not note that it belongs to this yard.
    NotNoted(Server, NativeError),
}

impl Plan {
    pub fn review(&self) -> &OperationPlan {
        self.plan.review()
    }
    /// Issues the link and gives it to Orca at once. Nothing is issued if Orca does not answer.
    /// The server gets `name` with an ending that no other one has, by which its entry is known.
    pub fn confirm(self, orca: &Orca, name: &str) -> Paired {
        if !valid_name(name) {
            return Paired::Unchanged(NativeError::new(
                "app_name_invalid",
                "Use at most 32 characters: small letters, digits, dots, dashes and underscores, with a letter or digit first.",
            ));
        }
        // This runs Orca, so a missing one is noticed while there is no link.
        let (before, own) = match (orca.servers(), self.routes.orca(&self.yard)) {
            (Ok(servers), Ok(own)) => (servers, own),
            (Err(_), _) => {
                return Paired::Unchanged(NativeError::new(
                    "orca_unavailable",
                    "Veranda could not ask Orca on this computer, so no link was issued.",
                ))
            }
            (_, Err(error)) => return Paired::Unchanged(error),
        };
        let name = match unique(name) {
            Ok(name) => name,
            Err(error) => return Paired::Unchanged(error),
        };
        let link = match self.plan.confirm(None) {
            Outcome::Done(Some(link)) => link,
            // The stream answers a pairing without a link as unknown itself.
            Outcome::Done(None) => return Paired::Unknown(crate::transport::invalid()),
            Outcome::Unchanged(error) => return Paired::Unchanged(error),
            Outcome::Unknown(error) => return Paired::Unknown(error),
        };
        let server = match orca.add(&name, link, &before, own.as_ref()) {
            Ok(Some(server)) => server,
            Ok(None) => {
                return Paired::Unconfirmed(NativeError::new(
                    "orca_result_unknown",
                    format!("Orca did not confirm the new server. Look for \"{name}\" in the list of remote servers in Orca before you connect again."),
                ))
            }
            Err(error) => return Paired::NotAdded(error),
        };
        match self.routes.set_orca(&self.yard, server.clone()) {
            Ok(()) => Paired::Added(server),
            Err(error) => Paired::NotNoted(server, error),
        }
    }
    /// Issues the link for another device: put it on the clipboard for one paste, clear the
    /// clipboard after a minute, and never show it.
    pub fn confirm_for_clipboard(self) -> Outcome {
        self.plan.confirm(None)
    }
}

pub struct Orca {
    program: PathBuf,
}

impl Orca {
    /// None if it is not in the usual places. An AppImage can be anywhere.
    pub fn find() -> Result<Option<Self>, NativeError> {
        let places = ["/opt/Orca/resources/bin/orca-ide".into()];
        Ok(tool::find("orca-ide", &places)?.map(Self::at))
    }
    pub(super) fn at(program: PathBuf) -> Self {
        Self { program }
    }

    fn run(&self, arguments: &[&str]) -> Result<Ran, Failed> {
        let mut command = Command::new(&self.program);
        environment(&mut command);
        command.args(arguments).arg("--json");
        tool::run(&mut command, None, LIST, After::Leave).map_err(Failed::from)
    }

    pub fn servers(&self) -> Result<Vec<Server>, Failed> {
        let ran = self.run(&["environment", "list"])?;
        match ran.json::<Answer<Listed>>() {
            Some(Answer {
                ok: true,
                result: Some(listed),
                ..
            }) if ran.code == Some(0) => Ok(listed
                .environments
                .into_iter()
                .map(|server| Server {
                    id: server.id,
                    name: server.name,
                })
                .collect()),
            _ => Err(Failed::Unclear),
        }
    }

    /// Gives the link to Orca and drops it. None if nothing proves that Orca took it; an error only
    /// if Orca never had it.
    fn add(
        &self,
        name: &str,
        link: Secret,
        before: &[Server],
        own: Option<&Server>,
    ) -> Result<Option<Server>, Failed> {
        let bytes = link.expose();
        if !(1..=MAX_LINK).contains(&bytes.len())
            || bytes[0] == b'-'
            || !bytes.iter().all(u8::is_ascii_graphic)
        {
            return Err(Failed::Unclear);
        }
        // An accepted exception from the rule that Veranda runs no shell: Orca takes the link only
        // as an argument, and a `Command` keeps its arguments in memory that it does not overwrite.
        // This constant script reads the link from a pipe and becomes Orca, so this process never
        // has it as an argument. Nothing is put into its text.
        const HAND_OVER: &str =
            r#"unset link; IFS= read -r link; exec "$@" --pairing-code "$link" --json </dev/null"#;
        let mut line = Vec::with_capacity(bytes.len() + 1);
        line.extend_from_slice(bytes);
        line.push(b'\n');
        let line = Secret::new(line);
        drop(link);
        let mut command = Command::new("/bin/sh");
        environment(&mut command);
        command
            .args(["-c", HAND_OVER, "sh"])
            .arg(&self.program)
            .args(["environment", "add", "--name", name]);
        let ran = tool::run(&mut command, Some(&line), ADD, After::EndGroup);
        drop(line);
        let ran = match ran {
            // The shell itself. That it could not become Orca (126, 127) proves nothing: Orca can end
            // with the same status.
            Err(Failure::NotStarted) => return Err(Failed::NotInstalled),
            Err(Failure::TimedOut) => None,
            Ok(ran) => Some(ran),
        };
        let answer = ran.and_then(|ran| ran.json::<Answer<Added>>());
        let added = answer
            .filter(|answer| answer.ok)
            .and_then(|answer| answer.result);
        // What Orca lists now counts, not its exit status. Other servers may have come too.
        let Ok(after) = self.servers() else {
            return Ok(None);
        };
        if let Some(server) = named(&after, name) {
            let new = !before.iter().any(|old| old.id == server.id);
            let same = added
                .as_ref()
                .is_none_or(|added| added.environment.id == server.id);
            return Ok((new && same).then(|| server.clone()));
        }
        // Orca renews a server that it has already and keeps its name. Then its own answer has to
        // name the server that Veranda noted for this yard.
        let renewed = added.filter(|added| {
            added.updated_existing && own.is_some_and(|own| own.id == added.environment.id)
        });
        Ok(renewed.and_then(|added| current(&after, &added.environment.id).cloned()))
    }

    /// Asks under the name that the server has now, which the user can change in Orca.
    pub fn reach(&self, server: &Server) -> Reach {
        let now = || current(&self.servers().ok()?, &server.id).cloned();
        let Some(asked) = now() else {
            return Reach::Unknown;
        };
        let Ok(ran) = self.run(&["status", "--environment", &asked.name]) else {
            return Reach::Unknown;
        };
        let Some(answer) = ran.json::<Answer<Status>>() else {
            return Reach::Unknown;
        };
        // Still the same server under this name, or the answer is about another one.
        if now().as_ref() != Some(&asked) {
            return Reach::Unknown;
        }
        let code = answer.error.and_then(|error| error.code);
        match (answer.result, code.as_deref()) {
            (Some(status), None)
                if answer.ok
                    && ran.code == Some(0)
                    && status.target.kind == "environment"
                    && status.target.environment.as_ref() == Some(&asked.name)
                    && status.runtime.reachable =>
            {
                Reach::Connected
            }
            (None, Some("unauthorized")) => Reach::Refused,
            (None, Some("remote_runtime_unavailable")) => Reach::Unreachable,
            _ => Reach::Unknown,
        }
    }

    /// Removes one server from Orca on this computer, whatever its name is now. The yard keeps
    /// accepting it until its access is removed there, which Subyard does not offer yet.
    pub fn remove(&self, server: &Server) -> Result<(), Failed> {
        let listed = |servers: &[Server]| servers.iter().any(|listed| listed.id == server.id);
        let servers = self.servers()?;
        if !listed(&servers) {
            return Ok(());
        }
        // Two servers can have one name, and then this could be the other one.
        let now = current(&servers, &server.id).ok_or(Failed::Unclear)?;
        self.run(&["environment", "rm", "--environment", &now.name])?;
        if listed(&self.servers()?) {
            Err(Failed::Unclear)
        } else {
            Ok(())
        }
    }
}

/// The only server with this name.
fn named<'a>(servers: &'a [Server], name: &str) -> Option<&'a Server> {
    let mut named = servers.iter().filter(|server| server.name == name);
    named.next().filter(|_| named.next().is_none())
}
/// The server with this ID, if no other one has its name.
fn current<'a>(servers: &'a [Server], id: &str) -> Option<&'a Server> {
    let server = servers.iter().find(|server| server.id == id)?;
    // `status` and `environment rm` take an ID for a name too.
    let other = |other: &Server| other.id == server.name;
    named(servers, &server.name).filter(|_| !servers.iter().any(other))
}
/// At most 32 characters, as [`valid_name`] wants it.
fn unique(name: &str) -> Result<String, NativeError> {
    let random = super::route::random()?;
    Ok(format!("{}-{}", &name[..name.len().min(23)], &random[..8]))
}
/// What Orca needs to find the files of this user, and nothing else of this process. All calls get
/// the same, so that they mean the same Orca.
fn environment(command: &mut Command) {
    const KEPT: [&str; 10] = [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "LANG",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_RUNTIME_DIR",
    ];
    command.env_clear();
    command.envs(
        KEPT.iter()
            .filter_map(|name| Some((name, std::env::var_os(name)?))),
    );
}

impl From<Failure> for Failed {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NotStarted => Self::NotInstalled,
            Failure::TimedOut => Self::TimedOut,
        }
    }
}

/// Whether the port of the server answers this computer; None if that could not be tried.
pub fn port_answers(host: &str, port: u16) -> Option<bool> {
    let (sender, receiver) = mpsc::channel();
    let host = host.to_owned();
    // The lookup of a name has no limit of its own.
    thread::spawn(move || {
        let answers = (host.as_str(), port).to_socket_addrs().map(|addresses| {
            addresses
                .take(4)
                .any(|address| TcpStream::connect_timeout(&address, PORT).is_ok())
        });
        let _ = sender.send(answers.unwrap_or(false));
    });
    receiver.recv_timeout(PORT * 4 + PORT).ok()
}
