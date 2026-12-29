//! Whether the installed Subyard is complete, as `release.readiness` answers, and which release a
//! plan would make active.
use crate::client::{required, Step};
use crate::local_fleet::NativeError;
use crate::transport;
use serde::Deserialize;

/// A release as the owner names it: the version, and the mark of its build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseId(String);
impl ReleaseId {
    const MARK: usize = 12;
    fn parse(text: &str) -> Option<Self> {
        let (version, mark) = text.rsplit_once('-')?;
        let known = !version.is_empty()
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
            && mark.len() == Self::MARK
            && mark.bytes().all(|b| b.is_ascii_hexdigit());
        known.then(|| Self(text.into()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// The same as the version that a session reports.
    pub fn version(&self) -> &str {
        &self.0[..self.0.len() - Self::MARK - 1]
    }
    /// The one that a step with this consequence makes active.
    pub fn activated(consequence: &str) -> Option<Self> {
        Self::parse(consequence.strip_prefix("activate and verify release ")?)
    }
    /// The release that the plan makes active. A plan that names two or none tells nothing.
    pub(crate) fn of_plan(steps: &[Step]) -> Option<Self> {
        let mut found = steps
            .iter()
            .filter_map(|step| Self::activated(step.consequence()?));
        let first = found.next()?;
        found.all(|other| other == first).then_some(first)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseState {
    Ready,
    /// An update of it was interrupted, or its settings were not brought up to date.
    Unfinished,
    /// Subyard cannot go on by itself. Another attempt can help; otherwise somebody has to look at
    /// the host.
    NeedsCare,
    /// The host could not tell, or in a word that Veranda does not know.
    Unknown,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    status: String,
    code: Option<String>,
    message: Option<String>,
    next: Option<String>,
}
impl Release {
    pub fn state(&self) -> ReleaseState {
        match &*self.status {
            "ready" => ReleaseState::Ready,
            "migration-required" | "recovering" => ReleaseState::Unfinished,
            "operator-action-required" => ReleaseState::NeedsCare,
            _ => ReleaseState::Unknown,
        }
    }
    /// The words of Subyard, for advanced details only: they can name commands.
    pub fn advanced(&self) -> Vec<String> {
        let more = [&self.code, &self.message, &self.next];
        std::iter::once(self.status.clone())
            .chain(more.into_iter().flatten().cloned())
            .collect()
    }
    pub(crate) fn accept(self) -> Result<Self, NativeError> {
        let more = [&self.code, &self.message, &self.next];
        let valid = required(&self.status, 8192)
            && more.into_iter().flatten().all(|text| text.len() <= 8192);
        valid.then_some(self).ok_or_else(transport::invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_release_has_the_version_that_a_session_reports() {
        let id = ReleaseId::parse("0.44.0-a3393ca5ae45").unwrap();
        assert_eq!(
            (id.as_str(), id.version()),
            ("0.44.0-a3393ca5ae45", "0.44.0")
        );
        let next = ReleaseId::parse("1.0.0-rc.1-0123456789ab").unwrap();
        assert_eq!(next.version(), "1.0.0-rc.1");
        for text in [
            "0.44.0",
            "-a3393ca5ae45",
            "0.44.0-a3393ca5ae4",
            "0.44.0-a3393ca5ae4x",
            "0 44-a3393ca5ae45",
        ] {
            assert_eq!(ReleaseId::parse(text), None, "{text}");
        }
    }

    #[test]
    fn only_a_known_word_says_that_an_update_is_finished_or_not() {
        let read = |status: &str| {
            serde_json::from_value::<Release>(json!({"status": status, "next": "yard migrate"}))
                .unwrap()
                .accept()
        };
        for (status, state) in [
            ("ready", ReleaseState::Ready),
            ("migration-required", ReleaseState::Unfinished),
            ("recovering", ReleaseState::Unfinished),
            ("operator-action-required", ReleaseState::NeedsCare),
            ("unknown", ReleaseState::Unknown),
            ("later", ReleaseState::Unknown),
        ] {
            let release = read(status).unwrap();
            assert_eq!(release.state(), state, "{status}");
            assert_eq!(release.advanced(), [status, "yard migrate"]);
        }
        assert!(read("").is_err());
    }
}
