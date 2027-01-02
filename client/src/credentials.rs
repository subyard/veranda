//! The credentials of a host, the hosts that share them, and the two changes that need a secret:
//! add and replace. Everything a host sends is plain text: show it without markup.
use crate::client::{required, Client, OperationPlan, Part};
use crate::functions::{Function, Subyard, Unavailable};
use crate::local_fleet::NativeError;
use crate::profile_setup::Operation;
use crate::protected::{self, Cancel, Kind};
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
    actor_id: Option<String>,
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
            identity
                .actor_id
                .as_ref()
                .is_none_or(|id| transport::identity(id))
                && fingerprint(&identity.signing_fingerprint)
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
    fn names(&self) -> Names {
        let own = self.own.iter().map(|own| (own, Who::Own));
        let named = |host: &Host| Who::Named(host.name.clone());
        let peers = self.peers.iter().map(|host| (&host.identity, named(host)));
        own.chain(peers)
            .filter_map(|(identity, who)| Some((identity.actor_id.clone()?, who)))
            .collect()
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
    /// Their order says nothing.
    fn sorted_heads(&self) -> Vec<&String> {
        let mut heads: Vec<_> = self.heads.iter().collect();
        heads.sort();
        heads
    }
    /// The operation that hands the stored value to what uses it on the host. Subyard writes such a
    /// value to a file, and a replacement leaves that file as it was. No answer tells whether the
    /// file has the stored value, so this can always be asked for.
    pub fn put_in_use(&self) -> Option<Operation> {
        let used = self.consumer != "none" && self.replaceable().is_ok();
        let named = transport::identity(&self.zone) && !self.zone.starts_with('-');
        (used && named).then(|| {
            let arguments = vec!["materialize".into(), self.zone.clone()];
            ("keys".into(), arguments)
        })
    }
    /// Why its value cannot be replaced here.
    pub fn replaceable(&self) -> Result<(), &'static str> {
        if self.conflict || self.needs_merge {
            Err("This secret has several versions. Veranda cannot choose one of them yet.")
        } else if self.state != "active" {
            Err("Only a secret in use can be replaced.")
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
                    "The history of the secrets of this host could not be verified."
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
    /// The change that a `keys` request asks for, if it is one of these two.
    pub fn of_request(command: &str, arguments: &[String]) -> Option<Self> {
        let words: Vec<_> = arguments.iter().map(String::as_str).collect();
        match (command, &words[..]) {
            ("keys", ["add", label]) => NewCredential::new(label, None).ok().map(Self::Add),
            ("keys", ["add", label, "--kind", kind]) => {
                NewCredential::new(label, Some(kind)).ok().map(Self::Add)
            }
            ("keys", ["rotate", id]) => Some(Self::Replace((*id).into())),
            _ => None,
        }
    }
    /// Of the command `keys`. The secret is never among them.
    pub fn arguments(&self) -> Vec<String> {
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
    fn compare(&self, before: &[Credential], now: &[Credential]) -> Seen {
        let mut now = self.concerned(now);
        match self {
            Self::Add(_) => now.retain(|credential| {
                !before
                    .iter()
                    .any(|old| old.credential_id == credential.credential_id)
            }),
            Self::Replace(_) if now.is_empty() => return Seen::Missing,
            Self::Replace(_) => now.retain(|credential| {
                !before.iter().any(|old| {
                    old.sorted_heads() == credential.sorted_heads()
                        && (&old.state, old.conflict, old.needs_merge)
                            == (
                                &credential.state,
                                credential.conflict,
                                credential.needs_merge,
                            )
                })
            }),
        }
        if now.is_empty() {
            Seen::Unchanged
        } else {
            Seen::Changed(now)
        }
    }
}

/// Where the change is made and what the list had before it.
pub(crate) struct Origin {
    client: Arc<Client>,
    connection: Option<String>,
    change: Change,
    before: Vec<Credential>,
    names: Names,
}
impl Origin {
    fn list(client: &Client, connection: &Option<String>) -> Result<Ledger, NativeError> {
        let read = client.credentials(connection.clone())?;
        match read.ledger {
            Part::Read(ledger) => Ok(ledger),
            Part::Unavailable(unavailable) => {
                Err(NativeError::new("capability_missing", unavailable.text))
            }
            Part::Failed(error) => Err(error),
        }
    }
    fn look(&self) -> Seen {
        match Self::list(&self.client, &self.connection) {
            Ok(now) => self.change.compare(&self.before, &now.credentials),
            Err(error) => Seen::Unread(error),
        }
    }
}

/// A change to confirm once, on its stream.
pub struct Review {
    pub stream: Box<protected::Plan>,
    pub purpose: Purpose,
}
/// What a secret is for, who can read it, and what the list shows afterwards. It stays when the
/// stream is used up.
pub struct Purpose {
    readers: Readers,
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
    let ledger = Origin::list(client, &connection)?;
    let before = change.concerned(&ledger.credentials);
    if matches!(change, Change::Replace(_)) {
        let refused = match before.first() {
            Some(credential) => credential.replaceable().err(),
            None => Some("This secret is no longer in the list. Refresh the list."),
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
        names: ledger.names(),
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
            chosen: None,
        }
    }
    pub(crate) fn review(self, stream: protected::Plan) -> Result<Review, NativeError> {
        Ok(Review {
            purpose: Purpose {
                readers: Readers::of(stream.review(), &self.names)?,
                origin: self,
            },
            stream: Box::new(stream),
        })
    }
}

/// The hosts that share credentials, by the ID that a plan uses.
pub(crate) type Names = Vec<(String, Who)>;

/// Without an answer the hosts are shown by their IDs. Blocks.
pub(crate) fn names(client: &Client, connection: &Option<String>) -> Names {
    Origin::list(client, connection).map_or_else(|_| vec![], |ledger| ledger.names())
}

/// Who can read the value, from the consequences of a plan. They are free text: one exact form is
/// known, and every other line is kept as it is.
#[derive(Debug, PartialEq, Eq)]
pub struct Readers {
    hosts: Vec<Reader>,
    other: Vec<String>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Reader {
    id: String,
    who: Who,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    /// The host that made the plan. A name could belong to another host too.
    Own,
    /// Another host by its name, which can be that of a second one.
    Named(String),
    Unknown,
}
impl Readers {
    /// A plan without any line is refused.
    pub(crate) fn of(plan: &OperationPlan, names: &Names) -> Result<Self, NativeError> {
        if plan.consequences().is_empty() {
            return Err(NativeError::new(
                "readers_unknown",
                "This server does not say who can read the value, so Veranda does not send it.",
            ));
        }
        let (mut hosts, mut other) = (vec![], vec![]);
        for line in plan.consequences() {
            let id = line
                .strip_prefix("host ")
                .and_then(|rest| rest.strip_suffix(" can read the value"))
                .filter(|id| transport::identity(id));
            let Some(id) = id else {
                other.push(line.clone());
                continue;
            };
            let mut found = names.iter().filter(|(known, _)| known == id);
            hosts.push(Reader {
                id: id.into(),
                // Two hosts with one ID are not told apart.
                who: match (found.next(), found.next()) {
                    (Some((_, who)), None) => who.clone(),
                    _ => Who::Unknown,
                },
            });
        }
        Ok(Self { hosts, other })
    }
    pub fn hosts(&self) -> &[Reader] {
        &self.hosts
    }
    /// Every other line of the plan. Show all of them.
    pub fn other(&self) -> &[String] {
        &self.other
    }
    /// Shown as a warning above the lines. The safe answer then has the focus.
    pub fn warning(&self) -> Option<&'static str> {
        self.hosts
            .is_empty()
            .then_some("Subyard does not say in a form Veranda knows who can read this.")
    }
}
impl Reader {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn who(&self) -> &Who {
        &self.who
    }
}

impl Purpose {
    /// The name of the credential that gets the value.
    pub fn name(&self) -> &str {
        match &self.origin.change {
            Change::Add(new) => &new.label,
            Change::Replace(id) => self.origin.before.first().map_or(id, |old| &old.label),
        }
    }
    /// All consequences of the plan, with the hosts that can read the secret set apart.
    pub fn readers(&self) -> &Readers {
        &self.readers
    }
    /// For an addition: the credentials that already have this name. Another one is stored beside
    /// them, so the user is told before confirming.
    pub fn same_name(&self) -> &[Credential] {
        match self.origin.change {
            Change::Add(_) => &self.origin.before,
            Change::Replace(_) => &[],
        }
    }
    /// What is left to do after a replacement, see [`Credential::put_in_use`]. A new secret of
    /// Veranda is used by nothing on the host.
    pub fn put_in_use(&self) -> Option<Operation> {
        match self.origin.change {
            Change::Add(_) => None,
            Change::Replace(_) => self.origin.before.first()?.put_in_use(),
        }
    }
    /// What the list shows of the change now. Blocks.
    pub fn look(&self) -> Seen {
        self.origin.look()
    }
    /// What to tell the user after an unknown outcome, from what the list shows by now. Nothing is
    /// sent again.
    pub fn unconfirmed(&self, seen: &Seen) -> &'static str {
        match (&self.origin.change, seen) {
            (Change::Add(_), Seen::Changed(_)) => {
                "The change is unconfirmed. The list now has a new secret with this name. Check it before you add it again."
            }
            (Change::Add(_), Seen::Unchanged | Seen::Missing) => {
                "The change is unconfirmed. The list has no new secret with this name so far, but the host may still be storing it. Look again before you add it once more, otherwise it can be stored twice."
            }
            (Change::Replace(_), Seen::Changed(_)) => {
                "The change is unconfirmed. This secret has changed in the list, by this change or by another one. Check it before you replace it again."
            }
            (Change::Replace(_), Seen::Unchanged) => {
                "The change is unconfirmed. The list shows this secret unchanged so far, but the host may still be storing the new value. Look again before you replace it once more."
            }
            (Change::Replace(_), Seen::Missing) => {
                "The change is unconfirmed. This secret is not in the list now. Look again before you do anything else."
            }
            (_, Seen::Unread(_)) => {
                "The change is unconfirmed, and the list cannot be read now. Read it before you try again."
            }
        }
    }
}

/// What the list shows after an unknown outcome. It is an observation: another computer can have
/// made the change, and the host can still be storing the value.
pub enum Seen {
    /// Credentials that are new, or that differ from the time of the plan.
    Changed(Vec<Credential>),
    Unchanged,
    /// The credential to replace is not in the list.
    Missing,
    Unread(NativeError),
}
