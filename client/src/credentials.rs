//! The credentials of a host, the hosts that share them, and the two changes that need a secret:
//! add and replace. Everything a host sends is plain text: show it without markup.
use crate::client::{required, Client, OperationPlan, Part};
use crate::functions::{Function, Subyard, Unavailable};
use crate::local_fleet::NativeError;
use crate::protected::{self, Cancel, Kind, Outcome, Secret};
use crate::protocol::{PostQuantum, SyncFailure, MAX_ARRAY_ITEMS};
use crate::transport;
use serde::{Deserialize, Deserializer};
use std::sync::Arc;

/// Said wherever a host needs a locked SSH key: Veranda has no field for its passphrase.
pub const LOCKED_KEY: &str =
    "The SSH key on this host is locked. Its passphrase cannot be entered in Veranda.";

const MAX_LABEL: usize = 128;

/// What `Client::credentials` read.
pub struct CredentialDetails {
    pub(crate) ledger: Part<Ledger>,
    pub(crate) subyard: Subyard,
}
impl CredentialDetails {
    pub fn ledger(&self) -> &Part<Ledger> {
        &self.ledger
    }
    /// Whether the host tells the fingerprints and the class of an error. If not, the answer
    /// stands in their place; the rest of the list does not depend on it.
    pub fn trust(&self) -> Result<(), Unavailable> {
        self.subyard.offers(Function::CredentialTrust)
    }
    /// Whether credentials can be added and replaced.
    pub fn changes(&self) -> Result<(), Unavailable> {
        self.subyard.offers(Function::Credentials)
    }
}

#[derive(Deserialize)]
pub struct Ledger {
    #[serde(deserialize_with = "nullable")]
    credentials: Vec<Credential>,
    #[serde(rename = "self")]
    own: Option<Identity>,
    #[serde(deserialize_with = "nullable")]
    peers: Vec<Host>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    credential_id: String,
    label: String,
    kind: String,
    zone: String,
    consumer: String,
    state: String,
    #[serde(deserialize_with = "nullable")]
    heads: Vec<String>,
    needs_merge: bool,
    conflict: bool,
}
/// The public keys of a host. Compare them before it is trusted.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    signing_fingerprint: Option<String>,
    age_fingerprint: Option<String>,
    pq: Option<PostQuantum>,
}
/// Another host that shares the credentials.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Host {
    name: String,
    role: String,
    manual_only: bool,
    trusted: bool,
    last_success: i64,
    failed: bool,
    host_id: Option<String>,
    error_class: Option<SyncFailure>,
    #[serde(flatten)]
    identity: Identity,
}

/// Go sends an empty list as null.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(source: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::deserialize(source)?.unwrap_or_default())
}

impl Ledger {
    pub(crate) fn accept(self) -> Result<Self, NativeError> {
        let fingerprint = |value: &Option<String>| {
            value.as_ref().is_none_or(|value| {
                (1..=128).contains(&value.len())
                    && value.bytes().all(|byte| byte.is_ascii_graphic())
            })
        };
        let identity = |identity: &Identity| {
            fingerprint(&identity.signing_fingerprint)
                && fingerprint(&identity.age_fingerprint)
                && identity
                    .pq
                    .as_ref()
                    .is_none_or(|pq| required(pq.as_str(), 64))
        };
        let valid = self.credentials.len() <= MAX_ARRAY_ITEMS
            && self.peers.len() <= MAX_ARRAY_ITEMS
            && self.own.as_ref().is_none_or(identity)
            && self.credentials.iter().all(|credential| {
                transport::identity(&credential.credential_id)
                    && credential.heads.len() <= MAX_ARRAY_ITEMS
                    && [
                        &credential.label,
                        &credential.kind,
                        &credential.zone,
                        &credential.consumer,
                        &credential.state,
                    ]
                    .iter()
                    .all(|value| required(value, 8192))
            })
            && self.peers.iter().all(|host| {
                required(&host.name, 8192)
                    && required(&host.role, 8192)
                    && host.host_id.as_ref().is_none_or(|id| required(id, 8192))
                    && host
                        .error_class
                        .as_ref()
                        .is_none_or(|class| required(class.as_str(), 64))
                    && identity(&host.identity)
            });
        valid.then_some(self).ok_or_else(transport::invalid)
    }
    pub fn credentials(&self) -> &[Credential] {
        &self.credentials
    }
    /// The keys of the host that answered. Absent until it has a list of credentials, and always
    /// if [`CredentialDetails::trust`] says that it does not tell them.
    pub fn own(&self) -> Option<&Identity> {
        self.own.as_ref()
    }
    pub fn hosts(&self) -> &[Host] {
        &self.peers
    }
}
impl Credential {
    pub fn id(&self) -> &str {
        &self.credential_id
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn kind(&self) -> &str {
        &self.kind
    }
    pub fn zone(&self) -> &str {
        &self.zone
    }
    pub fn consumer(&self) -> &str {
        &self.consumer
    }
    pub fn state(&self) -> &str {
        &self.state
    }
    /// Why its value cannot be replaced here.
    pub fn replaceable(&self) -> Result<(), &'static str> {
        if self.conflict || self.needs_merge {
            Err("This credential has several versions. Veranda cannot choose one of them yet.")
        } else if self.state != "active" {
            Err("Only an active credential can be replaced.")
        } else {
            Ok(())
        }
    }
}
impl Identity {
    pub fn signing_fingerprint(&self) -> Option<&str> {
        self.signing_fingerprint.as_deref()
    }
    pub fn age_fingerprint(&self) -> Option<&str> {
        self.age_fingerprint.as_deref()
    }
    pub fn post_quantum(&self) -> Option<&PostQuantum> {
        self.pq.as_ref()
    }
}
/// The last failed synchronization with a host.
#[derive(Debug, PartialEq, Eq)]
pub struct Problem {
    pub text: &'static str,
    /// The host's own word for a cause that Veranda does not know.
    pub details: Option<String>,
}
impl Host {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn role(&self) -> &str {
        &self.role
    }
    pub fn trusted(&self) -> bool {
        self.trusted
    }
    pub fn manual_only(&self) -> bool {
        self.manual_only
    }
    /// Unix seconds; 0 means never.
    pub fn last_success(&self) -> i64 {
        self.last_success
    }
    /// The connected host that it is, if the owner knows.
    pub fn host_id(&self) -> Option<&str> {
        self.host_id.as_deref()
    }
    pub fn identity(&self) -> &Identity {
        &self.identity
    }
    pub fn problem(&self) -> Option<Problem> {
        const FAILED: &str = "The last synchronization with this host failed.";
        self.failed.then(|| Problem {
            text: match &self.error_class {
                Some(SyncFailure::Unreachable) => "This host could not be reached.",
                Some(SyncFailure::Busy) => "This host was busy with another change.",
                Some(SyncFailure::UnverifiedHistory) => {
                    "The credential history of this host could not be verified."
                }
                Some(SyncFailure::Other | SyncFailure::Unknown(_)) | None => FAILED,
            },
            details: match &self.error_class {
                Some(SyncFailure::Unknown(class)) => Some(format!("Cause: {class}")),
                _ => None,
            },
        })
    }
}

/// The name and kind of a new credential. Both are stored unencrypted and reach the other hosts:
/// the form says so beside the field.
#[derive(Clone)]
pub struct NewCredential {
    label: String,
    kind: Option<String>,
}
impl NewCredential {
    /// Without a kind the host uses its own default.
    pub fn new(label: &str, kind: Option<&str>) -> Result<Self, NativeError> {
        // The host would read a leading dash as an option.
        if !required(label, MAX_LABEL) || label.trim() != label || label.starts_with('-') {
            return Err(NativeError::new(
                "credential_label_invalid",
                "Enter a name of at most 128 bytes that does not start with a dash or a space.",
            ));
        }
        if kind.is_some_and(|kind| !transport::identity(kind) || kind.starts_with('-')) {
            return Err(NativeError::new(
                "credential_kind_invalid",
                "The kind may have only letters, digits, dots, dashes and underscores.",
            ));
        }
        Ok(Self {
            label: label.into(),
            kind: kind.map(Into::into),
        })
    }
}

/// What a secret is for.
#[derive(Clone)]
pub enum Change {
    Add(NewCredential),
    /// By the ID of a listed credential.
    Replace(String),
}
impl Change {
    fn arguments(&self) -> Vec<String> {
        match self {
            Self::Add(new) => {
                let mut arguments = vec!["add".to_string(), new.label.clone()];
                if let Some(kind) = &new.kind {
                    arguments.extend(["--kind".to_string(), kind.clone()]);
                }
                arguments
            }
            Self::Replace(id) => vec!["rotate".into(), id.clone()],
        }
    }
    /// The listed credentials that this change is about.
    fn concerned(&self, list: &[Credential]) -> Vec<Credential> {
        list.iter()
            .filter(|credential| match self {
                Self::Add(new) => credential.label == new.label,
                Self::Replace(id) => credential.credential_id == *id,
            })
            .cloned()
            .collect()
    }
    /// What the list has now and did not have before.
    fn news(&self, before: &[Credential], now: &[Credential]) -> Vec<Credential> {
        let mut news = self.concerned(now);
        news.retain(|credential| {
            !before.iter().any(|old| {
                old.credential_id == credential.credential_id
                    && (matches!(self, Self::Add(_)) || old.heads == credential.heads)
            })
        });
        news
    }
}

/// Where the change is made and what the list had before it.
pub(crate) struct Origin {
    client: Arc<Client>,
    connection: Option<String>,
    change: Change,
    before: Vec<Credential>,
}
impl Origin {
    fn list(client: &Client, connection: &Option<String>) -> Result<Vec<Credential>, NativeError> {
        let read = client.credentials(connection.clone())?;
        match read.ledger {
            Part::Read(ledger) => Ok(ledger.credentials),
            Part::Unavailable(unavailable) => {
                Err(NativeError::new("capability_missing", unavailable.text))
            }
            Part::Failed(error) => Err(error),
        }
    }
    fn look(&self) -> Seen {
        match Self::list(&self.client, &self.connection) {
            Ok(now) => match self.change.news(&self.before, &now) {
                news if news.is_empty() => Seen::NotYet,
                news => Seen::Changed(news),
            },
            Err(error) => Seen::Unread(error),
        }
    }
}

/// A change to confirm. It names who can read the secret, and it is used once.
pub struct Review {
    stream: protected::Plan,
    origin: Origin,
}

/// Reads the list and then plans the change on a protected stream. Blocks.
pub fn plan(
    client: &Arc<Client>,
    connection: Option<String>,
    change: Change,
    cancel: &Cancel,
) -> Result<Review, NativeError> {
    let origin = prepare(client, connection, change)?;
    let stream = client.plan_protected(origin.request(), cancel)?;
    origin.review(stream)
}
pub(crate) fn prepare(
    client: &Arc<Client>,
    connection: Option<String>,
    change: Change,
) -> Result<Origin, NativeError> {
    let before = change.concerned(&Origin::list(client, &connection)?);
    if matches!(change, Change::Replace(_)) {
        let refused = match before.first() {
            Some(credential) => credential.replaceable().err(),
            None => Some("This credential is no longer in the list. Refresh the list."),
        };
        if let Some(text) = refused {
            return Err(NativeError::new("credential_not_replaceable", text));
        }
    }
    Ok(Origin {
        client: client.clone(),
        connection,
        change,
        before,
    })
}
impl Origin {
    pub(crate) fn request(&self) -> protected::Request {
        protected::Request {
            kind: Kind::Credential,
            connection: self.connection.clone(),
            // The credentials belong to the host.
            yard: None,
            command: "keys".into(),
            arguments: self.change.arguments(),
        }
    }
    pub(crate) fn review(self, stream: protected::Plan) -> Result<Review, NativeError> {
        names_readers(stream.review())?;
        Ok(Review {
            stream,
            origin: self,
        })
    }
}

/// The consequences name every host that can read the value. A plan without any is not shown.
pub(crate) fn names_readers(plan: &OperationPlan) -> Result<(), NativeError> {
    if plan.consequences().is_empty() {
        return Err(NativeError::new(
            "readers_unknown",
            "This server does not say who can read the value, so Veranda does not send it.",
        ));
    }
    Ok(())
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
    /// For an addition: the credentials that already have this name. Another one is stored beside
    /// them, so the user is told before confirming.
    pub fn same_name(&self) -> &[Credential] {
        match self.origin.change {
            Change::Add(_) => &self.origin.before,
            Change::Replace(_) => &[],
        }
    }
    /// Sends the secret once. After an unknown outcome the list is read, and nothing is sent
    /// again. Blocks.
    pub fn confirm(self, secret: Secret) -> Finished {
        match self.stream.confirm(Some(secret)) {
            Outcome::Done(_) => Finished::Done,
            Outcome::Unchanged(error) => Finished::Unchanged(error),
            Outcome::Unknown(error) => Finished::Unknown(Box::new(Unsettled {
                error,
                seen: self.origin.look(),
                origin: self.origin,
            })),
        }
    }
}

pub enum Finished {
    Done,
    Unchanged(NativeError),
    Unknown(Box<Unsettled>),
}

/// What the list shows after an unknown outcome. It is an observation: another computer can have
/// made the change, and the host can still be storing the value.
pub enum Seen {
    /// Credentials that are new, or that have a new version.
    Changed(Vec<Credential>),
    NotYet,
    Unread(NativeError),
}

/// A change whose outcome is unknown.
pub struct Unsettled {
    error: NativeError,
    seen: Seen,
    origin: Origin,
}
impl Unsettled {
    pub fn error(&self) -> &NativeError {
        &self.error
    }
    pub fn seen(&self) -> &Seen {
        &self.seen
    }
    /// Reads the list again. Blocks.
    pub fn look_again(&mut self) {
        self.seen = self.origin.look();
    }
    /// What to tell the user.
    pub fn text(&self) -> &'static str {
        match (&self.origin.change, &self.seen) {
            (Change::Add(_), Seen::Changed(_)) => {
                "The answer of the server was lost. The list now has a new credential with this name. Check it before you add it again."
            }
            (Change::Add(_), Seen::NotYet) => {
                "The answer of the server was lost. The list has no new credential with this name so far, but the server may still be storing it. Look again before you add it once more, otherwise it can be stored twice."
            }
            (Change::Replace(_), Seen::Changed(_)) => {
                "The answer of the server was lost. The list now has a new version of this credential."
            }
            (Change::Replace(_), Seen::NotYet) => {
                "The answer of the server was lost. The list still has the old version of this credential, but the server may still be storing the new one. Look again before you replace it once more."
            }
            (_, Seen::Unread(_)) => {
                "The answer of the server was lost, and the list cannot be read now. Read it before you try again."
            }
        }
    }
}
