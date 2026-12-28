//! Connecting a profile in separate steps: `profile setup` stores the fields and the secret on the
//! host, and `profile enable` installs it in the yard. GitHub has a third one: the setting that lets
//! ordinary Git use it, and the operation that applies it. Every step can be repeated alone. The form
//! comes from the host. Its texts are plain text: show them without markup and without links.
use crate::client::{required, Client, OperationPlan, Part, Profile, Provenance, Setting};
use crate::credentials::names_readers;
use crate::functions::{Function, Subyard, Unavailable, UNKNOWN};
use crate::local_fleet::NativeError;
use crate::protected::{self, Cancel, Kind, Outcome, Secret};
use crate::protocol::Convergence;
use crate::transport;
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
/// a value of its own beside them.
#[derive(Debug, PartialEq, Eq)]
pub struct Field {
    name: String,
    label: String,
    kind: FieldKind,
}
#[derive(Debug, PartialEq, Eq)]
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
        let known = fields.len() <= MAX_ITEMS
            && wire.instructions.len() <= MAX_ITEMS
            && required(&wire.title, 8192)
            && wire.instructions.iter().all(|line| required(line, 8192));
        known.then(|| Self {
            profile: profile.into(),
            title: wire.title,
            instructions: wire.instructions,
            fields,
        })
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
    /// One value per field, in the order of the fields. They are no secrets: the host shows and
    /// stores them.
    fn arguments(&self, values: &[String]) -> Result<Vec<String>, NativeError> {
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

/// The first plan: it stores the fields and the secret.
pub struct Review {
    stream: protected::Plan,
    origin: Origin,
}
pub(crate) struct Origin {
    pub client: Arc<Client>,
    pub connection: Option<String>,
    pub yard: String,
    pub profile: String,
}

/// Plans the connection of a profile on a protected stream. Blocks.
pub fn plan(
    client: &Arc<Client>,
    connection: Option<String>,
    yard: String,
    form: &Form,
    values: &[String],
    cancel: &Cancel,
) -> Result<Review, NativeError> {
    let origin = Origin {
        client: client.clone(),
        connection,
        yard,
        profile: form.profile.clone(),
    };
    let stream = client.plan_protected(origin.request(form, values)?, cancel)?;
    origin.review(stream)
}
impl Origin {
    pub(crate) fn request(
        &self,
        form: &Form,
        values: &[String],
    ) -> Result<protected::Request, NativeError> {
        Ok(protected::Request {
            kind: Kind::ProfileSetup,
            connection: self.connection.clone(),
            yard: Some(self.yard.clone()),
            command: "profile".into(),
            arguments: form.arguments(values)?,
        })
    }
    pub(crate) fn review(self, stream: protected::Plan) -> Result<Review, NativeError> {
        names_readers(stream.review())?;
        Ok(Review {
            stream,
            origin: self,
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
impl Review {
    /// Show all of its consequences: they say where the secret goes and who can read it.
    pub fn plan(&self) -> &OperationPlan {
        self.stream.review()
    }
    /// The limit for `secret_input`.
    pub fn max_input(&self) -> usize {
        self.stream.max_input().unwrap_or(0)
    }
    /// Sends the secret once. After an unknown outcome the state is read, and nothing is sent
    /// again. Blocks.
    pub fn confirm(self, secret: Secret) -> Finished {
        match self.stream.confirm(Some(secret)) {
            Outcome::Done(_) => Finished::Connected,
            Outcome::Unchanged(error) => Finished::Unchanged(error),
            Outcome::Unknown(error) => Finished::Unknown(error, Box::new(self.origin.progress())),
        }
    }
}
pub enum Finished {
    /// Only the first step is done. Read the progress and offer the next one.
    Connected,
    Unchanged(NativeError),
    /// With what the host shows now. Trying again is safe: the host refuses to replace a
    /// connection that exists.
    Unknown(NativeError, Box<Progress>),
}

/// The one switch that the user sees for everything after the connection. The profile and the mode
/// of Git are details of its plans.
pub const USE_FOR_GIT: &str = "Use GitHub for Git in this yard";

const GITHUB: &str = "github";
const GIT_MODE: &str = "GITHUB_GIT_MODE";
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
#[derive(Debug, PartialEq, Eq)]
pub struct Git {
    /// Whether the saved choice lets Git use GitHub, whoever made it.
    pub saved: Step,
    /// Whether the yard has the saved choice, also if that is "off".
    pub applied: Step,
    /// The plans that save a choice, or why it cannot be made here.
    pub turn_on: Result<Operation, &'static str>,
    pub turn_off: Result<Operation, &'static str>,
    /// The operation that applies the saved choice. `None` if it needs none.
    pub apply: Option<Operation>,
    /// Somebody saved a choice, which can be "off".
    chosen: bool,
}
/// Which steps are done, also when somebody did them elsewhere.
#[derive(Debug, PartialEq, Eq)]
pub struct Progress {
    pub connected: Step,
    pub enabled: Step,
    /// Only for GitHub.
    pub git: Option<Git>,
}
/// What to offer next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Connect,
    Enable,
    SaveGit,
    ApplyGit,
    Nothing,
}
impl Progress {
    pub fn next(&self) -> Next {
        if self.connected != Step::Done {
            return Next::Connect;
        }
        let Some(git) = &self.git else {
            return if self.enabled == Step::Done {
                Next::Nothing
            } else {
                Next::Enable
            };
        };
        match (&self.enabled, &git.saved, &git.applied) {
            (Step::NotDone, ..) => Next::Enable,
            (Step::Done, Step::Done, Step::Done) => Next::Nothing,
            // It installs the profile too.
            (_, Step::Done, _) => Next::ApplyGit,
            // "Off" is saved, but the yard can still have the old choice.
            (_, Step::NotDone, Step::NotDone | Step::Unknown(_)) if git.chosen => Next::ApplyGit,
            (Step::Done, ..) => Next::SaveGit,
            (Step::Unknown(_), ..) => Next::Enable,
        }
    }
    /// What is done and what is left. Read the progress again after a step that failed, then this
    /// says what stays.
    pub fn text(&self) -> &'static str {
        match self.next() {
            Next::Connect => "The host does not show a connection.",
            Next::Enable => {
                "The connection is stored on the host and stays there. This yard does not use it yet."
            }
            Next::SaveGit => {
                "The connection is stored and this yard has it. Git in this yard does not use it yet."
            }
            Next::ApplyGit => {
                "The connection and the choice for Git are saved. This yard has to be updated before the choice takes effect."
            }
            Next::Nothing => "Everything is set up.",
        }
    }
}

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
    let git = settings.map(|settings| {
        let applied = found.map_or(Step::Unknown(error.clone()), installed);
        match settings {
            Ok(Part::Read(list)) => Git::of(
                list.iter().find(|setting| setting.name() == GIT_MODE),
                applied,
            ),
            Ok(Part::Unavailable(_)) => Git::of(None, applied),
            Ok(Part::Failed(error)) | Err(error) => Git {
                saved: Step::Unknown(Some(error)),
                ..Git::of(None, applied)
            },
        }
    });
    let open = git
        .as_ref()
        .is_some_and(|git| git.chosen || matches!(git.saved, Step::Unknown(_)));
    Progress {
        connected,
        enabled: found.map_or(Step::Unknown(error), |entry| enabled(entry, open)),
        git,
    }
}

impl Git {
    fn of(setting: Option<&Setting>, applied: Step) -> Self {
        let Some(setting) = setting else {
            let missing = "This server does not offer this choice.";
            return Self {
                saved: Step::Unknown(None),
                applied,
                turn_on: Err(missing),
                turn_off: Err(missing),
                apply: None,
                chosen: false,
            };
        };
        let change = |value: &str| {
            writable(setting)?;
            if !setting.choices().iter().any(|choice| choice == value) {
                return Err("This server does not offer this choice.");
            }
            let words = ["set", GIT_MODE, value, "--scope", "yard", "--local"];
            Ok(operation("config", &words))
        };
        Self {
            // Another value of the host, such as another order, is a choice that Veranda keeps.
            saved: match setting.value() {
                Some(OFF) => Step::NotDone,
                Some(value) if setting.choices().iter().any(|choice| choice == value) => Step::Done,
                _ => Step::Unknown(None),
            },
            chosen: setting
                .provenance()
                .iter()
                .any(|level| level.scope() != "default" && level.status() != "unset"),
            applied,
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
        Err("The owner session was started with a fixed value, which overrides every saved choice.")
    } else {
        Ok(())
    }
}
/// The contract's own question: a plan of the setup without fields and without changes means
/// connected. A host without a connection refuses it with a general error, which is no proof.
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
/// Whether the running yard has the profile as it is configured now. The host's check compares the
/// yard with the evaluated settings of the profile, for GitHub also with the mode of Git.
fn installed(profile: &Profile) -> Step {
    match profile.converged() {
        Convergence::Current => Step::Done,
        Convergence::ChangesRequired => Step::NotDone,
        _ => Step::Unknown(None),
    }
}
/// A difference does not say what is missing. If a choice for Git is saved or cannot be read, it can
/// be only that.
fn enabled(profile: &Profile, git_open: bool) -> Step {
    match installed(profile) {
        _ if !profile.selected() => Step::NotDone,
        Step::NotDone if git_open => Step::Unknown(None),
        step => step,
    }
}

#[cfg(test)]
#[path = "profile_setup_tests.rs"]
mod tests;
