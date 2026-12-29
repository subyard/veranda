//! Typed owner refusals from Yard RPC `error.data`. The owner sends only
//! value-free texts; this client still accepts the data only within the
//! contract bounds and otherwise keeps the fixed text for the error code. The window shows
//! Veranda's own words for the codes that it knows.
use crate::functions::Subyard;
use crate::local_fleet::LocalOwnerHost;
use crate::protocol::{Object, RefusalSource, MAX_ARRAY_ITEMS};
use crate::refusal_texts;
use crate::repair::{Offer, Repair};
use crate::words::{hidden, said};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) const MAX_TEXT: usize = 512;
const MAX_NAME: usize = 128;
const MAX_NAMES: usize = 16;
/// Stands with every other step.
pub const NO_STEP: &str = "It needs a step on the host that Veranda cannot do yet.";
pub const NEEDS_ROOT: &str =
    "This needs administrator rights on the host, and it did not get them.";

/// One independent owner refusal. `text`, `next` and `command` are the owner's own words, only for
/// advanced details: the last two are for a terminal.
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
    /// The settings, environments or tools that it is about.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// Absent also if the owner sent one that is not within the contract.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair: Option<Repair>,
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
    action: Option<Object<WireAction>>,
    #[serde(default)]
    names: Vec<String>,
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
    let Object(wire) = Object::<WireData>::deserialize(data).map_err(|_| Rejected::Shape)?;
    if wire.schema_version != 1 {
        return Err(Rejected::Schema);
    }
    if wire.refusals.is_empty() || wire.refusals.len() > MAX_ARRAY_ITEMS {
        return Err(Rejected::Bounds);
    }
    let mut items = Vec::with_capacity(wire.refusals.len());
    let incomplete = wire.incomplete;
    for refusal in wire.refusals {
        let Object(refusal) =
            Object::<WireRefusal>::deserialize(refusal).map_err(|_| Rejected::Shape)?;
        if !name(refusal.source.as_str())
            || !name(&refusal.code)
            || !text(&refusal.text, MAX_TEXT)
            || !optional(&refusal.resource, MAX_NAME)
            || !optional(&refusal.next, MAX_TEXT)
            || refusal.names.len() > MAX_NAMES
            || !refusal.names.iter().all(|name| known_name(name))
        {
            return Err(Rejected::Text);
        }
        let command = match refusal.action {
            Some(Object(action)) => {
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
            names: refusal.names,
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
/// A setting, environment, tool or kind of yard.
fn known_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_NAME
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}
pub(crate) fn text(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.len() <= limit && !value.chars().any(|c| c.is_control() || hidden(c))
}

/// Words of the owner for advanced details, if they can be shown safely.
pub(crate) fn shown(value: &Value, limit: usize) -> Option<String> {
    let text = value.as_str()?;
    let safe = !text.is_empty()
        && text.chars().count() <= limit
        && !text
            .chars()
            .any(|c| (c.is_control() && c != '\n') || hidden(c));
    safe.then(|| text.into())
}

fn optional(value: &Option<String>, limit: usize) -> bool {
    value.as_deref().is_none_or(|value| text(value, limit))
}

impl Refusal {
    fn known(&self) -> Option<String> {
        refusal_texts::text(&self.source, &self.code, &self.names)
    }
    /// Veranda's own words. For a code without them those of Subyard, marked as such.
    pub fn explained(&self) -> String {
        self.known().unwrap_or_else(|| said(&self.text))
    }
    /// Something has to be done that Veranda cannot do: a command, or an unknown step on the host.
    /// Its own words say what to do.
    pub fn asks(&self) -> bool {
        self.known().is_none() && (self.command.is_some() || self.source == RefusalSource::Host)
    }
    /// The host wants the rights of an administrator.
    pub fn needs_root(&self) -> bool {
        self.source == RefusalSource::Host && self.code == "root-authorization-unavailable"
    }
    /// What helps, in the words of Subyard, if there are none of Veranda.
    pub fn help(&self) -> Option<String> {
        let next = self.next.as_deref().filter(|_| self.known().is_none())?;
        Some(format!("What helps, as {}", said(next)))
    }
    /// The way out that the owner offers, if Veranda knows it. `subyard` and `host` are those of
    /// the connection that answered.
    pub fn offer(&self, subyard: &Subyard, host: &LocalOwnerHost) -> Option<Offer> {
        self.repair.as_ref()?.offer(subyard, host)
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
    /// The refused administrator rights, if they are the whole cause. Whoever explains a failure asks
    /// this first: what helps depends on the plan and on this Veranda.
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
    /// The refusals for users: words of Veranda, or those of Subyard marked as such. A command is
    /// no answer in Veranda, so a step that needs one is one that Veranda does not offer.
    pub fn plain(&self) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for refusal in &self.items {
            let mut said = vec![refusal.explained()];
            said.extend(refusal.help());
            if refusal.needs_root() {
                said.push(NEEDS_ROOT.into());
            } else if refusal.asks() {
                said.push(NO_STEP.into());
            }
            // Several causes can have the same words.
            if !lines.windows(said.len()).any(|lines| lines == said) {
                lines.extend(said);
            }
        }
        lines.extend(self.left_out());
        lines
    }
    /// Causes that the owner has and did not send.
    pub fn left_out(&self) -> Vec<String> {
        let mut lines = Vec::new();
        match self.omitted {
            0 => {}
            1 => lines.push("There is 1 more cause that the host did not name.".into()),
            more => lines.push(format!("{more} more causes that the host did not name.")),
        }
        if self.incomplete {
            lines.push("There are other causes that the host did not name.".into());
        }
        lines
    }
    /// All that the owner sent, for advanced details only.
    pub fn advanced(&self) -> Vec<String> {
        let mut lines = vec![];
        for refusal in &self.items {
            lines.push(format!("{} ({})", refusal.code, refusal.source.as_str()));
            lines.push(refusal.text.clone());
            lines.extend(refusal.resource.clone());
            if !refusal.names.is_empty() {
                lines.push(refusal.names.join(", "));
            }
            lines.extend(refusal.next.clone());
            lines.extend(refusal.command.clone());
        }
        lines
    }
}

#[cfg(test)]
#[path = "refusals_tests.rs"]
mod tests;
