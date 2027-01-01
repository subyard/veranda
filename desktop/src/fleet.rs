//! What "Hosts and yards" shows: every host with its yards and where they stand.
use crate::checks::problem_count;
use crate::failure::reason;
use crate::model::{Host, Model, Phase};
use crate::navigator::{NavKey, Working, FILTER_ABOVE};
use crate::status::{
    failure, hides_yards, host_state, said, shown, yard_state, Clock, Icon, YardState,
};
use crate::wording::{kind, plural};
use veranda_lib::local_fleet::{LocalYard, YardKey};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Running,
    Stopped,
    Problems,
}
impl Filter {
    pub const ALL: [Self; 4] = [Self::All, Self::Running, Self::Stopped, Self::Problems];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Running => "Running",
            Self::Stopped => "Stopped",
            Self::Problems => "With problems",
        }
    }
    /// What was last seen of a host that does not answer is no state of now.
    fn passes(self, host: &Host, yard: &LocalYard) -> bool {
        let now = failure(host).is_none().then(|| yard_state(yard, None));
        match self {
            Self::All => true,
            Self::Running => now == Some(YardState::Running),
            Self::Stopped => now == Some(YardState::Stopped),
            Self::Problems => problem_count(yard) > 0,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Yard {
    pub key: YardKey,
    pub icon: Icon,
    pub name: String,
    pub text: String,
    pub problems: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    pub connection: Option<String>,
    pub label: String,
    pub icon: Icon,
    pub state: String,
    pub version: String,
    /// What there is to say in place of the yards, or above those of an earlier read.
    pub note: Option<(Icon, String, String)>,
    pub yards: Vec<Yard>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub summary: String,
    /// The number of yards behind each filter; empty while there are too few yards to filter.
    pub counts: Vec<(Filter, usize)>,
    pub groups: Vec<Group>,
}

fn yards(host: &Host) -> &[LocalYard] {
    match &host.snapshot {
        Some(read) if !hides_yards(host) => &read.owner.yards,
        _ => &[],
    }
}

fn note(host: &Host) -> Option<(Icon, String, String)> {
    let say = |icon, title: &str, text: &str| Some((icon, title.to_owned(), text.to_owned()));
    if let Some(error) = host.error() {
        let hidden = "Its yards are hidden until the server’s key is reviewed.";
        let text = if hides_yards(host) { hidden } else { "" };
        return Some((
            host_state(host).icon(),
            reason(error, host.label()).0,
            text.into(),
        ));
    }
    match &host.snapshot {
        None if host.phase == Phase::Idle => {
            say(Icon::Unknown, "Not read yet", "Open it to read it.")
        }
        None => say(Icon::Busy, "Its yards are being read…", ""),
        Some(read) if read.owner.yards.is_empty() => say(Icon::Info, "No yards on this host", ""),
        Some(_) => None,
    }
}

pub fn page(model: &Model, filter: Filter, working: Working, clock: Clock) -> Page {
    let all = || {
        let hosts = model.hosts.iter();
        hosts.flat_map(|host| yards(host).iter().map(move |yard| (host, yard)))
    };
    let count = |filter: Filter| {
        all()
            .filter(|(host, yard)| filter.passes(host, yard))
            .count()
    };
    let large = count(Filter::All) > FILTER_ABOVE;
    let filter = if large { filter } else { Filter::All };
    let groups = model.hosts.iter().map(|host| {
        let state = host_state(host);
        let listed = yards(host).iter().filter(|yard| filter.passes(host, yard));
        let yard = |yard: &LocalYard| {
            let key: NavKey = (host.connection.clone(), Some(yard.key()));
            let (icon, state) = shown(host, &yard_state(yard, working(&key)), clock);
            let projects = plural(yard.projects.len(), "project");
            Yard {
                key: yard.key(),
                icon,
                name: yard.name.clone(),
                text: format!("{state} · {} · {projects}", kind(yard)),
                problems: problem_count(yard),
            }
        };
        let version = host.snapshot.as_ref().filter(|_| failure(host).is_none());
        Group {
            connection: host.connection.clone(),
            label: model.listed_label(host),
            icon: state.icon(),
            state: said(host, clock),
            version: version.map_or(String::new(), |read| {
                format!("Subyard {}", read.engine_version)
            }),
            note: note(host).filter(|_| filter == Filter::All),
            yards: listed.map(yard).collect(),
        }
    });
    let facts = [
        plural(model.hosts.len(), "host"),
        plural(count(Filter::All), "yard"),
        format!("{} running", count(Filter::Running)),
        format!("{} stopped", count(Filter::Stopped)),
    ];
    Page {
        summary: facts.join(" · "),
        counts: if large {
            Filter::ALL.map(|filter| (filter, count(filter))).into()
        } else {
            vec![]
        },
        groups: groups
            .filter(|group| filter == Filter::All || !group.yards.is_empty())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const AT: fn(&str) -> String = |time| format!("at {time}");
    use crate::model::tests::fleet;
    use veranda_lib::connections::ConnectionSummary;
    use veranda_lib::local_fleet::NativeError;

    fn model(yards: usize) -> Model {
        let mut model = Model::new(vec![ConnectionSummary {
            id: "s".into(),
            host_id: "host".into(),
            destination: "lab.example".into(),
            name: None,
            auth_label: String::new(),
        }]);
        let mut read = fleet(None);
        let first = read.owner.yards.remove(0);
        for index in 0..yards {
            let mut yard = first.clone();
            yard.name = format!("yard-{index}");
            yard.id = None;
            yard.state = if index == 0 { "Stopped" } else { "Running" }.into();
            read.owner.yards.push(yard);
        }
        model.update(&None, Ok(read));
        model.initialize(None);
        model
    }

    #[test]
    fn every_host_says_where_it_stands_and_a_changed_key_shows_no_yards() {
        let mut model = model(2);
        let nothing = |_: &NavKey| None;
        let shown = page(&model, Filter::Stopped, &nothing, &AT);
        assert_eq!(shown.summary, "2 hosts · 2 yards · 1 running · 1 stopped");
        assert!(shown.counts.is_empty());
        assert_eq!(shown.groups[0].yards.len(), 2, "two yards need no filter");
        assert!(shown.groups[0].yards[0].text.starts_with("Stopped · "));
        assert_eq!(shown.groups[1].note.as_ref().unwrap().1, "Not read yet");

        let server = Some("s".to_owned());
        model.update(&server, Ok(fleet(server.clone())));
        let shown = page(&model, Filter::All, &nothing, &AT);
        assert_eq!(
            (shown.groups[1].yards.len(), &shown.groups[1].note),
            (1, &None)
        );
        model.update(&server, Err(NativeError::new("ssh_timeout", "raw text")));
        let shown = page(&model, Filter::All, &nothing, &AT);
        assert!(shown.groups[1].yards[0].text.starts_with("Last seen "));
        assert_eq!(shown.summary, "2 hosts · 3 yards · 1 running · 1 stopped");
        assert!(shown.groups[1].version.is_empty());
        model.update(
            &server,
            Err(NativeError::new("ssh_host_key_changed", "raw text")),
        );
        let shown = page(&model, Filter::All, &nothing, &AT);
        assert!(shown.groups[1].yards.is_empty());
        assert!(shown.groups[1].note.as_ref().unwrap().2.contains("hidden"));
        assert!(!format!("{shown:?}").contains("raw text"));
    }

    #[test]
    fn many_yards_can_be_filtered_and_hosts_without_a_match_leave() {
        let model = model(FILTER_ABOVE + 1);
        let shown = page(&model, Filter::Stopped, &|_| None, &AT);
        assert_eq!(shown.groups.len(), 1);
        assert_eq!(shown.groups[0].yards.len(), 1);
        assert_eq!(shown.counts[1], (Filter::Running, FILTER_ABOVE));
        assert_eq!(page(&model, Filter::All, &|_| None, &AT).groups.len(), 2);
    }
}
