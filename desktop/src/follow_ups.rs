//! What an operation that succeeded still needs. It is kept until it is done, also when Veranda is
//! closed in between: a computer that has to be restarted ends Veranda first.
use crate::state::StateKey;
use serde::{Deserialize, Serialize};
use std::fs;
use std::time::Instant;
use veranda_lib::actions::Place;
use veranda_lib::follow_ups::FollowUp;

/// The kinds of the contract. Nothing that a host wrote is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    RestartHost,
    NewLogin,
    Reconnect,
    Unknown,
}
impl Kind {
    fn of(follow_up: &FollowUp) -> Self {
        match follow_up {
            FollowUp::RestartHost => Self::RestartHost,
            FollowUp::NewLogin => Self::NewLogin,
            FollowUp::Reconnect => Self::Reconnect,
            FollowUp::Unknown { .. } => Self::Unknown,
        }
    }
    fn follow_up(self) -> FollowUp {
        match self {
            Self::RestartHost => FollowUp::RestartHost,
            Self::NewLogin => FollowUp::NewLogin,
            Self::Reconnect => FollowUp::Reconnect,
            Self::Unknown => FollowUp::Unknown {
                code: None,
                text: None,
            },
        }
    }
}

/// One step that is left on a host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Left {
    /// The host, never one of its yards.
    pub scope: StateKey,
    pub kind: Kind,
    /// What changes on this computer when the step is done; none where nothing tells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<Marks>,
    /// The end of the operation. After a restart of Veranda every session is a later one.
    #[serde(skip)]
    ended: Option<Instant>,
}

/// What tells on this computer that it was restarted, or that the user logged in again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Marks {
    #[serde(skip_serializing_if = "Option::is_none")]
    boot: Option<String>,
    /// The login session that Veranda was started in.
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    /// The groups of this process, which only a new login changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    groups: Option<String>,
}
impl Marks {
    pub fn read() -> Self {
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok();
        let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
        let groups = status.lines().find_map(|line| line.strip_prefix("Groups:"));
        let marks = Self {
            boot: boot.map(|id| id.trim().to_owned()),
            session: std::env::var("XDG_SESSION_ID").ok(),
            groups: groups.map(|groups| groups.split_whitespace().collect::<Vec<_>>().join(" ")),
        };
        // Whatever is saved must be readable again.
        if marks.valid() {
            marks
        } else {
            Self::default()
        }
    }
    fn all(&self) -> [&Option<String>; 3] {
        [&self.boot, &self.session, &self.groups]
    }
    fn valid(&self) -> bool {
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ');
        let mut marks = self.all().into_iter().flatten();
        marks.all(|mark| mark.len() <= 4096 && mark.chars().all(plain))
    }
    /// One of these is another one now. A mark that is missing on either side says nothing.
    fn changed(&self, now: &Self) -> bool {
        let mut pairs = self.all().into_iter().zip(now.all());
        pairs.any(|(old, now)| old.is_some() && now.is_some() && old != now)
    }
}

impl Left {
    pub fn new(host: &StateKey, follow_up: &FollowUp, marks: &Marks, ended: Instant) -> Self {
        let kind = Kind::of(follow_up);
        let here = host.connection.is_none();
        let mark = match kind {
            Kind::RestartHost => Marks {
                boot: marks.boot.clone(),
                ..Marks::default()
            },
            // A restart comes with a new login as well.
            Kind::NewLogin => marks.clone(),
            Kind::Reconnect | Kind::Unknown => Marks::default(),
        };
        Self {
            scope: StateKey {
                yard: None,
                ..host.clone()
            },
            kind,
            mark: Some(mark).filter(|mark| here && *mark != Marks::default()),
            ended: Some(ended),
        }
    }
    /// The mark is the one of another start or login. Without one nothing is concluded.
    pub fn done(&self, marks: &Marks) -> bool {
        self.mark.as_ref().is_some_and(|mark| mark.changed(marks))
    }
    /// Whether a session that was opened then has all that it needs.
    pub fn ends_with(&self, began: Instant) -> bool {
        let connection = match self.kind {
            Kind::Reconnect => true,
            Kind::NewLogin => self.scope.connection.is_some(),
            Kind::RestartHost | Kind::Unknown => false,
        };
        connection && self.ended.is_none_or(|ended| began > ended)
    }
    /// Whether it is what this follow-up of the same host asks for.
    pub fn is(&self, follow_up: &FollowUp) -> bool {
        self.kind == Kind::of(follow_up)
    }
    pub(crate) fn valid(&self) -> bool {
        self.scope.yard.is_none() && self.mark.as_ref().is_none_or(Marks::valid)
    }
    pub fn text(&self, place: Place) -> String {
        self.kind.follow_up().text(place)
    }
    pub fn needs_user(&self, place: Place) -> bool {
        self.kind.follow_up().needs_user(place)
    }
    /// Only the user can tell when it is done: nothing that Veranda sees does.
    pub fn asks_user(&self, place: Place) -> bool {
        self.needs_user(place) && self.mark.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;
    use crate::worker::Remainder;
    use std::time::Duration;
    use veranda_lib::local_fleet::YardKey;

    fn key(connection: Option<&str>) -> StateKey {
        StateKey {
            connection: connection.map(Into::into),
            host: "atlas".into(),
            yard: Some(YardKey::Name("web".into())),
        }
    }
    fn marks(boot: &str, groups: &str) -> Marks {
        Marks {
            boot: Some(boot.into()),
            session: None,
            groups: Some(groups.into()),
        }
    }
    fn rest(host: StateKey, follow_ups: &[FollowUp]) -> Remainder {
        Remainder {
            host,
            follow_ups: follow_ups.to_vec(),
            ended: Instant::now(),
        }
    }
    fn kinds(state: &AppState) -> Vec<Kind> {
        state.follow_ups.iter().map(|left| left.kind).collect()
    }
    const ALL: [FollowUp; 3] = [
        FollowUp::RestartHost,
        FollowUp::NewLogin,
        FollowUp::Reconnect,
    ];

    #[test]
    fn a_step_on_this_computer_is_done_when_its_mark_changed() {
        let before = marks("a-1", "4 1000");
        let mut state = AppState::default();
        state.keep(&rest(key(None), &ALL), &before);
        // The same operation again adds nothing.
        state.keep(&rest(key(None), &ALL), &before);
        assert_eq!(
            kinds(&state),
            [Kind::RestartHost, Kind::NewLogin, Kind::Reconnect]
        );
        assert!(state
            .follow_ups
            .iter()
            .all(|left| left.scope.yard.is_none()));
        let mut state = AppState::decode(&state.encode().unwrap()).unwrap();
        assert!(!state.settle_follow_ups(&before));
        assert!(!state.settle_follow_ups(&Marks::default()));
        assert!(state.settle_follow_ups(&marks("a-1", "4 27 1000")));
        assert_eq!(kinds(&state), [Kind::RestartHost, Kind::Reconnect]);
        assert!(state.settle_follow_ups(&marks("b-2", "4 1000")));
        assert_eq!(kinds(&state), [Kind::Reconnect]);
        // Another login session, in which the groups happen to be the same.
        let session = |id: &str| Marks {
            session: Some(id.into()),
            ..before.clone()
        };
        let mut state = AppState::default();
        state.keep(&rest(key(None), &ALL), &session("2"));
        assert!(!state.settle_follow_ups(&session("2")));
        assert!(state.settle_follow_ups(&session("3")));
        assert_eq!(kinds(&state), [Kind::RestartHost, Kind::Reconnect]);
    }

    #[test]
    fn a_new_connection_ends_what_needs_nothing_else_and_only_there() {
        let mut state = AppState::default();
        let now = marks("a-1", "4");
        let before = Instant::now();
        for host in [None, Some("one"), Some("two")] {
            state.keep(&rest(key(host), &ALL), &now);
        }
        let host = |connection| StateKey {
            yard: None,
            ..key(connection)
        };
        let one = host(Some("one"));
        let after = Instant::now() + Duration::from_secs(1);
        // The session that carried out the operation answers once more.
        assert!(!state.answered(&one, before));
        // Another computer at the same connection.
        let mut other = one.clone();
        other.host = "another-host".into();
        assert!(!state.answered(&other, after));
        assert!(state.answered(&one, after));
        assert!(!state.answered(&one, after));
        // Every session is a new one after Veranda was closed.
        let mut read = AppState::decode(&state.encode().unwrap()).unwrap();
        assert!(read.answered(&host(Some("two")), before));
        let of = |state: &AppState, host: Option<&str>| {
            let host = host.map(str::to_owned);
            let left = state.follow_ups.iter();
            left.filter(|left| left.scope.connection == host).count()
        };
        assert_eq!((of(&state, None), of(&state, Some("one"))), (3, 1));
        assert_eq!(of(&state, Some("two")), 3);
        // A restart of this computer says nothing about a server.
        state.settle_follow_ups(&marks("b-2", "5"));
        assert_eq!((of(&state, None), of(&state, Some("one"))), (1, 1));
        let server = state.follow_ups[1].clone();
        assert!(server.needs_user(Place::Server("atlas")));
        state.follow_up_done(&server);
        assert_eq!(of(&state, Some("one")), 0);
        // Nobody can do anything on a server that was removed.
        state.forget_drafts("two");
        assert_eq!(of(&state, Some("two")), 0);
    }

    #[test]
    fn the_user_is_asked_only_where_nothing_tells_the_end() {
        let known = marks("a-1", "4");
        let here = |follow_up: &FollowUp, marks: &Marks| {
            let left = Left::new(&key(None), follow_up, marks, Instant::now());
            left.asks_user(Place::Here)
        };
        for follow_up in &ALL {
            assert!(!here(follow_up, &known), "{follow_up:?}");
        }
        assert!(here(&FollowUp::RestartHost, &Marks::default()));
        assert!(here(&FollowUp::NewLogin, &Marks::default()));
        let later = FollowUp::Unknown {
            code: None,
            text: None,
        };
        assert!(here(&later, &known));
        // A server does not tell that it was restarted. Its new login is a new connection.
        let there = |follow_up| {
            let left = Left::new(&key(Some("one")), follow_up, &known, Instant::now());
            left.asks_user(Place::Server("atlas"))
        };
        assert!(there(&FollowUp::RestartHost));
        assert!(!there(&FollowUp::NewLogin) && !there(&FollowUp::Reconnect));
    }

    #[test]
    fn many_hosts_never_make_the_saved_state_unreadable() {
        let mut state = AppState::default();
        for host in 0..30 {
            state.keep(
                &rest(key(Some(&format!("h{host}"))), &ALL),
                &Marks::default(),
            );
        }
        let state = AppState::decode(&state.encode().unwrap()).unwrap();
        // The oldest went first.
        let last = state.follow_ups.last().unwrap();
        assert_eq!(last.scope.connection.as_deref(), Some("h29"));
        assert_eq!(state.follow_ups.len(), 64);
    }

    #[test]
    fn nothing_that_the_host_wrote_is_saved() {
        let mut state = AppState::default();
        let later = FollowUp::Unknown {
            code: Some("later".into()),
            text: Some("run yard later".into()),
        };
        state.keep(&rest(key(None), &[later]), &Marks::default());
        let bytes = String::from_utf8(state.encode().unwrap()).unwrap();
        assert!(bytes.contains("unknown") && !bytes.contains("later"));
        let text = state.follow_ups[0].text(Place::Here);
        assert!(text.contains("Update Veranda"));
        let empty = AppState::default().encode().unwrap();
        assert!(!String::from_utf8(empty).unwrap().contains("follow"));
        let foreign = bytes.replace("\"yard\":null", "\"yard\":{\"name\":\"web\"}");
        assert!(AppState::decode(foreign.as_bytes()).is_err());
    }
}
