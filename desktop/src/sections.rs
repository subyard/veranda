//! The sections of a host and of a yard.

use veranda_lib::functions::{Function, Subyard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Overview,
    Apps,
    Settings,
    Environments,
    Repository,
    Keys,
    Network,
}
impl Section {
    pub const ALL: [Self; 7] = [
        Self::Overview,
        Self::Apps,
        Self::Settings,
        Self::Environments,
        Self::Repository,
        Self::Keys,
        Self::Network,
    ];
    /// The title, which is also the name in the saved selection.
    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Apps => "Apps",
            Self::Settings => "Settings",
            Self::Environments => "Environments",
            Self::Repository => "Repository",
            Self::Keys => "Keys and secrets",
            Self::Network => "Network",
        }
    }
    pub fn icon(self, yard: bool) -> &'static str {
        match self {
            Self::Apps => "veranda-code-symbolic",
            Self::Overview if yard => "veranda-yard-symbolic",
            Self::Overview => "veranda-server-symbolic",
            Self::Settings => "veranda-settings-symbolic",
            Self::Environments => "veranda-environments-symbolic",
            Self::Repository => "veranda-repository-symbolic",
            Self::Keys => "veranda-keys-symbolic",
            Self::Network => "veranda-network-symbolic",
        }
    }
    /// The sections of a yard or of a host, in order. `network` tells whether there is something to
    /// say about the network of this host. A section stays when the host does not offer its
    /// function: it then says which side to update.
    pub fn of(yard: bool, network: bool) -> &'static [Self] {
        const HOST: [Section; 5] = [
            Section::Overview,
            Section::Settings,
            Section::Repository,
            Section::Keys,
            Section::Network,
        ];
        match (yard, network) {
            (true, _) => &[
                Self::Overview,
                Self::Apps,
                Self::Settings,
                Self::Environments,
            ],
            (false, true) => &HOST,
            (false, false) => &HOST[..4],
        }
    }
    /// The section of a saved or clicked title; Overview if it is not among those shown.
    pub fn named(title: &str, shown: &[Self]) -> Self {
        let mut shown = shown.iter().copied();
        shown
            .find(|section| section.title() == title)
            .unwrap_or(Self::Overview)
    }
}

/// Whether the controls of one function work, and the text for the disabled ones if the host does
/// not offer it.
#[derive(Clone, Default)]
pub struct Gate {
    pub open: bool,
    pub reason: Option<String>,
}
impl Gate {
    pub fn new(subyard: &Subyard, function: Function, ready: bool) -> Self {
        let reason = subyard.offers(function).err().map(|answer| answer.text);
        Self {
            open: ready && reason.is_none(),
            reason,
        }
    }
}

/// What the user can do on the open host now. Every page, menu and dialog asks these.
pub struct Gates {
    /// Changes with a plan.
    pub changes: Gate,
    /// Saving for all hosts.
    pub sharing: Gate,
    /// Taking the shared version.
    pub taking: Gate,
    /// Terminals and editors.
    pub sessions: Gate,
    pub creation: Gate,
    /// Projects of a yard.
    pub adding: Gate,
    pub removing: Gate,
    /// A look at the Git server, which changes nothing.
    pub history: Gate,
}
/// What decides the gates besides the functions of the host.
#[derive(Clone, Copy)]
pub struct Moment {
    /// The host was read and nothing changed since.
    pub fresh: bool,
    /// A server is being connected or its key reviewed, or the window closes.
    pub taken: bool,
    /// Drafts and outcomes can be saved.
    pub writable: bool,
}
impl Gates {
    /// `subyard` is what the host reported, if it was read before.
    pub fn new(subyard: Option<&Subyard>, now: Moment) -> Self {
        let gate = |function, ready| {
            subyard.map_or(
                Gate {
                    open: false,
                    reason: None,
                },
                |subyard| Gate::new(subyard, function, ready),
            )
        };
        let ready = now.fresh && !now.taken;
        let changes = gate(Function::Changes, ready && now.writable);
        Self {
            // A new yard needs a plan as well.
            creation: gate(Function::YardCreation, changes.open),
            adding: gate(Function::AddProject, changes.open),
            removing: gate(Function::RemoveProject, changes.open),
            sessions: gate(Function::Sessions, ready),
            history: gate(Function::SettingsHistory, ready),
            sharing: gate(Function::ReceiveAndSave, changes.open),
            taking: gate(Function::TakeShared, changes.open),
            changes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use veranda_lib::vocabulary::CONTRACT_REVISION;

    #[test]
    fn a_title_that_the_object_does_not_have_leads_to_the_overview() {
        let named = |title, yard| Section::named(title, Section::of(yard, true));
        assert_eq!(named("Settings", true), Section::Settings);
        assert_eq!(named("Repository", false), Section::Repository);
        assert_eq!(named("Network", false), Section::Network);
        for (title, yard) in [
            ("Repository", true),
            ("Environments", false),
            // Tabs of an earlier Veranda, as the saved selection holds them.
            ("Diagnostics", true),
            ("Sync", false),
            ("", false),
        ] {
            assert_eq!(named(title, yard), Section::Overview, "{title}");
        }
        let without = Section::of(false, false);
        assert_eq!(Section::named("Network", without), Section::Overview);
    }

    #[test]
    fn a_disabled_control_has_a_text_only_if_the_host_does_not_offer_its_function() {
        let needs = Function::Changes.needs().iter();
        let all: Vec<_> = needs.map(|need| need.as_str().to_owned()).collect();
        let complete = Subyard::new("0.44.0", CONTRACT_REVISION, all);
        for ready in [true, false] {
            let gate = Gate::new(&complete, Function::Changes, ready);
            assert_eq!((gate.open, gate.reason), (ready, None));
            let gate = Gate::new(
                &Subyard::new("0.45.0", CONTRACT_REVISION, vec![]),
                Function::Changes,
                ready,
            );
            assert!(!gate.open);
            assert_eq!(
                gate.reason.as_deref(),
                Some("This server does not offer this.")
            );
        }
    }

    #[test]
    fn a_change_needs_a_host_that_was_read_and_storage_and_a_session_does_not() {
        let all = [
            Function::Changes,
            Function::Sessions,
            Function::YardCreation,
            Function::SettingsHistory,
        ];
        let all = all.iter().flat_map(|function| function.needs());
        let all = all.map(|need| need.as_str().to_owned()).collect();
        let subyard = Subyard::new("0.44.0", CONTRACT_REVISION, all);
        let open = |fresh, taken, writable| {
            let now = Moment {
                fresh,
                taken,
                writable,
            };
            let gates = Gates::new(Some(&subyard), now);
            [gates.changes, gates.creation, gates.sessions, gates.history].map(|gate| gate.open)
        };
        assert_eq!(open(true, false, true), [true; 4]);
        assert_eq!(open(true, false, false), [false, false, true, true]);
        assert_eq!(open(false, false, true), [false; 4]);
        assert_eq!(open(true, true, true), [false; 4]);
        let nothing = Gates::new(
            None,
            Moment {
                fresh: true,
                taken: false,
                writable: true,
            },
        );
        assert!(!nothing.changes.open && nothing.changes.reason.is_none());
    }
}
