//! The rows of the navigator: each host, then its yards.
use crate::checks::problem_count;
use crate::model::Model;
use crate::status::{failure, hides_yards, host_state, said, shown, yard_state, Clock, Icon};
use crate::wording::{plural, yard_name};
use std::collections::HashSet;
use veranda_lib::local_fleet::YardKey;

/// The connection and, for a yard, its key.
pub type NavKey = (Option<String>, Option<YardKey>);

/// More yards than this need a filter.
pub const FILTER_ABOVE: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavRow {
    pub key: NavKey,
    pub label: String,
    pub address: Option<String>,
    /// The accessible name, unique among all rows.
    pub name: String,
    /// The accessible description and the tooltip: what the icons say.
    pub state: String,
    pub icon: Icon,
    /// For a yard with problems. While the host is read again, they are being checked.
    pub problems: Option<Icon>,
    /// For a host with yards: whether they are shown.
    pub open: Option<bool>,
}

/// Hosts whose yards are folded away.
pub type Folded = HashSet<Option<String>>;

/// What an operation of Veranda does to a yard now.
pub type Working<'a> = &'a dyn Fn(&NavKey) -> Option<&'static str>;

pub fn yards(model: &Model) -> usize {
    let snapshots = model.hosts.iter().filter_map(|host| host.snapshot.as_ref());
    snapshots.map(|snapshot| snapshot.owner.yards.len()).sum()
}

/// A filter hides yards only, and it looks into folded hosts too. The selected yard stays, so
/// that the page never belongs to a row that is not there.
pub fn rows(
    model: &Model,
    folded: &Folded,
    filter: &str,
    working: Working,
    clock: Clock,
) -> Vec<NavRow> {
    let filter = filter.trim().to_lowercase();
    let selected = (
        model.selection.connection_id.clone(),
        model.selection.yard_key(),
    );
    let mut rows = vec![];
    for host in &model.hosts {
        let state = host_state(host);
        let yards = match &host.snapshot {
            Some(snapshot) if !hides_yards(host) => &snapshot.owner.yards[..],
            _ => &[],
        };
        let open = !folded.contains(&host.connection);
        let label = model.listed_label(host);
        rows.push(NavRow {
            key: (host.connection.clone(), None),
            label: host.label().to_owned(),
            address: model.listed_address(host).map(str::to_owned),
            name: label.clone(),
            state: said(host, clock),
            icon: state.icon(),
            problems: None,
            open: (!yards.is_empty()).then_some(open || !filter.is_empty()),
        });
        for yard in yards {
            let key = (host.connection.clone(), Some(yard.key()));
            let listed = if filter.is_empty() {
                open
            } else {
                yard.name.to_lowercase().contains(&filter)
            };
            if !listed && key != selected {
                continue;
            }
            let (icon, mut text) = shown(host, &yard_state(yard, working(&key)), clock);
            let problems = problem_count(yard);
            if problems > 0 {
                text = format!("{text}, {}", plural(problems, "problem"));
            }
            // Only a page that is read again concludes nothing; a host that does not answer has
            // what was last seen.
            let checking = problems > 0 && !host.fresh && failure(host).is_none();
            if checking {
                text += ", being checked";
            }
            let mark = if checking {
                Icon::Busy
            } else {
                Icon::Attention
            };
            rows.push(NavRow {
                name: yard_name(&label, &yard.name),
                label: yard.name.clone(),
                address: None,
                key,
                state: text,
                icon,
                problems: (problems > 0).then_some(mark),
                open: None,
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    const AT: fn(&str) -> String = |time| format!("at {time}");
    use crate::model::tests::fleet;
    use veranda_lib::local_fleet::NativeError;

    fn model(yards: &[(&str, &str)]) -> Model {
        let mut model = Model::new(vec![]);
        let mut read = fleet(None);
        let template = read.owner.yards.remove(0);
        for (name, state) in yards {
            let mut yard = template.clone();
            yard.name = (*name).into();
            yard.state = (*state).into();
            read.owner.yards.push(yard);
        }
        read.current_yard_name = yards[0].0.into();
        model.update(&None, Ok(read));
        model.initialize(None);
        model
    }
    fn names(rows: &[NavRow]) -> Vec<&str> {
        rows.iter().map(|row| &*row.label).collect()
    }

    #[test]
    fn a_row_says_its_state_and_no_two_rows_have_the_same_name() {
        let mut model = model(&[("web", "Running"), ("docs", "Stopped")]);
        let working = |_: &NavKey| None;
        let shown = rows(&model, &Folded::new(), "", &working, &AT);
        assert_eq!(names(&shown), ["This computer", "web", "docs"]);
        assert_eq!(shown[1].name, "This computer / web");
        assert_eq!(shown[0].state, "Connected");
        assert_eq!(shown[2].state, "Stopped");
        let snapshot = model.hosts[0].snapshot.as_mut().unwrap();
        snapshot.owner.yards[0].readiness = Some(
            serde_json::from_value(
                serde_json::json!({"freshness":"current","findings":1,"unknown":0,"securityFail":true}),
            )
            .unwrap(),
        );
        let stopping = |key: &NavKey| key.1.is_some().then_some("Stopping…");
        let shown = rows(&model, &Folded::new(), "", &stopping, &AT);
        assert_eq!(shown[1].state, "Stopping…, 2 problems");
        assert_eq!(shown[1].problems, Some(Icon::Attention));
        model.invalidate(&None, true);
        let shown = rows(&model, &Folded::new(), "", &working, &AT);
        assert_eq!(shown[1].state, "Running, 2 problems, being checked");
        assert_eq!(shown[1].problems, Some(Icon::Busy));

        model.update(&None, Err(NativeError::new("disconnected", "x")));
        let shown = rows(&model, &Folded::new(), "", &working, &AT);
        assert_eq!(shown[1].state, "Last seen running, 2 problems");
        assert_eq!(shown[1].icon, Icon::Unknown);
        model.update(&None, Err(NativeError::new("ssh_host_key_changed", "x")));
        let shown = rows(&model, &Folded::new(), "", &working, &AT);
        assert_eq!(names(&shown), ["This computer"]);
    }

    #[test]
    fn folding_and_the_filter_keep_the_selected_yard() {
        let mut model = model(&[("web", "Running"), ("docs", "Stopped"), ("lab", "Stopped")]);
        let working = |_: &NavKey| None;
        let folded = Folded::from([None]);
        let shown = rows(&model, &folded, "", &working, &AT);
        assert_eq!(names(&shown), ["This computer", "web"]);
        assert_eq!(shown[0].open, Some(false));
        let shown = rows(&model, &folded, " DOC", &working, &AT);
        assert_eq!(names(&shown), ["This computer", "web", "docs"]);
        model.select(None, None);
        assert_eq!(
            names(&rows(&model, &folded, "", &working, &AT)),
            ["This computer"]
        );
        let shown = rows(&model, &Folded::new(), "lab", &working, &AT);
        assert_eq!(names(&shown), ["This computer", "lab"]);
        assert_eq!(yards(&model), 3);
    }
}
