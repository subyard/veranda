//! Connecting a profile, such as GitHub, in two separate plans: `profile setup` stores the fields
//! and the secret on the host, `profile enable` makes the yard use it. The form comes from the
//! host. Its texts are plain text: show them without markup and without links.
use crate::client::{required, Client, OperationPlan, Part, Profile};
use crate::credentials::names_readers;
use crate::functions::{Function, Subyard, Unavailable};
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
    /// Only the first step is done. Offer the second one.
    Connected,
    Unchanged(NativeError),
    /// With what the host shows now. Trying again is safe: the host refuses to replace a
    /// connection that exists.
    Unknown(NativeError, Box<Progress>),
}

/// The command of the second plan. It is an ordinary operation, which may need the administrator
/// password: plan it like any other.
pub fn enable(profile: &str) -> (String, Vec<String>) {
    ("profile".into(), vec!["enable".into(), profile.into()])
}

/// Whether a step is done. A host can leave it open, such as while a yard is stopped.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Done,
    NotDone,
    /// Not known; with the cause if a read failed.
    Unknown(Option<NativeError>),
}
/// Which of the two steps are done.
#[derive(Debug, PartialEq, Eq)]
pub struct Progress {
    pub connected: Step,
    pub enabled: Step,
}
/// What to offer next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Connect,
    Enable,
    Nothing,
}
impl Progress {
    pub fn next(&self) -> Next {
        match (&self.connected, &self.enabled) {
            (Step::Done, Step::Done) => Next::Nothing,
            (Step::Done, _) => Next::Enable,
            _ => Next::Connect,
        }
    }
}

/// Asks the host for both steps. Nothing is changed. Blocks.
pub fn progress(
    client: &Client,
    connection: Option<String>,
    yard: String,
    profile: &str,
) -> Progress {
    Progress {
        connected: connected(client, connection.clone(), yard.clone(), profile),
        enabled: match client.profiles(connection, yard) {
            Ok(Part::Read(list)) => list
                .profiles
                .iter()
                .find(|entry| entry.name() == profile)
                .map_or(Step::Unknown(None), enabled),
            Ok(Part::Unavailable(_)) => Step::Unknown(None),
            Ok(Part::Failed(error)) | Err(error) => Step::Unknown(Some(error)),
        },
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
/// A selected profile is in use only after the host found it installed in the running yard.
fn enabled(profile: &Profile) -> Step {
    match (profile.selected(), profile.converged()) {
        (false, _) => Step::NotDone,
        (true, Convergence::Current) => Step::Done,
        (true, Convergence::ChangesRequired) => Step::NotDone,
        (true, _) => Step::Unknown(None),
    }
}

#[cfg(test)]
#[path = "profile_setup_tests.rs"]
mod tests;
