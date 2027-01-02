//! Connecting a profile in separate steps: `profile setup` stores the fields and the secret on the
//! host, and `profile enable` installs it in the yard. GitHub has a third one: the setting that lets
//! ordinary Git use it, and the operation that applies it. Every step can be repeated alone. The form
//! comes from the host. Its texts are plain text: show them without markup and without links.
use crate::client::{required, Client, Part, Profile, Provenance, Setting};
use crate::credentials::{names, Names, Readers};
use crate::functions::{Function, Subyard, Unavailable, UNKNOWN};
use crate::local_fleet::NativeError;
use crate::protected::{self, Cancel, Kind};
use crate::protocol::Convergence;
use crate::transport;
use crate::vocabulary::ErrorCode;
use serde::Deserialize;
use std::sync::Arc;

const MAX_ITEMS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// Digits that are kept as they were typed.
    NumericString,
    PositiveInteger,
}
/// The contract has no optional field and no secret one: every field is needed, and the secret is
/// a value of its own beside them. A field with any other member is not understood, because that
/// can mark it as secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    name: String,
    label: String,
    kind: FieldKind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    profile: String,
    title: String,
    instructions: Vec<String>,
    fields: Vec<Field>,
}
#[derive(Deserialize)]
struct WireForm {
    title: String,
    instructions: Vec<String>,
    fields: Vec<WireField>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireField {
    name: String,
    label: String,
    kind: String,
}

impl Form {
    /// The form of a profile, `None` if it needs no connection, or which side needs an update. A
    /// form that Veranda does not understand is not shown in part.
    pub fn of(subyard: &Subyard, profile: &Profile) -> Result<Option<Self>, Unavailable> {
        subyard.offers(Function::ProfileConnection)?;
        let Some(wire) = profile.setup() else {
            return Ok(None);
        };
        WireForm::deserialize(wire)
            .ok()
            .and_then(|wire| Self::accept(profile.name(), wire))
            .map(Some)
            .ok_or_else(Unavailable::update_veranda)
    }
    fn accept(profile: &str, wire: WireForm) -> Option<Self> {
        if wire.fields.len() > MAX_ITEMS {
            return None;
        }
        let mut fields: Vec<Field> = vec![];
        for WireField { name, label, kind } in wire.fields {
            let kind = match kind.as_str() {
                "numeric-string" => FieldKind::NumericString,
                "positive-integer" => FieldKind::PositiveInteger,
                _ => return None,
            };
            let twice = fields.iter().any(|field| field.name == name);
            if twice || !transport::identity(&name) || !required(&label, 8192) {
                return None;
            }
            fields.push(Field { name, label, kind });
        }
        let known = wire.instructions.len() <= MAX_ITEMS
            && required(&wire.title, 8192)
            && wire.instructions.iter().all(|line| required(line, 8192));
        known.then(|| Self {
            profile: profile.into(),
            title: wire.title,
            instructions: wire.instructions,
            fields,
        })
    }
    pub fn profile(&self) -> &str {
        &self.profile
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn instructions(&self) -> &[String] {
        &self.instructions
    }
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }
    /// The request of the command `profile` with one value per field, in the order of the fields.
    /// They are no secrets: the host shows and stores them.
    pub fn arguments(&self, values: &[String]) -> Result<Vec<String>, NativeError> {
        let mut arguments = vec!["setup".to_string(), self.profile.clone()];
        let complete = values.len() == self.fields.len();
        for (field, value) in self.fields.iter().zip(values) {
            if field.problem(value).is_some() {
                return Err(incomplete());
            }
            arguments.extend(["--field".to_string(), format!("{}={value}", field.name)]);
        }
        complete.then_some(arguments).ok_or_else(incomplete)
    }
}
fn incomplete() -> NativeError {
    NativeError::new(
        "setup_fields_invalid",
        "Fill in every field with a value that fits.",
    )
}
impl Field {
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn kind(&self) -> FieldKind {
        self.kind
    }
    /// What is wrong with a value, to show at the field.
    pub fn problem(&self, value: &str) -> Option<&'static str> {
        let digits = (1..=128).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit());
        match self.kind {
            FieldKind::NumericString if !digits => Some("Enter only digits."),
            FieldKind::PositiveInteger
                if !digits || !value.parse::<i64>().is_ok_and(|number| number > 0) =>
            {
                Some("Enter a number greater than 0.")
            }
            _ => None,
        }
    }
}

/// A request with every field, as [`Form::arguments`] makes it.
pub struct Setup {
    profile: String,
    arguments: Vec<String>,
}
impl Setup {
    pub fn of_request(command: &str, arguments: &[String]) -> Option<Self> {
        match (command, arguments) {
            // Without a field it only asks whether the profile is connected.
            ("profile", [verb, profile, flag, ..]) if verb == "setup" && flag == "--field" => {
                Some(Self {
                    profile: profile.clone(),
                    arguments: arguments.to_vec(),
                })
            }
            _ => None,
        }
    }
}

/// The first plan: it stores the fields and the secret. It is confirmed once, on its stream.
pub struct Review {
    pub stream: Box<protected::Plan>,
    pub purpose: Purpose,
}
/// Who can read the secret, and what the host shows afterwards. It stays when the stream is used
/// up.
pub struct Purpose {
    readers: Readers,
    origin: Origin,
}
pub(crate) struct Origin {
    client: Arc<Client>,
    connection: Option<String>,
    yard: String,
    profile: String,
    names: Names,
}

/// Plans the connection of a profile on a protected stream. Blocks.
pub fn plan(
    client: &Arc<Client>,
    connection: Option<String>,
    yard: String,
    request: &Setup,
    cancel: &Cancel,
) -> Result<Review, NativeError> {
    let origin = Origin::new(client, connection, yard, &request.profile);
    let stream = client.plan_protected(origin.request(request), cancel);
    origin.review(stream)
}
impl Origin {
    /// Reads the names of the hosts before the plan, whose time is limited.
    pub(crate) fn new(
        client: &Arc<Client>,
        connection: Option<String>,
        yard: String,
        profile: &str,
    ) -> Self {
        Self {
            names: names(client, &connection),
            client: client.clone(),
            connection,
            yard,
            profile: profile.into(),
        }
    }
    pub(crate) fn request(&self, request: &Setup) -> protected::Request {
        protected::Request {
            kind: Kind::ProfileSetup,
            connection: self.connection.clone(),
            yard: Some(self.yard.clone()),
            command: "profile".into(),
            arguments: request.arguments.clone(),
            chosen: None,
        }
    }
    pub(crate) fn review(
        self,
        stream: Result<protected::Plan, NativeError>,
    ) -> Result<Review, NativeError> {
        let stream = stream.map_err(|error| NativeError {
            message: if !refused(&error) {
                error.message
            } else if self.profile == GITHUB {
                "GitHub is already connected on this host, or its connection cannot be read.".into()
            } else {
                "This is already connected on this host, or its connection cannot be read.".into()
            },
            ..error
        })?;
        Ok(Review {
            purpose: Purpose {
                readers: Readers::of(stream.review(), &self.names)?,
                origin: self,
            },
            stream: Box::new(stream),
        })
    }
    fn progress(&self) -> Progress {
        progress(
            &self.client,
            self.connection.clone(),
            self.yard.clone(),
            &self.profile,
        )
    }
}
impl Purpose {
    /// The ID of the profile.
    pub fn profile(&self) -> &str {
        &self.origin.profile
    }
    /// All consequences of the plan, with the hosts that can read the secret set apart.
    pub fn readers(&self) -> &Readers {
        &self.readers
    }
    /// What the host shows of all steps now. Blocks.
    pub fn look(&self) -> Progress {
        self.origin.progress()
    }
}

/// The one switch that the user sees for everything after the connection. The profile and the mode
/// of Git are details of its plans.
pub const USE_FOR_GIT: &str = "Use GitHub for Git in this yard";

const GITHUB: &str = "github";
/// The setting of the third step.
pub const GIT_MODE: &str = "GITHUB_GIT_MODE";
/// GitHub access of the app first, the previous one as fallback.
const ON: &str = "broker-first";
const OFF: &str = "off";

/// Command and arguments of an ordinary operation of the yard. It may need the administrator
/// password: plan it like any other.
pub type Operation = (String, Vec<String>);

fn operation(command: &str, arguments: &[&str]) -> Operation {
    (
        command.into(),
        arguments.iter().map(|&word| word.into()).collect(),
    )
}
/// The second step.
pub fn enable(profile: &str) -> Operation {
    operation("profile", &["enable", profile])
}

/// Whether a step is done. A host can leave it open, such as while a yard is stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Done,
    NotDone,
    /// Not known; with the cause if a read failed.
    Unknown(Option<NativeError>),
}
/// The third step: a saved choice, which the yard has only after another operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Git {
    /// Whether the saved choice lets Git use GitHub, whoever made it.
    pub saved: Step,
    /// Whether the yard has the saved choice, also if that is "off".
    pub applied: Step,
    /// The plans that save a choice, or why it cannot be made here.
    pub turn_on: Result<Operation, &'static str>,
    pub turn_off: Result<Operation, &'static str>,
    /// The operation that applies the saved choice, if Veranda knows one.
    pub apply: Option<Operation>,
    /// Somebody saved a choice, which can be "off".
    chosen: bool,
}
impl Git {
    /// Somebody saved a choice, which can be "off".
    pub fn chosen(&self) -> bool {
        self.chosen
    }
}
/// Which steps are done, also when somebody did them elsewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub connected: Step,
    /// The yard is set to have the profile. Without a third step it also has it.
    pub enabled: Step,
    /// Only for GitHub.
    pub git: Option<Git>,
}
/// What to offer next. Only the form is offered without knowing. Any other is a step that is known to
/// be open after steps that are known to be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Connect,
    Enable,
    SaveGit,
    ApplyGit,
    /// The host shows no connection, which is no proof. Offer the form first and "Check again"
    /// beside it: the host refuses a second connection and changes nothing.
    TryConnect,
    /// A step is not known. Read the progress again.
    CheckAgain,
    Nothing,
}
impl Progress {
    pub fn next(&self) -> Next {
        self.stand().0
    }
    /// What is done and what is left. Read the progress again after a step that failed, then this
    /// says what stays.
    pub fn text(&self) -> &'static str {
        self.stand().1
    }
    fn stand(&self) -> (Next, &'static str) {
        match &self.connected {
            Step::Done => (),
            Step::Unknown(Some(error)) if self.waits_for_git(error) => {
                return (
                    Next::ApplyGit,
                    "The choice for Git is saved. This yard has to be updated before the choice takes effect.",
                )
            }
            Step::NotDone => return (Next::Connect, "The connection is not complete on the host."),
            Step::Unknown(Some(error)) if refused(error) => {
                return (
                    Next::TryConnect,
                    if self.git.is_some() {
                        "Subyard shows no GitHub connection here."
                    } else {
                        "Subyard shows no connection here."
                    },
                )
            }
            Step::Unknown(_) => {
                return (
                    Next::CheckAgain,
                    "Veranda cannot tell whether the host has a connection. Check again.",
                )
            }
        }
        match &self.enabled {
            Step::Done => (),
            Step::NotDone => return (Next::Enable, "The connection is stored on the host and stays there. Setting up this yard for it is still to do."),
            Step::Unknown(_) => return (Next::CheckAgain, "The connection is stored on the host. Veranda cannot tell whether this yard uses it. A stopped yard cannot be checked. Check again."),
        }
        let Some(git) = &self.git else {
            return (
                Next::Nothing,
                "The connection is stored on the host, and this yard is set up for it.",
            );
        };
        match (&git.saved, &git.applied) {
            (Step::Unknown(_), _) => (Next::CheckAgain, "The connection is stored on the host. Veranda cannot read whether Git in this yard is set to use it. Check again."),
            (Step::Done, Step::Done) => (Next::Nothing, "The connection is stored on the host, and Git in this yard is set to use it. GitHub decides which repositories it opens."),
            // "Off" is a choice too, and the yard can still have the old one.
            (Step::NotDone, _) if !git.chosen => (Next::SaveGit, SAVE_GIT),
            (Step::NotDone, Step::Done) => (Next::SaveGit, SAVE_GIT),
            (_, Step::NotDone) => (Next::ApplyGit, "The connection and the choice for Git are saved. This yard has to be updated before the choice takes effect."),
            (_, Step::Unknown(_)) => (Next::CheckAgain, "The connection and the choice for Git are saved. Veranda cannot tell whether this yard has the choice yet. A stopped yard cannot be checked. Check again."),
        }
    }
    /// While the yard does not have a saved choice, the host refuses the plan that asks for the
    /// connection. The operation that applies the choice ends that.
    fn waits_for_git(&self, error: &NativeError) -> bool {
        let gate = ErrorCode::TransitionRequiredGate.as_str();
        let gated = error.refusals.as_ref().is_some_and(|refusals| {
            !refusals.items.is_empty() && refusals.items.iter().all(|item| item.code == gate)
        });
        let open = |git: &Git| git.chosen && git.applied == Step::NotDone;
        gated && self.enabled == Step::Done && self.git.as_ref().is_some_and(open)
    }
}
const SAVE_GIT: &str =
    "The connection is stored on the host and stays there. Git in this yard is not set to use it.";

/// Asks the host for every step. Nothing is changed. Blocks.
pub fn progress(
    client: &Client,
    connection: Option<String>,
    yard: String,
    profile: &str,
) -> Progress {
    let connected = connected(client, connection.clone(), yard.clone(), profile);
    let settings = (profile == GITHUB).then(|| client.settings(connection.clone(), yard.clone()));
    let profiles = client.profiles(connection, yard);
    let (found, error) = match &profiles {
        Ok(Part::Read(list)) => (
            list.profiles.iter().find(|entry| entry.name() == profile),
            None,
        ),
        Ok(Part::Unavailable(_)) => (None, None),
        Ok(Part::Failed(error)) | Err(error) => (None, Some(error.clone())),
    };
    let unknown = || Step::Unknown(error.clone());
    let git = settings.map(|settings| {
        let applied = found.map_or_else(unknown, applied);
        match settings {
            Ok(Part::Read(list)) => Git::of(
                list.iter().find(|setting| setting.name() == GIT_MODE),
                applied,
            ),
            Ok(Part::Unavailable(_)) => Git::unread(None),
            Ok(Part::Failed(error)) | Err(error) => Git::unread(Some(error)),
        }
    });
    Progress {
        connected,
        enabled: found.map_or_else(unknown, |entry| enabled(entry, git.is_some())),
        git,
    }
}

impl Git {
    /// Without the setting nothing is known about the choice.
    fn unread(error: Option<NativeError>) -> Self {
        let text = if error.is_some() {
            "This choice cannot be read now."
        } else {
            "This server does not offer this choice."
        };
        Self {
            saved: Step::Unknown(error.clone()),
            applied: Step::Unknown(error),
            turn_on: Err(text),
            turn_off: Err(text),
            apply: None,
            chosen: false,
        }
    }
    /// What a host without the setting, or with this one, lets a yard choose.
    pub fn of(setting: Option<&Setting>, applied: Step) -> Self {
        let Some(setting) = setting else {
            return Self::unread(None);
        };
        let change = |value: &str| {
            writable(setting)?;
            if !setting.choices().iter().any(|choice| choice == value) {
                return Err("This server does not offer this choice.");
            }
            let words = ["set", GIT_MODE, value, "--scope", "yard", "--local"];
            Ok(operation("config", &words))
        };
        // Another value of the host, such as another order, is a choice that Veranda keeps.
        let saved = match setting.value() {
            Some(OFF) => Step::NotDone,
            Some(value) if setting.choices().iter().any(|choice| choice == value) => Step::Done,
            _ => Step::Unknown(None),
        };
        Self {
            // Nobody can say that the yard has a choice that is not known.
            applied: match &saved {
                Step::Unknown(_) => Step::Unknown(None),
                _ => applied,
            },
            saved,
            chosen: setting
                .provenance()
                .iter()
                .any(|level| level.scope() != "default" && level.status() != "unset"),
            turn_on: change(ON),
            turn_off: change(OFF),
            apply: match setting.application() {
                "yard init" => Some(operation("init", &[])),
                "config apply" => Some(operation("config", &["apply"])),
                _ => None,
            },
        }
    }
}
/// The rule of every editor of settings, for the yard's own level.
fn writable(setting: &Setting) -> Result<(), &'static str> {
    let states = setting.provenance().iter().map(Provenance::status);
    let mut words = [setting.kind(), setting.value_type(), setting.application()]
        .into_iter()
        .chain(states);
    if words.any(|word| word == "unknown") {
        Err(UNKNOWN)
    } else if !setting.editable() || !setting.scopes().contains(&"yard") {
        Err("This server does not let this setting be changed here.")
    } else if setting
        .provenance()
        .iter()
        .any(|level| level.scope() == "command" && level.status() != "unset")
    {
        Err("Subyard was started with a fixed value, which overrides every saved choice.")
    } else {
        Ok(())
    }
}
/// The contract's own question: a plan of the setup without fields and without changes means
/// connected. A host without a connection refuses it with a general error, which is no proof: see
/// `refused`.
fn connected(client: &Client, connection: Option<String>, yard: String, profile: &str) -> Step {
    let arguments = vec!["setup".into(), profile.into()];
    match client.plan(connection, Some(yard), "profile".into(), arguments) {
        Ok(plan) => {
            let _ = client.discard(&plan.plan_id);
            if plan.steps().iter().all(|step| step.decision() == "skip") {
                Step::Done
            } else {
                Step::NotDone
            }
        }
        Err(error) => Step::Unknown(Some(error)),
    }
}
/// The host answered and refused the plan without a typed reason, as it does without a connection.
/// That is no proof: it refuses connections that conflict in the same way. A typed refusal has
/// another cause, and a lost session, a time limit or an unreadable answer has another code.
fn refused(error: &NativeError) -> bool {
    error.code == ErrorCode::PlanFailed.as_str() && error.refusals.is_none()
}
/// Whether the running yard has the profile as it is configured now.
fn installed(profile: &Profile) -> Step {
    match profile.converged() {
        Convergence::Current => Step::Done,
        Convergence::ChangesRequired => Step::NotDone,
        _ => Step::Unknown(None),
    }
}
/// Whether the yard has the saved mode of Git. `current` means that the check of the profile found
/// nothing to change in the running yard, and the check of every supported release compares what Git
/// in the yard has with the saved mode. It proves no access to a repository.
fn applied(profile: &Profile) -> Step {
    // The check of a profile that is not selected asks whether it is absent.
    if profile.selected() {
        installed(profile)
    } else {
        Step::Unknown(None)
    }
}
/// With a third step, the operation that applies the mode also installs a selected profile.
fn enabled(profile: &Profile, third_step: bool) -> Step {
    if !profile.selected() {
        Step::NotDone
    } else if third_step {
        Step::Done
    } else {
        installed(profile)
    }
}

#[cfg(test)]
#[path = "profile_setup_tests.rs"]
mod tests;
