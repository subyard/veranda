//! The state of a host and of a yard: one word that the navigator, the headers and the checks share.
use crate::model::{Host, Phase};
use veranda_lib::local_fleet::LocalYard;

/// The state icons. A file with this name is compiled into the desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Running,
    Stopped,
    Busy,
    Waiting,
    Unknown,
    Attention,
    Error,
    Offline,
    Key,
    Ok,
    Info,
}
impl Icon {
    pub const ALL: [Self; 11] = [
        Self::Running,
        Self::Stopped,
        Self::Busy,
        Self::Waiting,
        Self::Unknown,
        Self::Attention,
        Self::Error,
        Self::Offline,
        Self::Key,
        Self::Ok,
        Self::Info,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Running => "veranda-running-symbolic",
            Self::Stopped => "veranda-stopped-symbolic",
            Self::Busy => "veranda-busy-symbolic",
            Self::Waiting => "veranda-waiting-symbolic",
            Self::Unknown => "veranda-unknown-symbolic",
            Self::Attention => "veranda-attention-symbolic",
            Self::Error => "veranda-error-symbolic",
            Self::Offline => "veranda-offline-symbolic",
            Self::Key => "veranda-key-symbolic",
            Self::Ok => "veranda-ok-symbolic",
            Self::Info => "veranda-info-symbolic",
        }
    }
    /// The colour, always second to the shape.
    pub fn style(self) -> &'static str {
        match self {
            Self::Running | Self::Ok => "success",
            Self::Attention | Self::Unknown => "warning",
            Self::Waiting => "accent",
            Self::Error | Self::Key => "error",
            Self::Stopped | Self::Busy | Self::Offline | Self::Info => "dim-label",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostState {
    NotLoaded,
    Connecting,
    Connected,
    /// It was read, and no session is open since.
    Seen,
    Refreshing,
    /// Something changed on the host after the last read.
    Changed,
    Reconnecting,
    Unreachable,
    KeyChanged,
    SignIn,
    Incompatible,
    /// The settings of a yard make the whole host unreadable.
    Unloaded,
}
impl HostState {
    fn label(self) -> &'static str {
        match self {
            Self::NotLoaded => "Not connected",
            Self::Connecting => "Connecting…",
            Self::Connected => "Connected",
            Self::Seen => "Seen",
            Self::Refreshing => "Refreshing…",
            Self::Changed => "Changed since the last read",
            Self::Reconnecting => "Reconnecting…",
            Self::Unreachable => "Can’t be reached",
            Self::KeyChanged => "Server key changed",
            Self::SignIn => "Sign-in refused",
            Self::Incompatible => "Needs an update",
            Self::Unloaded => "Settings do not load",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Self::NotLoaded => Icon::Stopped,
            Self::Connecting | Self::Refreshing | Self::Changed | Self::Reconnecting => Icon::Busy,
            Self::Connected => Icon::Ok,
            Self::Seen => Icon::Info,
            Self::Unreachable => Icon::Offline,
            Self::KeyChanged => Icon::Key,
            Self::SignIn | Self::Unloaded => Icon::Error,
            Self::Incompatible => Icon::Attention,
        }
    }
}

/// Why the last read of a host failed. It holds while another attempt is under way, so that
/// neither its yards nor their actions come back before the host has answered.
pub fn failure(host: &Host) -> Option<HostState> {
    let error = host.error()?;
    Some(match error.code.as_str() {
        _ if error.unavailable.is_some() => HostState::Incompatible,
        _ if !error.yards().is_empty() => HostState::Unloaded,
        "ssh_host_key_changed" | "host_key_changed" | "host_identity_changed" => {
            HostState::KeyChanged
        }
        "ssh_authentication_failed" | "ssh_agent_unavailable" => HostState::SignIn,
        "incompatible_engine" | "capability_missing" => HostState::Incompatible,
        _ => HostState::Unreachable,
    })
}

/// Another machine may answer behind a changed key, so nothing known of the old one is shown.
pub fn hides_yards(host: &Host) -> bool {
    failure(host) == Some(HostState::KeyChanged)
}

pub fn host_state(host: &Host) -> HostState {
    match host.phase {
        Phase::Reconnecting => HostState::Reconnecting,
        Phase::Reading if host.snapshot.is_some() && host.error().is_none() => {
            HostState::Refreshing
        }
        Phase::Reading => HostState::Connecting,
        Phase::Idle => failure(host).unwrap_or(match &host.snapshot {
            None => HostState::NotLoaded,
            Some(_) if host.seen().is_some() => HostState::Seen,
            Some(_) if host.fresh => HostState::Connected,
            Some(_) => HostState::Changed,
        }),
    }
}

/// How a time of a host is told: "at 10:42".
pub type Clock<'a> = &'a dyn Fn(&str) -> String;

/// The state of a host in the words of every list and page.
pub fn said(host: &Host, clock: Clock) -> String {
    let state = host_state(host);
    match host.seen() {
        Some(time) if state == HostState::Seen => format!("{} {}", state.label(), clock(time)),
        _ => state.label().into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YardState {
    Running,
    Stopped,
    NotCreated,
    /// It runs, but it has no network address yet.
    Waiting,
    /// An operation that Veranda itself started on it.
    Working(&'static str),
    /// A word that Veranda does not know, as the host sent it.
    Unknown(String),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Power {
    pub start: bool,
    pub stop: bool,
    pub create: bool,
}
impl YardState {
    pub fn label(&self) -> String {
        match self {
            Self::Running => "Running".into(),
            Self::Stopped => "Stopped".into(),
            Self::NotCreated => "Not created".into(),
            Self::Waiting => "Waiting for an address".into(),
            Self::Working(what) => (*what).into(),
            Self::Unknown(word) if word.eq_ignore_ascii_case("unknown") => "Unknown".into(),
            Self::Unknown(word) => format!("Unknown: Subyard says “{word}”"),
        }
    }
    pub fn icon(&self) -> Icon {
        match self {
            Self::Running => Icon::Running,
            Self::Stopped | Self::NotCreated => Icon::Stopped,
            Self::Waiting => Icon::Waiting,
            Self::Working(_) => Icon::Busy,
            Self::Unknown(_) => Icon::Unknown,
        }
    }
    /// The actions that a page offers. Both are there while the state is unknown, and none while
    /// Veranda changes it.
    pub fn power(&self) -> Power {
        Power {
            start: matches!(self, Self::Stopped | Self::Unknown(_)),
            stop: matches!(self, Self::Running | Self::Waiting | Self::Unknown(_)),
            create: *self == Self::NotCreated,
        }
    }
}

/// `working` is what an operation of Veranda does to this yard now.
pub fn yard_state(yard: &LocalYard, working: Option<&'static str>) -> YardState {
    if let Some(what) = working {
        return YardState::Working(what);
    }
    match yard.state.to_ascii_lowercase().as_str() {
        "running" if !yard.waiting_for_addresses.is_empty() => YardState::Waiting,
        "running" => YardState::Running,
        "stopped" => YardState::Stopped,
        "not_created" => YardState::NotCreated,
        _ => YardState::Unknown(yard.state.clone()),
    }
}

/// What a list says of a yard. What was seen before the connection failed is no state of today.
pub fn shown(host: &Host, yard: &YardState, clock: Clock) -> (Icon, String) {
    if failure(host).is_some() {
        let seen = yard.label().to_lowercase();
        (Icon::Unknown, format!("Last seen {seen}"))
    } else if let Some(time) = host.seen() {
        let text = format!("{}, seen {}", yard.label(), clock(time));
        (yard.icon(), text)
    } else {
        (yard.icon(), yard.label())
    }
}

/// What a submitted command does, in a word for the state of its yard.
pub fn working(command: &str) -> &'static str {
    match command {
        "start" => "Starting…",
        "stop" => "Stopping…",
        "init" => "Applying settings…",
        "provision" => "Setting up…",
        "clone" => "Adding a project…",
        "remove" => "Removing a project…",
        "cleanup" => "Cleaning up…",
        "teardown" => "Removing…",
        _ => "Changing…",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::fleet;
    use crate::model::Model;
    use veranda_lib::functions::Function;
    use veranda_lib::local_fleet::NativeError;

    #[test]
    fn each_failure_of_a_host_has_the_state_that_says_what_to_do() {
        let mut host = Model::new(vec![]).hosts.remove(0);
        host.phase = Phase::Idle;
        assert_eq!(host_state(&host), HostState::NotLoaded);
        host.phase = Phase::Reading;
        assert_eq!(host_state(&host), HostState::Connecting);
        host.snapshot = Some(fleet(None));
        assert_eq!(host_state(&host), HostState::Refreshing);
        host.phase = Phase::Idle;
        let at = |time: &str| format!("at {time}");
        for fresh in [true, false] {
            host.fresh = fresh;
            assert_eq!(said(&host, &at), "Seen at now");
            let yard = shown(&host, &YardState::Running, &at);
            assert_eq!(yard, (Icon::Running, "Running, seen at now".into()));
        }
        host.session = true;
        assert_eq!(host_state(&host), HostState::Changed);
        assert_eq!(shown(&host, &YardState::Running, &at).1, "Running");
        host.fresh = true;
        assert_eq!(host_state(&host), HostState::Connected);
        host.fresh = false;
        for (code, state) in [
            ("ssh_host_key_changed", HostState::KeyChanged),
            ("host_identity_changed", HostState::KeyChanged),
            ("ssh_authentication_failed", HostState::SignIn),
            ("ssh_agent_unavailable", HostState::SignIn),
            ("incompatible_engine", HostState::Incompatible),
            ("capability_missing", HostState::Incompatible),
            ("disconnected", HostState::Unreachable),
            ("a_later_code", HostState::Unreachable),
        ] {
            host.set_error(NativeError::new(code, "x"));
            assert_eq!(host_state(&host), state, "{code}");
            assert_eq!(failure(&host), Some(state), "{code}");
            assert_eq!(hides_yards(&host), state == HostState::KeyChanged);
        }
        // A refused version is an answer for the whole host, whatever its code is.
        let mut refused = NativeError::new("later", "x");
        let old = veranda_lib::functions::Subyard::new("0.1.0", 1, vec![]);
        refused.unavailable = old.offers(Function::Inventory).err();
        host.set_error(refused);
        assert_eq!(host_state(&host), HostState::Incompatible);
        // An attempt that is under way is the state; the last cause stays known.
        host.phase = Phase::Reading;
        assert_eq!(host_state(&host), HostState::Connecting);
        host.phase = Phase::Reconnecting;
        assert_eq!(host_state(&host), HostState::Reconnecting);
        assert_eq!(failure(&host), Some(HostState::Incompatible));
    }

    #[test]
    fn a_yard_state_ignores_case_and_keeps_an_unknown_word() {
        let mut yard = fleet(None).owner.yards.remove(0);
        for (word, state) in [
            ("RUNNING", YardState::Running),
            ("Running", YardState::Running),
            ("stopped", YardState::Stopped),
            ("NOT_CREATED", YardState::NotCreated),
            ("Frozen", YardState::Unknown("Frozen".into())),
        ] {
            yard.state = word.into();
            assert_eq!(yard_state(&yard, None), state);
        }
        assert_eq!(
            yard_state(&yard, None).label(),
            "Unknown: Subyard says “Frozen”"
        );
        let power = yard_state(&yard, None).power();
        assert!(power.start && power.stop && !power.create);
        let create = Power {
            create: true,
            ..Power::default()
        };
        assert_eq!(YardState::NotCreated.power(), create);
        assert_eq!(YardState::Unknown("UNKNOWN".into()).label(), "Unknown");
        yard.state = "Running".into();
        yard.waiting_for_addresses = vec!["ipv4".into()];
        assert_eq!(yard_state(&yard, None), YardState::Waiting);
        let stopping = yard_state(&yard, Some(working("stop")));
        assert_eq!(stopping.label(), "Stopping…");
        assert_eq!(stopping.power(), Power::default());
    }

    #[test]
    fn states_differ_in_shape_and_not_only_in_colour() {
        let mut names: Vec<_> = Icon::ALL.iter().map(|icon| icon.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Icon::ALL.len());
    }
}
