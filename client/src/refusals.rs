//! Typed owner refusals from Yard RPC `error.data`. The owner sends only
//! value-free texts; this client still accepts the data only within the
//! contract bounds and otherwise keeps the fixed text for the error code.
use crate::local_fleet::safe_name;
use crate::protocol::{RefusalSource, MAX_ARRAY_ITEMS};
use crate::words::{hidden, said};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_TEXT: usize = 512;
const MAX_NAME: usize = 128;
/// The host refusals whose published next step is no command.
const HOST_CODES: [&str; 2] = ["config-git-auth", "yard-ssh-active"];
/// Stands with every other step.
pub const NO_STEP: &str = "It needs a step on the host that Veranda cannot do yet.";
pub const NEEDS_ROOT: &str =
    "This needs administrator rights on the host, and it did not get them.";

/// One independent owner refusal and its next step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Refusal {
    pub source: RefusalSource,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// The rendered recovery command, such as `yard migrate`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The way out that the owner offers. Whoever makes a button of it checks that it is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair: Option<Repair>,
}

/// A request for `operation.plan` within the bounds of the contract.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Repair {
    pub command: String,
    pub arguments: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yard: Option<String>,
}
impl Repair {
    /// `None` for anything else; the refusal is then shown without a button.
    fn decode(value: &Value) -> Option<Self> {
        let repair = Self::deserialize(value).ok()?;
        let short = |value: &String| text(value, MAX_NAME);
        (short(&repair.command)
            && repair.arguments.len() <= 16
            && repair.arguments.iter().all(short)
            && repair.yard.as_deref().is_none_or(safe_name))
        .then_some(repair)
    }
}

/// Every refusal the owner determined, in the owner's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Refusals {
    pub items: Vec<Refusal>,
    /// Refusals beyond the contract bound.
    pub omitted: u32,
    /// The owner had causes that are not typed refusals.
    pub incomplete: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireData {
    schema_version: u32,
    refusals: Vec<Value>,
    #[serde(default)]
    omitted: u32,
    #[serde(default)]
    incomplete: bool,
}

#[derive(Deserialize)]
struct WireRefusal {
    source: RefusalSource,
    code: String,
    resource: Option<String>,
    text: String,
    next: Option<String>,
    action: Option<WireAction>,
    repair: Option<Value>,
}

#[derive(Deserialize)]
struct WireAction {
    verb: String,
    command: String,
}

/// Why `error.data` was not accepted; names no owner text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejected {
    Shape,
    Schema,
    Bounds,
    Text,
}

impl Rejected {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shape => "shape",
            Self::Schema => "schema-version",
            Self::Bounds => "bounds",
            Self::Text => "text",
        }
    }
}

/// Accepts the whole data object or nothing: a partially valid list could
/// hide the refusal that matters. Unknown sources retain an explicit marker.
pub fn parse(data: &Value) -> Result<Refusals, Rejected> {
    let wire = WireData::deserialize(data).map_err(|_| Rejected::Shape)?;
    if wire.schema_version != 1 {
        return Err(Rejected::Schema);
    }
    if wire.refusals.is_empty() || wire.refusals.len() > MAX_ARRAY_ITEMS {
        return Err(Rejected::Bounds);
    }
    let mut items = Vec::with_capacity(wire.refusals.len());
    let incomplete = wire.incomplete;
    for refusal in wire.refusals {
        let refusal = WireRefusal::deserialize(refusal).map_err(|_| Rejected::Shape)?;
        if !name(refusal.source.as_str())
            || !name(&refusal.code)
            || !text(&refusal.text, MAX_TEXT)
            || !optional(&refusal.resource, MAX_NAME)
            || !optional(&refusal.next, MAX_TEXT)
        {
            return Err(Rejected::Text);
        }
        let command = match refusal.action {
            Some(action) => {
                if !name(&action.verb)
                    || !text(&action.command, MAX_TEXT)
                    || !action.command.starts_with("yard ")
                {
                    return Err(Rejected::Text);
                }
                Some(action.command)
            }
            None => None,
        };
        items.push(Refusal {
            source: refusal.source,
            code: refusal.code,
            resource: refusal.resource,
            text: refusal.text,
            next: refusal.next,
            command,
            repair: refusal.repair.as_ref().and_then(Repair::decode),
        });
    }
    Ok(Refusals {
        items,
        omitted: wire.omitted,
        incomplete,
    })
}

fn name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_NAME
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte))
}
fn text(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.len() <= limit && !value.chars().any(|c| c.is_control() || hidden(c))
}

fn optional(value: &Option<String>, limit: usize) -> bool {
    value.as_deref().is_none_or(|value| text(value, limit))
}

impl Refusal {
    /// Something has to be done that Veranda cannot do: a command, or an unknown step on the host.
    pub fn asks(&self) -> bool {
        let known = self.next.is_some() && HOST_CODES.contains(&&*self.code);
        self.command.is_some() || self.source == RefusalSource::Host && !known
    }
    /// The host wants the rights of an administrator.
    pub fn needs_root(&self) -> bool {
        self.source == RefusalSource::Host && self.code == "root-authorization-unavailable"
    }
    /// What helps, in the words of Subyard.
    pub fn help(&self) -> Option<String> {
        let next = self.next.as_deref()?;
        Some(format!("What helps, as {}", said(next)))
    }
}

/// Why a host did not give an operation administrator rights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootRefusal {
    /// Its session could ask nobody.
    Unavailable,
    Failed,
    TimedOut,
    /// The policy of the host asks again within one operation.
    NotSessionWide,
}

impl Refusals {
    /// The refused administrator rights, if they are the whole cause.
    pub fn root(&self) -> Option<RootRefusal> {
        let [only] = &self.items[..] else {
            return None;
        };
        if only.source != RefusalSource::Host || self.omitted != 0 || self.incomplete {
            return None;
        }
        match only.code.as_str() {
            "root-authorization-unavailable" => Some(RootRefusal::Unavailable),
            "root-authorization-failed" => Some(RootRefusal::Failed),
            "root-authorization-timed-out" => Some(RootRefusal::TimedOut),
            "root-authorization-not-session-wide" => Some(RootRefusal::NotSessionWide),
            _ => None,
        }
    }
    /// The refusals for users: the words of Subyard, marked as such. A command is no answer in
    /// Veranda, so a step that needs one is one that Veranda does not offer.
    pub fn plain(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for refusal in &self.items {
            lines.push(said(&refusal.text));
            lines.extend(refusal.help());
            if refusal.needs_root() {
                lines.push(NEEDS_ROOT.into());
            } else if refusal.asks() {
                lines.push(NO_STEP.into());
            }
        }
        lines.extend(self.left_out());
        lines
    }
    fn left_out(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.omitted != 0 {
            lines.push(format!(
                "{} more causes that the host did not name.",
                self.omitted
            ));
        }
        if self.incomplete {
            lines.push("There are other causes that the host did not name.".into());
        }
        lines
    }
    /// For the advanced details: one line per refusal with its next step or command, then what was left out.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for refusal in &self.items {
            let source = if matches!(refusal.source, RefusalSource::Unknown(_)) {
                "unknown source · "
            } else {
                ""
            };
            lines.push(format!("• {source}{}", refusal.text));
            let next = match (&refusal.next, &refusal.command) {
                (Some(next), Some(command)) => Some(format!("{next}, then run {command}")),
                (None, Some(command)) => Some(format!("run {command}")),
                (Some(next), None) => Some(next.clone()),
                (None, None) => None,
            };
            if let Some(next) = next {
                lines.push(format!("  Next: {next}"));
            }
        }
        lines.extend(self.left_out());
        lines
    }
}

#[cfg(test)]
#[path = "refusals_tests.rs"]
mod tests;
