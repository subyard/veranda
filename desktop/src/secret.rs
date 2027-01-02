//! What the window says about a value that a host stores: a secret of its own, or the one that
//! connects an environment. The value itself is never here.
use crate::password::{Dialog, Next, Told};
use crate::repository::{key_row, KeyRow};
use crate::result::Finding;
use crate::status::Icon;
use crate::wording;
use std::sync::Arc;
use std::time::Instant;
use veranda_lib::actions::Place;
use veranda_lib::client::Client;
use veranda_lib::credentials::{self, Change, Credential, Identity, Ledger, Readers, Seen, Who};
use veranda_lib::local_fleet::NativeError;
use veranda_lib::profile_setup::{self, Operation, Progress, Setup, Step};
use veranda_lib::protected;
use veranda_lib::protocol::PostQuantum;
use veranda_lib::secret_input::{Deletion, Original};

/// A request whose plan needs a value. Its command and arguments say everything about it, so it is
/// planned again like any other.
pub enum Request {
    Credential(Change),
    Connection(Setup),
}
impl Request {
    pub fn of(command: &str, arguments: &[String]) -> Option<Self> {
        Change::of_request(command, arguments)
            .map(Self::Credential)
            .or_else(|| Setup::of_request(command, arguments).map(Self::Connection))
    }
    /// Blocks.
    pub fn plan(
        self,
        client: &Arc<Client>,
        connection: Option<String>,
        yard: Option<String>,
        cancel: &protected::Cancel,
    ) -> Result<(Box<protected::Plan>, Purpose), NativeError> {
        match self {
            Self::Credential(change) => {
                let review = credentials::plan(client, connection, change, cancel)?;
                Ok((review.stream, Purpose::Credential(review.purpose)))
            }
            Self::Connection(setup) => {
                let yard = yard.ok_or_else(|| {
                    NativeError::new("yard_missing", "Open a yard to connect this.")
                })?;
                let review = profile_setup::plan(client, connection, yard, &setup, cancel)?;
                Ok((review.stream, Purpose::Connection(review.purpose)))
            }
        }
    }
}

/// What a planned value is for. It can look at the host afterwards.
pub enum Purpose {
    Credential(credentials::Purpose),
    Connection(profile_setup::Purpose),
}
/// What the host shows after the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub finding: Finding,
    /// What to say if the host did not confirm the change.
    pub unconfirmed: String,
}
impl Purpose {
    /// Reads the host. Nothing is sent again. Blocks.
    pub fn look(&self) -> Look {
        match self {
            Self::Credential(purpose) => {
                let seen = purpose.look();
                let replaced = matches!(seen, Seen::Changed(_)) && self.put_in_use().is_some();
                let more = if replaced { LATER } else { "" };
                Look {
                    finding: match &seen {
                        Seen::Changed(_) => Finding::Confirmed,
                        Seen::Unchanged | Seen::Missing => Finding::Denied,
                        Seen::Unread(_) => Finding::Unread,
                    },
                    unconfirmed: format!("{}{more}", purpose.unconfirmed(&seen)),
                }
            }
            Self::Connection(purpose) => connected(&purpose.look()),
        }
    }
    /// What makes the host use the value, if storing it does not.
    pub fn put_in_use(&self) -> Option<Operation> {
        match self {
            Self::Credential(purpose) => purpose.put_in_use(),
            Self::Connection(_) => None,
        }
    }
    pub fn sheet(&self, place: Place) -> Sheet {
        match self {
            Self::Credential(purpose) => {
                let again = !purpose.same_name().is_empty();
                Sheet::new(purpose.name(), purpose.readers().into(), again, place)
            }
            Self::Connection(purpose) => {
                let name = format!("{} connection", environment(purpose.profile()));
                Sheet::new(&name, purpose.readers().into(), false, place)
            }
        }
    }
}
/// The hosts that can read a value, each with its ID, and what else the plan says.
struct Hosts<'a> {
    known: Vec<(&'a str, &'a Who)>,
    other: &'a [String],
    warning: Option<&'a str>,
}
impl<'a> From<&'a Readers> for Hosts<'a> {
    fn from(readers: &'a Readers) -> Self {
        let known = |reader: &'a credentials::Reader| (reader.id(), reader.who());
        Self {
            known: readers.hosts().iter().map(known).collect(),
            other: readers.other(),
            warning: readers.warning(),
        }
    }
}
/// Another attempt is safe: the host never replaces a connection that exists.
fn connected(progress: &Progress) -> Look {
    let finding = match (&progress.connected, progress.next()) {
        (Step::Done, _) => Finding::Confirmed,
        (_, profile_setup::Next::Connect | profile_setup::Next::TryConnect) => Finding::Denied,
        _ => Finding::Unread,
    };
    Look {
        unconfirmed: format!("The change is unconfirmed. {}", progress.text()),
        finding,
    }
}

/// The environment that Veranda knows by name.
pub const GITHUB: &str = "github";
/// How an environment that needs a connection is called.
pub fn environment(profile: &str) -> &str {
    match profile {
        GITHUB => "GitHub",
        other => other,
    }
}

/// What the plan and the dialog for the value say, apart from the host's own plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    name: String,
    /// A line of the plan as Veranda would show it, and the same with the name of the host.
    readers: Vec<(String, String)>,
    /// Every other line of the plan, which can name readers too.
    other: Vec<String>,
    pub warnings: Vec<String>,
    /// Nobody can say who will read the value, so the safe answer has the focus.
    pub guarded: bool,
}
impl Sheet {
    fn new(name: &str, hosts: Hosts<'_>, again: bool, place: Place) -> Self {
        let own = match place {
            Place::Here => "This computer",
            Place::Server(name) => name,
        };
        // A host with such a name must not pass for the one that the words mean.
        let taken = |name: &str| {
            let words = ["This computer", "This server", own];
            words.iter().any(|word| word.eq_ignore_ascii_case(name))
        };
        let called = |name: &str| {
            let same = |(_, who): &&(&str, &Who)| matches!(who, Who::Named(other) if other == name);
            hosts.known.iter().filter(same).count()
        };
        let named = |(id, who): &(&str, &Who)| {
            let line = |who: &str| format!("{who} can read the value");
            let who = match who {
                Who::Own => own.to_owned(),
                // Another host can have the name of this one, or two of them the same.
                Who::Named(name) if taken(name) || called(name) > 1 => format!("{name} ({id})"),
                Who::Named(name) => name.clone(),
                Who::Unknown => format!("Unknown host ({id})"),
            };
            let raw = wording::consequence(&line(&format!("host {id}")));
            (raw, format!("{}.", line(&who)))
        };
        let mut warnings: Vec<_> = hosts.warning.map(str::to_owned).into_iter().collect();
        let guarded = !warnings.is_empty();
        if again {
            warnings.push(format!("There is a secret with the name {name} already. Another one is stored beside it. To change a value, use “Replace…” in the list."));
        }
        Self {
            name: name.into(),
            readers: hosts.known.iter().map(named).collect(),
            other: hosts
                .other
                .iter()
                .map(|line| wording::consequence(line))
                .collect(),
            warnings,
            guarded,
        }
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The same sentence with the name of the host in it.
    pub fn reader(&self, text: &str) -> Option<&str> {
        let mut known = self.readers.iter();
        known
            .find(|(raw, _)| raw == text)
            .map(|(_, named)| named.as_str())
    }
    /// The line of the plan about the value.
    pub fn fact(place: Place) -> String {
        format!("You enter it after you confirm this plan. Veranda sends it to {place} once and keeps no copy.")
    }
    /// The dialog that takes the value for a confirmed plan.
    pub fn dialog(&self, place: Place, operation: &str, expires: Instant) -> Dialog {
        Dialog {
            title: "Enter the secret",
            intro: format!("{}, to be stored on {place}.", self.name),
            steps: {
                let readers = self.readers.iter().map(|(_, named)| named);
                readers.chain(&self.other).cloned().collect()
            },
            warning: self.warnings.join("\n"),
            question: None,
            label: "Secret value".into(),
            error: None,
            note: match place {
                Place::Here => "Veranda hands it to Subyard once and keeps no copy.".into(),
                Place::Server(name) => format!("It goes to {name} once, over the connection that Veranda has checked. Veranda keeps no copy."),
            },
            operations: vec![operation.into()],
            expires: Some(expires),
            stored: true,
        }
    }
}

/// After a replacement that changes nothing for what uses the secret.
pub const EARLIER: &str =
    "What uses this secret on the host keeps the earlier value until you put the new one in use.";
/// The same after an unknown outcome, where only the list offers it.
const LATER: &str =
    " What uses this secret on the host keeps the earlier value until you choose “Put in use…” in the list.";
pub const PUT_IN_USE: &str = "Put in use…";

/// While the host stores the value.
pub const RUNS: &str =
    "The host stores the value and checks the result. It reports nothing before the end.";
pub const WAITS: &str = "Waits for the secret value.";
/// The user closed the dialog, so nothing was sent.
pub fn cancelled() -> Told {
    Told::new(
        "You cancelled the dialog for the value.",
        "Nothing was changed.",
        Next::PlanAgain,
    )
}
/// How the change failed. After an unknown outcome the host is read, which says more.
pub fn ended(error: &NativeError, unchanged: bool) -> Told {
    let cause = match error.code.as_str() {
        "cancelled" if unchanged => "The operation was cancelled.".into(),
        "plan_stale" if unchanged => "The plan is no longer valid.".into(),
        "protected_value_refused" | "protected_value_invalid" if unchanged => {
            "The host did not take the value.".into()
        }
        _ => error.plain(),
    };
    match unchanged {
        true => Told::new(&cause, "Nothing was changed.", Next::PlanAgain),
        false => Told::new(
            &cause,
            "The value may have been stored. Veranda reads the host now.",
            Next::Refresh,
        ),
    }
}

/// A file whose content was sent, which the user may not want to keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source(Original);
impl Source {
    pub fn new(file: Original) -> Self {
        Self(file)
    }
    /// Only a file that can be known again is offered for deletion.
    pub fn can_go(&self) -> bool {
        self.0.deletable()
    }
    /// Blocks.
    pub fn delete(&self) -> Deletion {
        self.0.delete()
    }
    pub fn name(&self) -> String {
        let path = self.0.path();
        let name = path.file_name().unwrap_or(path.as_os_str());
        name.to_string_lossy().into_owned()
    }
    /// After the host has shown that the value is there.
    pub fn left(&self) -> String {
        format!("The file {} on this computer still has it.", self.name())
    }
}
/// What became of the file, and whether it can still be deleted from here.
pub fn deleted(end: Deletion) -> (&'static str, bool) {
    match end {
        Deletion::Done => ("The file is deleted.", false),
        Deletion::Missing => (
            "The file is not in its folder any more. If it was moved, it still has the value.",
            false,
        ),
        Deletion::Changed => (
            "The file has changed since Veranda read it, so it was not deleted.",
            false,
        ),
        Deletion::Failed => ("The file could not be deleted.", true),
    }
}
/// Beside a chosen file. A token does not have the line break that many programs write; a key of
/// several lines does.
pub fn line_break(value: &protected::Secret) -> Option<&'static str> {
    let bytes = value.expose();
    let one_line = bytes.iter().filter(|byte| **byte == b'\n').count() == 1;
    (one_line && veranda_lib::secret_input::ends_with_line_break(value)).then_some(
        "This file ends with a line break, which is stored too. Tokens and passwords usually have none: enter the value instead if it should not.",
    )
}
/// Beside the field, which shows only dots: a pasted value can bring a line break along.
pub fn typed_line_break(value: &protected::Secret) -> Option<&'static str> {
    let breaks = value.expose().iter().any(|byte| b"\r\n".contains(byte));
    breaks.then_some(
        "This value has a line break, which is stored too. Tokens and passwords usually have none.",
    )
}

/// One stored secret, and why its value cannot be replaced here.
pub fn secret_row(credential: &Credential) -> (KeyRow, Result<(), &'static str>) {
    let replaceable = credential.replaceable();
    let state = match credential.state() {
        // Whether what uses it has this value is not known.
        "active" if credential.put_in_use().is_some() => "stored".to_owned(),
        "active" => "in use".to_owned(),
        other => other.to_owned(),
    };
    let (icon, state) = match &replaceable {
        Ok(()) => (Icon::Ok, state),
        Err(_) if credential.state() == "active" => {
            (Icon::Attention, "changed on two hosts at once".into())
        }
        Err(_) => (Icon::Info, state),
    };
    let mut said = vec![credential.kind().to_owned(), state];
    if credential.consumer() != "none" {
        let used = match credential.consumer() {
            "github-app-key" => "GitHub access",
            other => other,
        };
        said.push(format!("used by {used}"));
    }
    (
        key_row(icon, credential.label(), said.join(" · ")),
        replaceable,
    )
}

/// What to compare before a host is trusted.
fn fingerprints(identity: &Identity) -> Vec<String> {
    let mut lines = vec![];
    if let Some(signing) = identity.signing_fingerprint() {
        lines.push(format!("Signing key {signing}"));
    }
    if let Some(encryption) = identity.age_fingerprint() {
        let safe = match identity.post_quantum() {
            Some(PostQuantum::Yes) => " (safe against quantum computers)",
            _ => "",
        };
        lines.push(format!("Encryption key {encryption}{safe}"));
    }
    lines
}
/// The keys of the host itself, which another host compares.
pub fn own_row(ledger: &Ledger) -> Option<KeyRow> {
    let lines = fingerprints(ledger.own()?);
    (!lines.is_empty()).then(|| key_row(Icon::Info, "Keys of this host", lines.join("\n")))
}
/// What the list of secrets adds to the row of another host.
pub fn with_identity(
    mut row: KeyRow,
    name: &str,
    ledger: Option<&Ledger>,
    advanced: bool,
) -> KeyRow {
    let mut same = ledger.iter().flat_map(|ledger| ledger.hosts());
    let Some(host) = same.find(|host| host.name() == name) else {
        return row;
    };
    let mut lines = vec![std::mem::take(&mut row.detail)];
    if let Some(problem) = host.problem() {
        lines.push(problem.text.into());
        lines.extend(problem.details.filter(|_| advanced));
    }
    lines.extend(fingerprints(host.identity()));
    row.detail = lines.join("\n");
    row
}

#[cfg(test)]
#[path = "secret_tests.rs"]
mod tests;
