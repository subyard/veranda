//! Orca on this computer, through its command `orca-ide`, and the link that connects it.
//!
//! The link gives access to the yard. It passes from the protected stream to Orca in one call and is
//! never shown, logged, stored or part of an error. Orca takes it only as an argument, so other
//! users of this computer can see it for the length of that call; this is accepted.
use super::route::{Routes, Server};
use super::tool::{self, Failure, Ran};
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
/// What a failed call leaves behind.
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

/// The parts of an answer to `add` that were seen. Its other members are skipped, not kept.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Added {
    #[serde(default)]
    updated_existing: bool,
    environment: Option<Saved>,
    id: Option<String>,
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
    /// A link was issued and Orca did not take it. Say [`LINK_STILL_VALID`].
    NotAdded(Failed),
    /// Orca has the server, but Veranda could not note that it belongs to this yard.
    NotNoted(Server, NativeError),
}

impl Plan {
    pub fn review(&self) -> &OperationPlan {
        self.plan.review()
    }
    /// Issues the link and gives it to Orca at once. Nothing is issued if Orca is missing or has
    /// another server of this name.
    pub fn confirm(self, orca: &Orca, name: &str) -> Paired {
        if !valid_name(name) {
            return Paired::Unchanged(NativeError::new(
                "app_name_invalid",
                "Use at most 32 characters: small letters, digits, dots, dashes and underscores, with a letter or digit first.",
            ));
        }
        let before = match (orca.servers(), self.routes.orca(&self.yard)) {
            (Ok(servers), Ok(own)) => {
                // Orca renews the entry of the same server in place.
                let other = |server: &Server| {
                    server.name == name && own.as_ref().is_none_or(|own| own.id != server.id)
                };
                if servers.iter().any(other) {
                    return Paired::Unchanged(NativeError::new(
                        "app_name_taken",
                        "Orca has another server with this name. Choose another name.",
                    ));
                }
                servers
            }
            (Err(_), _) => {
                return Paired::Unchanged(NativeError::new(
                    "orca_unavailable",
                    "Veranda could not ask Orca on this computer, so no link was issued.",
                ))
            }
            (_, Err(error)) => return Paired::Unchanged(error),
        };
        let link = match self.plan.confirm(None) {
            Outcome::Done(Some(link)) => link,
            // The stream answers a pairing without a link as unknown itself.
            Outcome::Done(None) => return Paired::Unknown(crate::transport::invalid()),
            Outcome::Unchanged(error) => return Paired::Unchanged(error),
            Outcome::Unknown(error) => return Paired::Unknown(error),
        };
        let server = match orca.add(name, link, &before) {
            Ok(server) => server,
            Err(error) => return Paired::NotAdded(error),
        };
        match self.routes.set_orca(&self.yard, Some(server.clone())) {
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
        command.args(arguments).arg("--json");
        tool::run(&mut command, None, LIST).map_err(Failed::from)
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

    /// Gives the link to Orca and drops it.
    fn add(&self, name: &str, link: Secret, before: &[Server]) -> Result<Server, Failed> {
        let bytes = link.expose();
        if !(1..=MAX_LINK).contains(&bytes.len())
            || bytes[0] == b'-'
            || !bytes.iter().all(u8::is_ascii_graphic)
        {
            return Err(Failed::Unclear);
        }
        // A `Command` keeps its arguments in memory that it does not overwrite. The shell gets the
        // link through a pipe instead and becomes Orca, so this process never has it as an argument.
        const HAND_OVER: &str =
            r#"unset link; IFS= read -r link; exec "$@" --pairing-code "$link" --json </dev/null"#;
        let mut line = Vec::with_capacity(bytes.len() + 1);
        line.extend_from_slice(bytes);
        line.push(b'\n');
        let line = Secret::new(line);
        drop(link);
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", HAND_OVER, "sh"])
            .arg(&self.program)
            .args(["environment", "add", "--name", name]);
        let ran = tool::run(&mut command, Some(&line), ADD);
        drop(line);
        let (failure, added) = match ran {
            Ok(ran) if ran.code == Some(126) || ran.code == Some(127) => {
                return Err(Failed::NotInstalled)
            }
            Ok(ran) => (
                Failed::Unclear,
                ran.json::<Answer<Added>>()
                    .filter(|answer| answer.ok)
                    .and_then(|answer| answer.result),
            ),
            Err(failure) => (failure.into(), None),
        };
        // What Orca lists now counts, not its exit status.
        let after = self.servers().map_err(|_| failure.clone())?;
        let new = |server: &&Server| !before.iter().any(|old| old.id == server.id);
        if let Some(server) = after.iter().find(new) {
            return Ok(server.clone());
        }
        // Orca renews a server that it has already and keeps its old name.
        let renewed = added.filter(|added| added.updated_existing);
        let id = renewed.and_then(|added| {
            added
                .id
                .or(added.environment.map(|environment| environment.id))
        });
        let renewed = after.iter().find(|server| Some(&server.id) == id.as_ref());
        renewed.cloned().ok_or(failure)
    }

    pub fn reach(&self, server: &Server) -> Reach {
        // The ID would be exact, but only the name was tried.
        let Ok(ran) = self.run(&["status", "--environment", &server.name]) else {
            return Reach::Unknown;
        };
        let Some(answer) = ran.json::<Answer<serde_json::Value>>() else {
            return Reach::Unknown;
        };
        let reachable = answer.result.as_ref().and_then(|result| {
            let nested = result.as_object()?.values();
            std::iter::once(result)
                .chain(nested)
                .find_map(|part| part.get("reachable")?.as_bool())
        });
        let code = answer.error.and_then(|error| error.code);
        match (reachable, code.as_deref()) {
            (Some(true), None) if answer.ok && ran.code == Some(0) => Reach::Connected,
            (_, Some("unauthorized")) => Reach::Refused,
            (_, Some("remote_runtime_unavailable")) | (Some(false), None) => Reach::Unreachable,
            _ => Reach::Unknown,
        }
    }

    /// Removes one server from Orca on this computer, if it is still the one that was shown. The
    /// yard keeps accepting it until its access is removed there, which Subyard does not offer yet.
    pub fn remove(&self, server: &Server) -> Result<(), Failed> {
        if !self.servers()?.contains(server) {
            return Ok(());
        }
        self.run(&["environment", "rm", "--environment", &server.name])?;
        if self.servers()?.contains(server) {
            Err(Failed::Unclear)
        } else {
            Ok(())
        }
    }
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
