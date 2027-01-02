//! The search over hosts, yards, their sections and the settings of the open object. A result
//! opens a place and starts nothing.
use crate::model::Model;
use crate::navigator::NavKey;
use crate::sections::Section;
use crate::settings::{belongs, words_of};
use crate::status::{failure, hides_yards, said, shown, yard_state, Clock};
use crate::wording::{self, names, on};
use veranda_lib::client::Setting;

/// More of one kind are not listed: another letter finds them sooner.
const MOST: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Object(NavKey),
    Section(NavKey, Section),
    /// A setting of the open object.
    Setting(String),
    Connect,
    All,
    /// The settings that several hosts share.
    Shared,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub group: String,
    pub icon: &'static str,
    pub title: String,
    pub detail: String,
    /// What finds it although it is not shown.
    pub also: String,
    pub place: Place,
}

/// `settings` are those of the open object, if they are known; `open` are its sections.
pub fn results(
    model: &Model,
    open: &[Section],
    settings: &[Setting],
    query: &str,
    clock: Clock,
    advanced: bool,
) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    let selected: NavKey = (
        model.selection.connection_id.clone(),
        model.selection.yard_key(),
    );
    let mut hosts = vec![];
    let mut yards = vec![];
    let mut sections = vec![];
    for host in &model.hosts {
        let key: NavKey = (host.connection.clone(), None);
        let label = model.listed_label(host);
        let address = host.address.clone().unwrap_or_default();
        hosts.push(Hit {
            group: "Hosts".into(),
            icon: match host.connection {
                None => "veranda-computer-symbolic",
                Some(_) => "veranda-server-symbolic",
            },
            title: label.clone(),
            detail: said(host, clock),
            also: address.clone(),
            place: Place::Object(key.clone()),
        });
        let Some(read) = host.snapshot.as_ref().filter(|_| !hides_yards(host)) else {
            continue;
        };
        for yard in &read.owner.yards {
            let state = shown(host, &yard_state(yard, None), clock).1;
            yards.push(Hit {
                group: "Yards".into(),
                icon: "veranda-yard-symbolic",
                title: yard.name.clone(),
                detail: format!("{state} · {label}"),
                also: address.clone(),
                place: Place::Object((host.connection.clone(), Some(yard.key()))),
            });
        }
        if failure(host).is_some() {
            continue;
        }
        let network = crate::network::shown(read.owner.yards.len(), None);
        let of_host = match key == selected {
            true => open,
            false => Section::of(false, network),
        };
        let mut offer = |key: &NavKey, name: String, listed: &[Section]| {
            sections.extend(listed[1..].iter().map(|section| Hit {
                group: "Sections".into(),
                icon: section.icon(key.1.is_some()),
                title: section.title().into(),
                detail: name.clone(),
                also: String::new(),
                place: Place::Section(key.clone(), *section),
            }));
        };
        offer(&key, label.clone(), of_host);
        if let Some(yard) = model.yard().filter(|_| host.connection == selected.0) {
            offer(&selected, format!("{} {}", yard.name, on(&label)), open);
        }
    }
    let host = model.host().label();
    let object = match model.yard() {
        Some(yard) => format!("Settings of {} {}", yard.name, on(host)),
        None => format!("Settings of {host}"),
    };
    let level = if model.yard().is_some() {
        "yard"
    } else {
        "host"
    };
    let settings = settings.iter().filter(|setting| belongs(setting, level));
    let settings = settings.map(|setting| Hit {
        group: object.clone(),
        icon: Section::Settings.icon(true),
        title: wording::setting(setting),
        detail: match advanced {
            true => setting.name().into(),
            false => String::new(),
        },
        also: words_of(setting),
        place: Place::Setting(setting.name().into()),
    });
    let shared = (names::SHARED, "veranda-repository-symbolic", Place::Shared);
    let go = [
        (names::CONNECT, "veranda-add-symbolic", Place::Connect),
        (names::ALL, "veranda-hosts-symbolic", Place::All),
    ];
    let go = go.into_iter();
    let go = go.chain(crate::shared::offered(model).then_some(shared));
    let go = go.map(|(title, icon, place)| Hit {
        group: "Go to".into(),
        icon,
        title: title.into(),
        detail: String::new(),
        also: String::new(),
        place,
    });
    if query.is_empty() {
        return hosts.into_iter().chain(go).collect();
    }
    let kinds = [hosts, yards, sections, settings.collect(), go.collect()];
    let mut found = vec![];
    for kind in kinds {
        let mut kind: Vec<_> = kind
            .into_iter()
            .filter_map(|hit| Some((rank(&hit, &query)?, hit)))
            .collect();
        kind.sort_by_key(|(rank, _)| *rank);
        found.extend(kind.into_iter().take(MOST).map(|(_, hit)| hit));
    }
    found
}

/// The title counts more than the rest, and its start most.
fn rank(hit: &Hit, query: &str) -> Option<u8> {
    let title = hit.title.to_lowercase();
    if title.starts_with(query) {
        Some(0)
    } else if title.contains(query) {
        Some(1)
    } else {
        let all = format!("{title} {} {}", hit.detail, hit.also).to_lowercase();
        query
            .split_whitespace()
            .all(|word| all.contains(word))
            .then_some(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const AT: fn(&str) -> String = |time| format!("at {time}");
    use crate::model::tests::fleet;
    use veranda_lib::local_fleet::NativeError;

    fn model() -> Model {
        let mut model = Model::new(vec![]);
        let mut read = fleet(None);
        let mut lab = read.owner.yards[0].clone();
        lab.name = "lab".into();
        lab.id = None;
        read.owner.yards.push(lab);
        model.update(&None, Ok(read));
        model.initialize(None);
        model
    }
    fn settings() -> Vec<Setting> {
        let fixture = include_str!("../../contract/yard-rpc/v1/fixtures/settings-list.json");
        let fixture: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let mut setting = fixture["result"]["settings"][0].clone();
        setting["name"] = "SSH_PORT".into();
        setting["summary"] = "Port for connecting to the yard".into();
        serde_json::from_value(serde_json::json!([setting])).unwrap()
    }
    fn titles(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|hit| &*hit.title).collect()
    }

    #[test]
    fn it_finds_places_by_their_words_and_settings_by_both_names() {
        let model = model();
        let open = Section::of(true, false);
        let find = |query: &str| results(&model, open, &settings(), query, &AT, false);
        assert_eq!(
            titles(&find("")),
            ["This computer", "Connect a server", "Hosts and yards"]
        );
        for query in ["ssh_po", "CONNECTING to", "port", "ssh port"] {
            let place = &find(query)[0].place;
            assert_eq!(place, &Place::Setting("SSH_PORT".into()), "{query}");
        }
        // The name is shown only among the advanced details.
        for advanced in [false, true] {
            let hits = results(&model, open, &settings(), "ssh_po", &AT, advanced);
            let shown = if advanced { "SSH_PORT" } else { "" };
            assert_eq!(hits[0].detail, shown);
        }
        let found = find("lab");
        assert_eq!(found[0].group, "Yards");
        assert!(found[0].detail.ends_with("This computer"));
        // The sections of every host and of the open yard.
        let found = find("settings default");
        let places: Vec<_> = found.iter().map(|hit| &hit.detail).collect();
        assert_eq!(places, ["default on this computer"]);
        assert!(find("nothing like it").is_empty());
    }

    #[test]
    fn what_a_changed_key_hides_is_not_found() {
        let mut model = model();
        model.update(&None, Err(NativeError::new("ssh_host_key_changed", "")));
        let open = Section::of(true, false);
        assert!(results(&model, open, &[], "lab", &AT, false).is_empty());
        assert!(results(&model, open, &[], "repository", &AT, false).is_empty());
    }
}
