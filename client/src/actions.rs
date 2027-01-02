//! What the user can start without a terminal: each request for `operation.plan` with checked
//! input, its target, and what its plan does not say about it. No action does anything before its
//! plan was shown and confirmed.
use crate::functions::{Function, Subyard, Unavailable};
use crate::local_fleet::{
    safe_id, safe_name, LocalOwnerHost, LocalProject, LocalYard, YardKey, HIDDEN, MAX_TEXT,
};
use crate::protocol::ProjectMode;
use crate::words::hidden;
use serde::Serialize;
use std::fmt;

const MAX_ADDRESS: usize = 2048;
/// The longest name that Subyard 0.46.0 and 0.47.0 accept for a new project. Their contract gives
/// no limit, so this one is for the form only and never for what a host lists.
const MAX_PROJECT: usize = 50;
/// Names of transports, which are no hosts before a single colon.
const TRANSPORTS: &[&str] = &[
    "ext", "fd", "file", "ftp", "ftps", "git", "http", "https", "rsync", "ssh",
];

/// The host of a request, as the user knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    Here,
    Server(&'a str),
}
impl fmt::Display for Place<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Here => "this computer",
            Self::Server(name) => name,
        })
    }
}

/// Why an entry of a form cannot be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    AddressMissing,
    AddressInvalid,
    /// The address would be kept and shown, so it must hold no password or token.
    AddressHasPassword,
    NameNeeded,
    NameInvalid,
    ToolInvalid,
    ProjectGone,
    /// Subyard knows a project only by its name.
    ProjectTwice,
}
impl InputError {
    pub fn text(self) -> &'static str {
        match self {
            Self::AddressMissing => "Enter the address of a Git repository.",
            Self::AddressInvalid => {
                "This is not an address of a Git repository. It looks like https://example.org/team/project.git or git@example.org:team/project.git."
            }
            Self::AddressHasPassword => {
                "Remove the user name and password from the address. They would be stored with the project."
            }
            Self::NameNeeded => "Enter a name for the project.",
            Self::NameInvalid => {
                "Use up to 50 letters without accents, digits, dots, dashes and underscores. The name cannot start with a dash."
            }
            Self::ToolInvalid => "This Veranda cannot change this tool.",
            Self::ProjectGone => {
                "This project is not in the yard any more, or another one has its name now."
            }
            Self::ProjectTwice => {
                "This yard has two projects with this name, so Subyard could remove the wrong one."
            }
        }
    }
}

/// The address of a Git repository on a server, without a password.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GitAddress(String);
impl GitAddress {
    pub fn parse(entry: &str) -> Result<Self, InputError> {
        use InputError::{AddressHasPassword, AddressInvalid, AddressMissing};
        let entry = entry.trim();
        if entry.is_empty() {
            return Err(AddressMissing);
        }
        if entry.split_once("://").is_some_and(has_login) {
            return Err(AddressHasPassword);
        }
        // Git reads some other forms as options, as local folders or as commands to run.
        if entry.len() > MAX_ADDRESS
            || entry.starts_with('-')
            || !entry
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !b"\\\"'`<>|^{}?#".contains(&byte))
        {
            return Err(AddressInvalid);
        }
        let Some((scheme, rest)) = entry.split_once("://") else {
            let (login, path) = entry.split_once(':').ok_or(AddressInvalid)?;
            if TRANSPORTS.contains(&login.to_ascii_lowercase().as_str()) {
                return Err(AddressInvalid);
            }
            // Without a login this may be `name:password@host`.
            let first = path.split('/').next().unwrap_or_default();
            if !login.contains(['@', '/']) && first.contains('@') {
                return Err(AddressHasPassword);
            }
            let (user, host) = login.split_once('@').unwrap_or(("git", login));
            // One letter before a colon is a drive of Windows; two colons name a helper program.
            let valid =
                plain(user) && plain(host) && host.len() > 1 && !path.starts_with([':', '-']);
            return if valid && !path.trim_matches('/').is_empty() {
                Ok(Self(entry.into()))
            } else {
                Err(AddressInvalid)
            };
        };
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "https" | "http" | "ssh" | "git") {
            return Err(AddressInvalid);
        }
        // `?` and `#`, which end the authority too, were refused above. Only it can hold a login.
        let (authority, path) = rest.split_once('/').ok_or(AddressInvalid)?;
        let host = match authority.rsplit_once('@') {
            Some((user, host)) if plain(user) => host,
            Some(_) => return Err(AddressInvalid),
            None => authority,
        };
        if !host_and_port(host) || path.trim_matches('/').is_empty() {
            return Err(AddressInvalid);
        }
        Ok(Self(format!("{scheme}://{rest}")))
    }
    /// Whether an entry that cannot be used can hold a password, also a mistyped one. A form does
    /// not keep it.
    pub fn exposes(entry: &str) -> bool {
        let rest = entry.split_once("://").map_or(entry, |(_, rest)| rest);
        let login = rest.rsplit_once('@').map_or("", |(login, _)| login);
        match Self::parse(entry) {
            Err(InputError::AddressHasPassword) => true,
            Err(_) => login.contains(':'),
            Ok(_) => false,
        }
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// The name that the address suggests for the project.
    pub fn suggested_name(&self) -> Option<ProjectName> {
        let path = self.0.trim_end_matches('/');
        let last = path.rsplit(['/', ':']).next()?;
        ProjectName::parse(last.strip_suffix(".git").unwrap_or(last)).ok()
    }
}
/// A login before the host, except the plain user of `ssh`. A token can stand in the place of the
/// user.
fn has_login((scheme, rest): (&str, &str)) -> bool {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    authority
        .rsplit_once('@')
        .is_some_and(|(user, _)| !scheme.eq_ignore_ascii_case("ssh") || user.contains([':', '@']))
}
fn plain(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with(['-', '.'])
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}
fn host_and_port(value: &str) -> bool {
    let (host, port) = match value.strip_prefix('[') {
        Some(rest) => {
            let Some((address, port)) = rest.split_once(']') else {
                return false;
            };
            if address.parse::<std::net::Ipv6Addr>().is_err() {
                return false;
            }
            ("ipv6", port)
        }
        None => value.split_at(value.find(':').unwrap_or(value.len())),
    };
    plain(host)
        && (port.is_empty()
            || port
                .strip_prefix(':')
                .is_some_and(|port| port.parse::<u16>().is_ok_and(|port| port != 0)))
}

/// A name that Subyard accepts for a new project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectName(String);
impl ProjectName {
    pub fn parse(entry: &str) -> Result<Self, InputError> {
        let name = entry.trim();
        safe_id(name, MAX_PROJECT)
            .then(|| Self(name.into()))
            .ok_or(InputError::NameInvalid)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// Whether one of these projects has the name. Subyard makes no difference between `Demo` and
    /// `demo`.
    pub fn taken(&self, projects: &[LocalProject]) -> bool {
        projects
            .iter()
            .any(|project| project.name.eq_ignore_ascii_case(&self.0))
    }
    /// This name, or the first free one with a number.
    pub fn free(&self, projects: &[LocalProject]) -> Self {
        let numbered = |number: usize| {
            let number = format!("-{number}");
            let start = self.0.len().min(MAX_PROJECT - number.len());
            Self(format!("{}{number}", &self.0[..start]))
        };
        std::iter::once(self.clone())
            .chain((2..).map(numbered))
            .find(|name| !name.taken(projects))
            .expect("more numbers than projects")
    }
}

/// The identifier of a coding tool or of an app of a yard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ToolId(String);
impl ToolId {
    pub fn parse(id: &str) -> Result<Self, InputError> {
        safe_name(id)
            .then(|| Self(id.into()))
            .ok_or(InputError::ToolInvalid)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// The name for users: "some-tool" is "Some tool".
    pub fn name(&self) -> String {
        match self.0.as_str() {
            "claude" => "Claude Code".into(),
            "opencode" => "OpenCode".into(),
            id => capitalized(&id.replace(['-', '_'], " ")),
        }
    }
}
pub(crate) fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// What an app of a yard can do as a repair. Another word is one that Veranda cannot explain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
enum AppVerb {
    Run,
    Up,
    Restart,
    Sync,
}
impl AppVerb {
    const ALL: [Self; 4] = [Self::Run, Self::Up, Self::Restart, Self::Sync];
    fn word(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Up => "up",
            Self::Restart => "restart",
            Self::Sync => "sync",
        }
    }
}

/// One change that the user can ask for. It is made only by the functions below, which check
/// their input, or from a repair.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Action(Form);

/// How much goes with a yard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Extent {
    Yard,
    /// The data volume of the yard stays.
    KeepData,
    /// Also Subyard itself.
    Subyard,
}

/// The request forms that Veranda knows. `Form::words` is the only place with their spelling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
enum Form {
    /// Without a name, which only others leave out, Subyard takes the one of the address and makes
    /// it unique.
    AddProject {
        address: GitAddress,
        name: Option<ProjectName>,
    },
    /// The name as the inventory has it.
    RemoveProject(String),
    TurnOnTool(ToolId),
    TurnOffTool(ToolId),
    UpdateSubyard,
    FinishMigration,
    /// Subyard plans it only where an environment of the yard names caches.
    CleanUp,
    /// Makes the yard anew.
    Rebuild,
    RemoveYard(Extent),
    StartYard,
    ApplySettings,
    /// Sets up one environment, or all that the yard uses.
    SetUp(Option<ToolId>),
    /// Ends the temporary SSH key access to the yard.
    EndKeyAccess,
    /// `apply`: also in the yards.
    ReceiveSettings {
        apply: bool,
    },
    /// Sets the host's own changes aside. The contract allows it only as an offered repair.
    TakeSharedSettings,
    SaveSharedSettings,
    App {
        id: ToolId,
        verb: AppVerb,
    },
}

/// Whose session plans a form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Yard,
    Host,
    /// The whole host, also through the session of one of its yards.
    HostOfYard,
}

/// Where a repair comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin<'a> {
    Refusal,
    /// A finding of the security check.
    Security,
    /// A finding about this app.
    App(&'a str),
}

/// What `Client::plan` gets besides the connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Request {
    yard: Option<String>,
    command: String,
    arguments: Vec<String>,
}
impl Request {
    /// The yard whose session makes the plan; `None` for the whole host.
    pub fn yard(&self) -> Option<&str> {
        self.yard.as_deref()
    }
    pub fn command(&self) -> &str {
        &self.command
    }
    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }
    /// The yard, the command and its arguments, in the order of `Client::plan`.
    pub fn into_parts(self) -> (Option<String>, String, Vec<String>) {
        (self.yard, self.command, self.arguments)
    }
}

/// What Veranda tells about an action besides its plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// What is lost or in the way. It is a warning.
    pub losses: Vec<String>,
    /// What else happens.
    pub effects: Vec<String>,
}

impl Action {
    pub const UPDATE_SUBYARD: Self = Self(Form::UpdateSubyard);
    pub const FINISH_MIGRATION: Self = Self(Form::FinishMigration);
    pub const CLEAN_UP: Self = Self(Form::CleanUp);
    pub const REBUILD_YARD: Self = Self(Form::Rebuild);

    pub fn remove_yard(extent: Extent) -> Self {
        Self(Form::RemoveYard(extent))
    }

    /// Copies a repository into the yard. An empty name is the one that the address suggests.
    pub fn add_project(address: &str, name: &str) -> Result<Self, InputError> {
        let address = GitAddress::parse(address)?;
        let name = if !name.trim().is_empty() {
            ProjectName::parse(name)?
        } else {
            address.suggested_name().ok_or(InputError::NameNeeded)?
        };
        let name = Some(name);
        Ok(Self(Form::AddProject { address, name }))
    }
    /// `listed` is what the yard has now. Its project of this name must be the one that is meant,
    /// with its files in the same place: the request has only the name.
    pub fn remove_project(
        project: &LocalProject,
        listed: &[LocalProject],
    ) -> Result<Self, InputError> {
        let name = &project.name;
        let mut named = listed
            .iter()
            .filter(|other| other.name.eq_ignore_ascii_case(name));
        match (named.next(), named.next()) {
            (Some(_), Some(_)) => return Err(InputError::ProjectTwice),
            (Some(only), None) if only == project => {}
            _ => return Err(InputError::ProjectGone),
        }
        let usable = !name.is_empty()
            && name.chars().count() <= MAX_TEXT
            && !name.starts_with('-')
            && !name
                .chars()
                .any(|c| c == HIDDEN || c.is_control() || hidden(c));
        usable
            .then(|| Self(Form::RemoveProject(name.clone())))
            .ok_or(InputError::NameInvalid)
    }
    pub fn turn_tool(id: &str, on: bool) -> Result<Self, InputError> {
        let id = ToolId::parse(id)?;
        Ok(Self(if on {
            Form::TurnOnTool(id)
        } else {
            Form::TurnOffTool(id)
        }))
    }
    /// The known form that a repair spells exactly. Removing a project or a yard is no repair,
    /// and a finding repairs only its own yard.
    pub(crate) fn of_repair(
        command: &str,
        arguments: &[String],
        yard: Option<&str>,
        origin: Origin,
    ) -> Option<Self> {
        let last = arguments.last().and_then(|last| ToolId::parse(last).ok());
        let app = match origin {
            Origin::App(app) if !COMMANDS.contains(&app) => Some(ToolId::parse(app).ok()?),
            _ => None,
        };
        let form = repairs(last, app).find(|form| form.spells(command, arguments))?;
        let fits = match form.target() {
            Target::Yard => yard.is_some(),
            Target::Host => yard.is_none() && origin == Origin::Refusal,
            Target::HostOfYard => origin == Origin::Refusal,
        };
        fits.then_some(Self(form))
    }

    /// Whether the host has everything that the plan needs, as `Client::plan` checks it.
    pub fn offered(&self, subyard: &Subyard) -> Result<(), Unavailable> {
        let (command, arguments) = self.0.words();
        Function::of_request(command, &arguments)
            .into_iter()
            .try_for_each(|function| subyard.offers(function))
    }
    /// `yard` is the selected one; an action for the whole host leaves it out.
    pub fn request(&self, yard: &str) -> Request {
        self.request_in((self.0.target() == Target::Yard).then_some(yard))
    }
    pub(crate) fn request_in(&self, yard: Option<&str>) -> Request {
        let (command, arguments) = self.0.words();
        Request {
            yard: yard.map(Into::into),
            command: command.into(),
            arguments: arguments.into_iter().map(Into::into).collect(),
        }
    }
    /// The button that opens the review, and the one that confirms it.
    pub fn button(&self) -> String {
        self.0.button()
    }
    /// The plans of these do not say what is lost, so the safe answer always has the focus.
    pub fn loses(&self) -> bool {
        self.0.loses()
    }
    pub fn adds_project(&self) -> bool {
        matches!(self.0, Form::AddProject { .. })
    }
    pub fn removes_yard(&self) -> bool {
        matches!(self.0, Form::RemoveYard(_))
    }
    /// What the plan does not say. `name` is the yard of the plan, and `yard` what is known about
    /// it now. `last` is whether the owner says that nothing can bring back what the plan ends.
    pub fn notes(&self, place: Place, name: &str, yard: Option<&LocalYard>, last: bool) -> Notes {
        self.0.notes(place, name, yard, last)
    }
    /// Something is deleted that does not come back, whatever the plan says about a way back.
    pub fn deletes(&self, yard: Option<&LocalYard>, last: bool) -> bool {
        match &self.0 {
            Form::RemoveProject(name) => last || !stays(name, yard),
            Form::CleanUp | Form::Rebuild | Form::RemoveYard(_) => true,
            _ => false,
        }
    }
    /// The known form that a request spells, whoever made it.
    pub fn of_request(command: &str, arguments: &[String]) -> Option<Self> {
        let last = arguments.last().map(String::as_str);
        let id = last.and_then(|last| ToolId::parse(last).ok());
        let form = match (command, arguments.len(), last) {
            ("clone", 1 | 2, _) => {
                let address = GitAddress::parse(&arguments[0]).ok()?;
                let name = arguments.get(1).map(|name| ProjectName::parse(name));
                Form::AddProject {
                    address,
                    name: name.transpose().ok()?,
                }
            }
            ("remove", 1, Some(name)) if !name.starts_with('-') => Form::RemoveProject(name.into()),
            ("cleanup", ..) => [Form::CleanUp, Form::Rebuild]
                .into_iter()
                .find(|form| form.words().1 == arguments)?,
            ("teardown", ..) => [Extent::Yard, Extent::KeepData, Extent::Subyard]
                .map(Form::RemoveYard)
                .into_iter()
                .find(|form| form.words().1 == arguments)?,
            _ => {
                let app = (!COMMANDS.contains(&command))
                    .then(|| ToolId::parse(command).ok())
                    .flatten();
                return repairs(id, app)
                    .find(|form| form.spells(command, arguments))
                    .map(Self);
            }
        };
        Some(Self(form))
    }
}
/// The project that a removal is for. The request has only its name, which can pass to another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub yard: YardKey,
    pub project: LocalProject,
}
impl Chosen {
    /// Whether the yard that has this name now is the one that was meant, with that project.
    pub fn listed(&self, yard: Option<&str>, now: &LocalOwnerHost) -> Result<(), InputError> {
        let mut yards = now.yards.iter();
        let yard = yards.find(|other| Some(&*other.name) == yard && other.key() == self.yard);
        let yard = yard.ok_or(InputError::ProjectGone)?;
        Action::remove_project(&self.project, &yard.projects).map(|_| ())
    }
    /// Whether a step of the plan can be about it. Subyard names the folder of the project in the
    /// yard there, `YARD:/FOLDER/ID/src`, also if the project uses a folder of the host.
    pub(crate) fn names(&self, step: &str, target: &str) -> bool {
        let path = target.split_once(":/").map(|(_, path)| path);
        let has_id = |path: &str| path.split('/').any(|folder| folder == self.project.id);
        !step.starts_with("project.remove.") || path.is_none_or(has_id)
    }
}
/// Every form that a repair can have, with this last argument and about this app.
fn repairs(last: Option<ToolId>, app: Option<ToolId>) -> impl Iterator<Item = Form> {
    let mut forms = vec![
        Form::StartYard,
        Form::ApplySettings,
        Form::SetUp(None),
        Form::FinishMigration,
        Form::UpdateSubyard,
        Form::EndKeyAccess,
        Form::ReceiveSettings { apply: false },
        Form::ReceiveSettings { apply: true },
        Form::TakeSharedSettings,
        Form::SaveSharedSettings,
    ];
    if let Some(id) = last {
        forms.extend([
            Form::SetUp(Some(id.clone())),
            Form::TurnOnTool(id.clone()),
            Form::TurnOffTool(id),
        ]);
    }
    if let Some(id) = app {
        forms.extend(AppVerb::ALL.map(|verb| Form::App {
            id: id.clone(),
            verb,
        }));
    }
    forms.into_iter()
}

/// The commands of Subyard, which no app can have as its name.
pub(crate) const COMMANDS: &[&str] = &[
    "access",
    "cleanup",
    "clone",
    "config",
    "host",
    "init",
    "integration",
    "keys",
    "migrate",
    "profile",
    "provision",
    "remove",
    "ssh-agent",
    "start",
    "stop",
    "teardown",
    "update",
];

impl Form {
    fn words(&self) -> (&str, Vec<&str>) {
        match self {
            Self::AddProject { address, name } => {
                let mut arguments = vec![address.as_str()];
                arguments.extend(name.as_ref().map(ProjectName::as_str));
                ("clone", arguments)
            }
            Self::RemoveProject(name) => ("remove", vec![name]),
            Self::TurnOnTool(id) => ("integration", vec!["enable", id.as_str()]),
            Self::TurnOffTool(id) => ("integration", vec!["disable", id.as_str()]),
            Self::UpdateSubyard => ("update", vec![]),
            Self::FinishMigration => ("migrate", vec![]),
            Self::CleanUp => ("cleanup", vec!["--soft"]),
            Self::Rebuild => ("cleanup", vec!["--hard"]),
            Self::RemoveYard(Extent::Yard) => ("teardown", vec![]),
            Self::RemoveYard(Extent::KeepData) => ("teardown", vec!["--keep-data"]),
            Self::RemoveYard(Extent::Subyard) => ("teardown", vec!["--full"]),
            Self::StartYard => ("start", vec![]),
            Self::ApplySettings => ("init", vec![]),
            Self::SetUp(profile) => (
                "provision",
                profile.iter().map(|profile| profile.as_str()).collect(),
            ),
            Self::EndKeyAccess => ("ssh-agent", vec!["lock"]),
            Self::ReceiveSettings { apply: false } => ("config", vec!["sync", "pull"]),
            Self::ReceiveSettings { apply: true } => ("config", vec!["sync", "pull", "--apply"]),
            Self::TakeSharedSettings => ("config", vec!["sync", "pull", "--set-aside"]),
            Self::SaveSharedSettings => ("config", vec!["sync", "push"]),
            Self::App { id, verb } => (id.as_str(), vec![verb.word()]),
        }
    }
    fn spells(&self, command: &str, arguments: &[String]) -> bool {
        let (word, rest) = self.words();
        word == command && rest == arguments
    }
    fn loses(&self) -> bool {
        matches!(
            self,
            Self::RemoveProject(_) | Self::Rebuild | Self::RemoveYard(_)
        )
    }
    fn target(&self) -> Target {
        match self {
            Self::UpdateSubyard | Self::FinishMigration => Target::Host,
            Self::ReceiveSettings { .. } | Self::TakeSharedSettings | Self::SaveSharedSettings => {
                Target::HostOfYard
            }
            _ => Target::Yard,
        }
    }
    fn button(&self) -> String {
        match self {
            Self::AddProject { .. } => "Add project".into(),
            Self::RemoveProject(_) => "Remove project".into(),
            Self::TurnOnTool(id) => format!("Turn on {}", id.name()),
            Self::TurnOffTool(id) => format!("Turn off {}", id.name()),
            Self::UpdateSubyard => "Update Subyard".into(),
            Self::FinishMigration => "Finish update".into(),
            Self::CleanUp => "Clean up".into(),
            Self::Rebuild => "Rebuild yard".into(),
            Self::RemoveYard(Extent::Yard) => "Remove yard".into(),
            Self::RemoveYard(Extent::KeepData) => "Remove yard, keep data".into(),
            Self::RemoveYard(Extent::Subyard) => "Remove yard and Subyard".into(),
            Self::StartYard => "Start yard".into(),
            Self::ApplySettings => "Apply settings".into(),
            Self::SetUp(Some(profile)) => format!("Set up {}", profile.name()),
            Self::SetUp(None) => "Set up environments".into(),
            Self::EndKeyAccess => "End key access".into(),
            Self::ReceiveSettings { apply: false } => "Receive settings".into(),
            Self::ReceiveSettings { apply: true } => "Receive and apply settings".into(),
            Self::TakeSharedSettings => "Take the shared version".into(),
            Self::SaveSharedSettings => "Save to shared settings".into(),
            Self::App { id, verb } => {
                let word = match verb {
                    AppVerb::Run => "Run",
                    AppVerb::Up => "Set up and start",
                    AppVerb::Restart => "Restart",
                    AppVerb::Sync => "Synchronize",
                };
                format!("{word} {}", id.name())
            }
        }
    }
    fn notes(&self, place: Place, name: &str, yard: Option<&LocalYard>, last: bool) -> Notes {
        let losses = |losses: Vec<String>| Notes {
            losses,
            effects: vec![],
        };
        let effects = |effects: Vec<String>| Notes {
            losses: vec![],
            effects,
        };
        match self {
            Self::AddProject { address, .. } => effects(vec![
                format!("Copies {} into yard {name}.", address.as_str()),
                "Nothing changes on the Git server.".into(),
            ]),
            Self::RemoveProject(project) if !last && stays(project, yard) => effects(vec![format!(
                "The files of the project stay in their folder on {place}."
            )]),
            Self::RemoveProject(project) => losses(vec![
                format!("Deletes the files of {project} in yard {name}."),
                UNSAVED.into(),
                "Close the programs that work on this project first.".into(),
            ]),
            Self::TurnOnTool(_) => effects(vec![
                "It asks you to sign in when you start it for the first time.".into(),
                TOOLS.into(),
            ]),
            Self::TurnOffTool(_) => effects(vec![TOOLS.into()]),
            Self::UpdateSubyard => effects(vec![
                format!("Installs the newest Subyard on {place} and brings its saved settings up to date."),
                format!("Veranda connects to {place} again afterwards."),
            ]),
            Self::FinishMigration => effects(vec![format!(
                "Brings the saved settings of {place} to the form that the installed Subyard expects."
            )]),
            Self::CleanUp => effects(vec![
                "Removes caches that can be made again.".into(),
                "It removes no project from the yard.".into(),
            ]),
            Self::Rebuild => {
                let mut lines = vec![format!(
                    "Deletes yard {name} and makes it anew. Only the registered projects are put back, from a backup."
                )];
                lines.extend(yard.map(|yard| projects(&yard.projects)));
                lines.push("Expect to lose everything else in the yard: programs that you installed, sign-ins, settings of apps and files outside the projects.".into());
                lines.extend(running(yard));
                losses(lines)
            }
            Self::RemoveYard(extent) => {
                let mut lines = vec![match extent {
                    Extent::KeepData => format!(
                        "Deletes yard {name}. Its data volume stays on {place}."
                    ),
                    _ => format!("Deletes yard {name} with everything in it."),
                }];
                lines.extend(yard.map(|yard| projects(&yard.projects)));
                lines.push(match extent {
                    Extent::KeepData => KEPT.into(),
                    _ => UNSAVED.into(),
                });
                if *extent == Extent::Subyard {
                    lines.push(format!(
                        "Also removes Subyard from {place}, with its settings, saved credentials and secrets, agent sessions, logs and backups. Veranda cannot connect to {place} afterwards."
                    ));
                }
                lines.extend(running(yard));
                Notes {
                    losses: lines,
                    effects: folders(yard).map_or_else(Vec::new, |names| {
                        vec![format!(
                            "The folders of {place} that these projects use in place stay: {names}."
                        )]
                    }),
                }
            }
            Self::EndKeyAccess => {
                effects(vec!["Connections that use the temporary key end.".into()])
            }
            Self::App { id, verb } => effects(vec![match verb {
                AppVerb::Run => format!("Runs {} in this yard.", id.name()),
                AppVerb::Up => format!("Sets up what {} misses in this yard and starts it.", id.name()),
                AppVerb::Restart => format!("What runs in {} ends.", id.name()),
                AppVerb::Sync => format!(
                    "Brings {} in line with the projects and settings of this yard.",
                    id.name()
                ),
            }]),
            Self::StartYard
            | Self::ApplySettings
            | Self::SetUp(_)
            | Self::ReceiveSettings { .. }
            | Self::TakeSharedSettings
            | Self::SaveSharedSettings => Notes::default(),
        }
    }
}
const KEPT: &str = "The projects disappear from Subyard. Veranda knows no way to reach the data volume later except through Subyard.";
const TOOLS: &str = "Subyard also updates the other tools of this yard.";
const UNSAVED: &str =
    "Files that are not committed and commits that were not pushed to a Git server are lost.";
/// Only the inventory tells that a project is a folder of the host that the yard uses in place. All
/// other files are in the yard, or nobody knows where they are.
fn stays(name: &str, yard: Option<&LocalYard>) -> bool {
    let projects = yard.map_or(&[][..], |yard| &yard.projects);
    let mut named = projects.iter().filter(|project| project.name == name);
    named.clone().count() > 0 && named.all(|project| project.mode == Some(ProjectMode::Bound))
}
fn folders(yard: Option<&LocalYard>) -> Option<String> {
    let bound = |project: &&LocalProject| project.mode == Some(ProjectMode::Bound);
    let names: Vec<_> = yard?.projects.iter().filter(bound).collect();
    let names: Vec<_> = names.iter().map(|project| &*project.name).collect();
    (!names.is_empty()).then(|| names.join(", "))
}
/// Each one by name: the plans do not name them.
fn projects(projects: &[LocalProject]) -> String {
    if projects.is_empty() {
        return "The yard has no projects.".into();
    }
    let names: Vec<_> = projects.iter().map(|project| &*project.name).collect();
    format!("Its projects: {}.", names.join(", "))
}
/// Any other state than stopped can be a running yard too.
fn running(yard: Option<&LocalYard>) -> Option<String> {
    yard.is_some_and(|yard| !yard.state.eq_ignore_ascii_case("stopped"))
        .then(|| "Everything that runs in the yard ends.".into())
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
