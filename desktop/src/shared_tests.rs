use super::page::*;
use super::*;
use crate::model::tests::fleet;
use crate::status::Icon;
use veranda_lib::connections::ConnectionSummary;
use veranda_lib::functions::Subyard;
use veranda_lib::protocol::SettingApplication;
use veranda_lib::shared::plan::{save_for_all, take_shared, Action};
use veranda_lib::shared::state::*;
use veranda_lib::vocabulary::Capability;

const NAME: &str = "CODING_TOOL_GIT_APPROVAL";
const NOW: Moment = Moment {
    taken: false,
    advanced: false,
};
const AT: fn(&str) -> String = |time| format!("at {time}");

fn key(name: &str) -> HostKey {
    HostKey((name != "local").then(|| name.into()))
}
/// This computer and these servers, each read.
fn model(servers: &[&str]) -> Model {
    let connection = |name: &&str| ConnectionSummary {
        id: (*name).into(),
        host_id: (*name).into(),
        destination: format!("{name}.example"),
        name: None,
        auth_label: String::new(),
    };
    let mut model = Model::new(servers.iter().map(connection).collect());
    model.update(&None, Ok(fleet(None)));
    for server in servers {
        let server = Some((*server).to_owned());
        model.update(&server, Ok(fleet(server.clone())));
    }
    model.initialize(None);
    model
}
fn read(layers: &[(Place, &str)]) -> HostRead {
    let layers: Vec<_> = layers
        .iter()
        .map(|(place, value)| Layer {
            place: *place,
            value: SettingValue::Text((*value).into()),
        })
        .collect();
    let reading = Reading {
        title: "Ask before Git".into(),
        file: false,
        adds_up: false,
        yes_no: false,
        shareable: true,
        editable: true,
        own: true,
        application: SettingApplication::NextCommand,
        value: layers.last().map(|layer| layer.value.clone()),
        layers,
    };
    let known = Capability::ALL.iter().map(|has| has.as_str().to_owned());
    HostRead {
        host_id: "x".into(),
        subyard: Subyard::new("0.46.0", 7, known.collect()),
        yards: vec![YardRead {
            name: "default".into(),
            running: Running::Yes,
            settings: Ok([(NAME.to_owned(), reading)].into()),
        }],
        link: Ok(Link::Connected(Copy {
            address: "git@git.example:team/settings.git".into(),
            behind: 0,
            unsent: false,
            stuck: None,
        })),
        kept: false,
        server: Server::Answered(News {
            complete: true,
            ..News::default()
        }),
        applied: AppliedRead::NotAsked,
    }
}
fn follows() -> HostRead {
    read(&[(Place::Default, "off"), (Place::Shared, "x")])
}
fn copy(read: &mut HostRead) -> &mut Copy {
    match &mut read.link {
        Ok(Link::Connected(copy)) => copy,
        _ => panic!(),
    }
}
/// The page is open, and every host has given this answer.
fn page(model: &Model, reads: &[HostRead]) -> SharedHosts {
    let mut shared = SharedHosts::default();
    shared.follow(model, false);
    shared.open();
    let questions = shared.follow(model, true);
    assert_eq!(questions.len(), reads.len());
    for (question, read) in questions.iter().zip(reads) {
        shared.answered(&question.host, question.number, Ok(read.clone()));
    }
    shared
}
fn one(shared: &SharedHosts) -> One {
    shared.one(NAME, NOW, &AT)
}
fn button<'a>(one: &'a One, host: &str, label: &str) -> Option<&'a Button> {
    let host = one.hosts.iter().find(|row| row.key == key(host))?;
    host.buttons.iter().find(|button| button.label == label)
}

#[test]
fn the_page_needs_two_hosts_and_reads_them_only_while_it_is_open() {
    assert!(!offered(&model(&[])));
    let mut two = model(&["a"]);
    assert!(offered(&two));
    // A computer without Subyard is no host.
    two.update(&None, Err(NativeError::new("yard_not_found", "")));
    assert!(!offered(&two));

    let two = model(&["a"]);
    let mut shared = SharedHosts::default();
    assert!(shared.follow(&two, false).is_empty());
    shared.open();
    let asked = shared.follow(&two, true);
    assert_eq!(asked.len(), 2);
    assert!(asked
        .iter()
        .all(|question| question.ask.server && question.ask.applied));
    assert!(shared.follow(&two, true).is_empty(), "each is asked once");
    // Another host while the page is open is read by itself.
    let three = model(&["a", "b"]);
    let asked = shared.follow(&three, true);
    assert_eq!(
        asked.iter().map(|it| &it.host).collect::<Vec<_>>(),
        [&key("b")]
    );
}

#[test]
fn a_host_that_is_lost_is_unknown_and_read_again_when_it_comes_back() {
    let mut model = model(&["a"]);
    let mut shared = page(&model, &[follows(), follows()]);
    let server = Some("a".to_owned());
    model.update(&server, Err(NativeError::new("ssh_timeout", "raw text")));
    assert!(shared.follow(&model, true).is_empty());
    let shown = one(&shared);
    let row = shown.hosts.iter().find(|row| row.key == key("a")).unwrap();
    assert_eq!((row.icon, row.old, &*row.value), (Icon::Unknown, true, "x"));
    assert!(
        row.lines[0].starts_with("Can’t reach a.example."),
        "{:?}",
        row.lines
    );
    assert!(row.buttons.is_empty());
    assert!(!format!("{shown:?}").contains("raw text"));
    let before = shared.changes();
    shared.follow(&model, true);
    assert_eq!(shared.changes(), before, "the same failure is no news");

    model.update(&server, Ok(fleet(server.clone())));
    let asked = shared.follow(&model, true);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].host, key("a"));
    // Another machine may answer now: nothing of the old one is shown.
    shared.answered(&asked[0].host, asked[0].number, Ok(follows()));
    model.update(&server, Err(NativeError::new("ssh_host_key_changed", "")));
    shared.follow(&model, true);
    let shown = one(&shared);
    let row = shown.hosts.iter().find(|row| row.key == key("a")).unwrap();
    assert_eq!((&*row.value, row.yards.len()), ("–", 0));
}

#[test]
fn the_table_counts_what_needs_attention_and_filters_by_it() {
    let model = model(&["a"]);
    let own = read(&[
        (Place::Default, "off"),
        (Place::Shared, "x"),
        (Place::SavedForHost, "y"),
    ]);
    let shared = page(&model, &[follows(), own]);
    let table = shared.table(Filter::All);
    assert_eq!(table.hosts, ["This computer", "a.example"]);
    assert_eq!(table.counts, [1, 1, 1]);
    assert_eq!(table.rows[0].icon, Icon::Attention);
    let cells = &table.rows[0].cells;
    let said: Vec<_> = cells
        .iter()
        .map(|cell| (&*cell.value, &*cell.state))
        .collect();
    assert_eq!(said, [("x", "Shared"), ("y", "Own value")]);
    assert_eq!(shared.table(Filter::Attention).rows.len(), 1);

    let shared = page(&model, &[follows(), follows()]);
    let table = shared.table(Filter::Attention);
    assert_eq!((table.counts, table.rows.len()), ([1, 0, 1], 0));
    assert!(table.empty.is_some());
    // What is not known needs a look too.
    let mut unread = follows();
    unread.yards[0].settings = Err("why".into());
    let table = page(&model, &[follows(), unread]).table(Filter::Attention);
    assert_eq!((table.counts[1], table.rows.len()), (1, 1));
    // Values that nobody shares need attention only where they differ.
    let differs = [
        read(&[(Place::Default, "off")]),
        read(&[(Place::SavedForHost, "y")]),
    ];
    assert_eq!(page(&model, &differs).table(Filter::All).counts, [1, 1, 0]);
    let same = [
        read(&[(Place::Default, "off")]),
        read(&[(Place::Default, "off")]),
    ];
    let shared = page(&model, &same);
    assert_eq!(shared.table(Filter::All).rows[0].icon, Icon::Stopped);
    assert_eq!(
        one(&shared).shared,
        "Not shared: each host uses its own value"
    );
}

#[test]
fn a_host_that_is_not_connected_stands_apart_and_offers_to_connect() {
    let model = model(&["a"]);
    let mut apart = read(&[(Place::SavedForHost, "y")]);
    apart.link = Ok(Link::NotConnected);
    let shared = page(&model, &[follows(), apart.clone()]);
    let table = shared.table(Filter::All);
    assert_eq!(table.hosts, ["This computer"]);
    assert_eq!(
        table.apart.as_deref(),
        Some("a.example is not connected to the shared settings")
    );
    let shown = one(&shared);
    assert_eq!((shown.hosts.len(), shown.apart.len()), (1, 1));
    assert_eq!(shown.apart[0].text, "y · Keeps its settings on itself.");
    let hosts = shared.hosts_page();
    assert_eq!(hosts.rows[0].icon, Icon::Ok);
    assert!(hosts.rows[0].opens && !hosts.rows[1].opens);
    let connect = hosts.rows[1].connect.as_ref().unwrap();
    assert_eq!(connect.press, Press::Connect(key("a")));
    assert_eq!(hosts.facts[0].1, "git@git.example:team/settings.git");
    // Nobody is connected: the page says what it is for.
    let shared = page(&model, &[apart.clone(), apart]);
    assert!(shared.table(Filter::All).first);
}

#[test]
fn a_press_counts_only_as_long_as_the_page_offers_it() {
    let model = model(&["a"]);
    let own = read(&[
        (Place::Default, "off"),
        (Place::Shared, "x"),
        (Place::SavedForHost, "y"),
    ]);
    let mut shared = page(&model, &[follows(), own.clone()]);
    let shown = one(&shared);
    assert_eq!(
        shown.hosts[0].key,
        key("a"),
        "it needs attention, so it comes first"
    );
    let use_shared = button(&shown, "a", "Use shared value…").unwrap().clone();
    assert!(use_shared.suggested && use_shared.open);
    let view = View::One(NAME.into());
    assert!(shared.offers(&view, NOW, &use_shared.press));
    assert!(!shared.offers(&View::Settings, NOW, &use_shared.press));
    let taken = Moment { taken: true, ..NOW };
    assert!(!shared.offers(&view, taken, &use_shared.press));

    // While it runs and until the host was read again nothing is offered.
    let (host, request) = match &use_shared.press {
        Press::Ask { host, request, .. } => (host.clone(), request.clone()),
        other => panic!("{other:?}"),
    };
    shared.changing(&host);
    assert!(!shared.offers(&view, NOW, &use_shared.press));
    assert!(
        shared.follow(&model, true).is_empty(),
        "nobody asks in the middle"
    );
    let asked = shared.ended(&model, &host, &request, End::Done, true);
    assert_eq!(asked.len(), 1, "only this host has changed");
    shared.answered(&asked[0].host, asked[0].number, Ok(follows()));
    let shown = one(&shared);
    assert!(shown
        .hosts
        .iter()
        .all(|row| row.buttons.iter().all(|button| !button.suggested)));
}

#[test]
fn after_a_save_for_all_every_host_is_read_again() {
    let model = model(&["a"]);
    let mut shared = page(&model, &[follows(), follows()]);
    let request = save_for_all(NAME, Some("z"));
    shared.changing(&key("local"));
    let asked = shared.ended(&model, &key("local"), &request, End::NotDone, true);
    assert_eq!(asked.len(), 2);
    // What the host has not sent is of interest only there, and only after a failure.
    let unsent = |asked: &[Question]| asked.iter().map(|it| it.ask.unsent).collect::<Vec<_>>();
    assert_eq!(unsent(&asked), [true, false]);
    // The page shows such a host, so it asks again. A dialog does not.
    for host in &asked {
        shared.answered(&host.host, host.number, Ok(follows()));
    }
    let asked = shared.ended(&model, &key("local"), &request, End::NotDone, false);
    assert_eq!(
        unsent(&asked),
        [true, false],
        "once, whichever page is open"
    );
    let mut waits = follows();
    copy(&mut waits).unsent = true;
    shared.answered(&asked[0].host, asked[0].number, Ok(waits.clone()));
    shared.changing(&key("local"));
    waits.server = Server::NotAsked;
    let asked = shared.draft(&model, &key("local"), NAME);
    assert!(asked.is_empty(), "nobody asks in the middle");
    let asked = shared.ended(&model, &key("local"), &take_shared(), End::Done, false);
    assert!(asked.is_empty());
    let asked = shared.follow(&model, false);
    assert_eq!(asked.len(), 1);
    let look = shared.answered(&asked[0].host, asked[0].number, Ok(waits));
    assert!(matches!(look, Then::Look(look) if look.ask.server && !look.ask.unsent));
    let removal = save_for_all(NAME, None);
    let asked = shared.ended(&model, &key("local"), &removal, End::NotDone, false);
    assert_eq!(unsent(&asked), [false, false]);
    shared.want(&key("local"));
    assert_eq!(unsent(&shared.follow(&model, true)), [true]);
    // The other hosts are read whichever page is open. A late answer of before does not count.
    let late = asked[1].clone();
    let asked = shared.ended(&model, &key("local"), &request, End::Done, false);
    assert_eq!(unsent(&asked), [false, false]);
    assert!(asked.iter().all(|question| question.ask.server));
    shared.answered(&late.host, late.number, Ok(follows()));
    assert!(shared.read(&key("a")).is_none());
    shared.answered(&asked[1].host, asked[1].number, Ok(follows()));
    assert!(shared.read(&key("a")).is_some());
    let asked = shared.ended(&model, &key("local"), &request, End::NotStarted, false);
    assert_eq!(unsent(&asked), [false, false], "the host never got it");
    // What changes nothing on the server concerns only its own host, on the open page.
    let asked = shared.ended(&model, &key("local"), &take_shared(), End::Done, false);
    assert!(asked.is_empty());
    shared.open();
    assert_eq!(
        shared.follow(&model, true).len(),
        2,
        "the next visit reads all"
    );
}

/// A read of the values does not replace the look that a change on the server needs.
#[test]
fn a_newer_question_asks_for_all_that_the_last_one_did() {
    let mut model = model(&["a"]);
    let (here, there) = (key("local"), key("a"));
    let mut shared = page(&model, &[follows(), follows()]);
    let request = save_for_all(NAME, Some("z"));
    let late = shared.ended(&model, &here, &request, End::NotDone, false);
    let newer = [&here, &there].map(|key| shared.ask_with(key, VALUES, Host::ask_values));
    let asked = newer.map(Option::unwrap);
    let needs = |ask: AlsoAsk| (ask.server, ask.applied, ask.unsent);
    let both: Vec<_> = asked.iter().map(|it| (&it.host, needs(it.ask))).collect();
    let (full, look) = ((true, true, true), (true, true, false));
    assert_eq!(both, [(&here, full), (&there, look)]);
    shared.answered(&there, late[1].number, Ok(follows()));
    assert!(shared.read(&there).is_none(), "only the newer one counts");
    // A host that could not answer still owes it, and is asked when it is back.
    shared.answered(&there, asked[1].number, Err("Away.".into()));
    let lost = Err(NativeError::new("ssh_timeout", ""));
    model.update(&Some("a".into()), lost);
    assert!(shared.follow(&model, false).is_empty());
    model.update(&Some("a".into()), Ok(fleet(Some("a".into()))));
    let back = shared.follow(&model, false);
    assert_eq!((&back[0].host, needs(back[0].ask)), (&there, look));
    assert!(shared.follow(&model, false).is_empty());
    // An answer ends that.
    shared.answered(&here, asked[0].number, Ok(follows()));
    shared.answered(&there, back[0].number, Ok(follows()));
    let asked = shared.draft(&model, &here, NAME);
    assert_eq!((asked.len(), needs(asked[0].ask)), (1, needs(VALUES)));
}

/// Without an answer of the server the shared value is that of an earlier look.
#[test]
fn the_shared_value_says_how_old_it_is() {
    let model = model(&["a"]);
    let silent = |mut read: HostRead| {
        read.server = Server::Failed(Cause::Network);
        read
    };
    let said = |first: HostRead, second: HostRead| one(&page(&model, &[first, second])).shared;
    assert_eq!(said(silent(follows()), follows()), "Shared value: x");
    let old = said(silent(follows()), silent(follows()));
    assert_eq!(old, "Shared value as of the last look: x");
    let none = silent(read(&[(Place::Default, "off")]));
    assert!(said(none.clone(), none).starts_with("Not shared as of the last look"));
}

/// The previous Subyard cannot look at the Git server. After a receive it has everything, and what happens
/// on the host itself does not change that. A user who refreshes the page asks for now.
#[test]
fn a_host_that_received_goes_on_until_somebody_asks_anew() {
    let model = model(&["b"]);
    let mut blind = read(&[
        (Place::Default, "off"),
        (Place::Shared, "x"),
        (Place::SavedForHost, "y"),
    ]);
    blind.server = Server::Unavailable("Needs a newer Subyard.".into());
    let mut shared = page(&model, &[follows(), blind.clone()]);
    let label = Action::Remove(Place::SavedForHost, None).label().unwrap();
    let goes_on = |shared: &SharedHosts| button(&one(shared), "b", label).is_some();
    assert!(!goes_on(&shared));
    let host = key("b");
    let request = Action::Receive.request(NAME).unwrap();
    let mut asked = shared.ended(&model, &host, &request, End::Done, true);
    for anew in [false, false, true] {
        for question in asked {
            shared.answered(&question.host, question.number, Ok(blind.clone()));
        }
        assert!(goes_on(&shared));
        shared.stirred(&host);
        if anew {
            shared.open();
        }
        asked = shared.follow(&model, true);
        assert_eq!(asked.len(), if anew { 2 } else { 1 });
    }
    for question in asked {
        shared.answered(&question.host, question.number, Ok(blind.clone()));
    }
    assert!(!goes_on(&shared));
}

#[test]
fn a_host_that_is_stuck_offers_the_shared_version_through_its_refusal() {
    let model = model(&["a"]);
    let mut stuck = read(&[(Place::Default, "off"), (Place::Shared, "own")]);
    copy(&mut stuck).stuck = Some(Stuck::Diverged);
    copy(&mut stuck).unsent = true;
    // What it saved is no value of the others, and it cannot be sent.
    let alone = page(&model, &[stuck.clone(), stuck.clone()]);
    assert_eq!(one(&alone).shared, "The shared value is not known");
    let shared = page(&model, &[stuck, follows()]);
    assert_eq!(one(&shared).shared, "Shared value: x");
    let shown = one(&shared);
    let row = shown.hosts.iter().find(|row| row.key == key("local"));
    let said = row.unwrap().lines.join(" ");
    assert!(said.contains("is not on the Git server") && !said.contains("Save it"));
    let mut stuck = follows();
    copy(&mut stuck).stuck = Some(Stuck::Diverged);
    let shared = page(&model, &[follows(), stuck]);
    let shown = one(&shared);
    let take = button(&shown, "a", Action::TakeShared.label().unwrap()).unwrap();
    assert_eq!(
        take.press,
        Press::Ask {
            host: key("a"),
            request: take_shared(),
            take: true
        }
    );
    let line = &shared.hosts_page().rows[1];
    assert_eq!(line.icon, Icon::Error);
}

#[test]
fn what_waits_is_told_with_its_time_and_the_host_that_it_names() {
    let model = model(&["a"]);
    let mut behind = follows();
    copy(&mut behind).behind = 1;
    behind.server = Server::Answered(News {
        unsent: Default::default(),
        ahead: 0,
        behind: 1,
        complete: true,
        changes: vec![WaitingChange {
            time: "09:12".into(),
            host: Some("atlas".into()),
            shared: [(NAME.to_owned(), Some(SettingValue::Text("z".into())))].into(),
            own: BTreeSet::new(),
        }],
    });
    let shared = page(&model, &[follows(), behind]);
    let shown = one(&shared);
    assert_eq!(
        shown.shared, "Shared value: z",
        "the newest one that a host knows of"
    );
    let row = &shown.hosts[0];
    let line = "Waiting: the shared value became z (at 09:12, as it says on atlas).";
    assert!(row.lines.iter().any(|said| said == line), "{:?}", row.lines);
    let labels: Vec<_> = row.buttons.iter().map(|button| button.label).collect();
    assert_eq!(
        labels,
        [
            "Receive…",
            "Keep this host’s value…",
            "Change on this host…"
        ]
    );
}

#[test]
fn the_removal_says_what_each_host_has_afterwards() {
    let mut model = model(&["a", "b"]);
    let own = read(&[
        (Place::Default, "off"),
        (Place::Shared, "x"),
        (Place::SavedForHost, "y"),
    ]);
    let mut shared = page(&model, &[follows(), own, follows()]);
    let server = Some("b".to_owned());
    model.update(&server, Err(NativeError::new("ssh_timeout", "")));
    shared.follow(&model, true);
    let shown = one(&shared);
    let removal = shown.removal.unwrap();
    let after: Vec<_> = removal.after.iter().map(|(_, _, text)| &**text).collect();
    assert_eq!(
        after,
        [
            "off · default of Subyard",
            "y · saved on this host",
            "It is not known what it has now."
        ]
    );
    let view = View::One(NAME.into());
    assert!(shared.offers(&view, NOW, &Press::Removal));
    assert!(shared.offers(&view, NOW, &removal.press));
    // A server that it goes through is told with its address, a row only with its name.
    let named = ConnectionSummary {
        id: "a".into(),
        host_id: "a".into(),
        destination: "a.example".into(),
        name: Some("Workshop".into()),
        auth_label: String::new(),
    };
    model.renamed(named);
    model.update(&None, Err(NativeError::new("ssh_timeout", "")));
    shared.follow(&model, true);
    let removal = one(&shared).removal.unwrap();
    let through = "It is removed through Workshop (a.example). ";
    assert!(removal.text.starts_with(through), "{}", removal.text);
    assert_eq!(removal.after[1].1, "Workshop");
    // What was not read or adds up has no certain end.
    let certain = |change: &dyn Fn(&mut HostRead)| {
        let mut part = follows();
        change(&mut part);
        let shared = page(&self::model(&["a"]), &[part, follows()]);
        one(&shared).removal.unwrap().after[0].2.clone()
    };
    assert_eq!(certain(&|_| {}), "off · default of Subyard");
    let web = |read: &mut HostRead| {
        let mut web = read.yards[0].clone();
        web.name = "web".into();
        web.settings = Err("why".into());
        read.yards.push(web);
    };
    let text = "default: off · default of Subyard\nweb: not known";
    assert_eq!(certain(&web), text);
    let none = |read: &mut HostRead| {
        read.yards[0].settings = Err("why".into());
    };
    assert_eq!(certain(&none), "It is not known what it has now.");
    let adds = |read: &mut HostRead| {
        let settings = read.yards[0].settings.as_mut().unwrap();
        settings.get_mut(NAME).unwrap().adds_up = true;
    };
    assert!(certain(&adds).contains("not known what is left"));
    // A host that has something unsent cannot do it, so the next one does.
    let mut unsent = follows();
    copy(&mut unsent).unsent = true;
    let shared = page(&self::model(&["a"]), &[unsent.clone(), follows()]);
    match one(&shared).removal.unwrap().press {
        Press::Ask { host, .. } => assert_eq!(host, key("a")),
        other => panic!("{other:?}"),
    }
    assert!(one(&page(&self::model(&["a"]), &[unsent.clone(), unsent]))
        .removal
        .is_none());
    // Without a shared value there is nothing to remove.
    let off = read(&[(Place::Default, "off")]);
    let shared = page(&self::model(&["a"]), &[off.clone(), off]);
    assert!(one(&shared).removal.is_none());
}

#[test]
fn many_hosts_and_settings_stay_quick() {
    let servers: Vec<_> = (0..14).map(|index| format!("s{index}")).collect();
    let servers: Vec<_> = servers.iter().map(String::as_str).collect();
    let model = model(&servers);
    let mut many = follows();
    let settings = many.yards[0].settings.as_mut().unwrap();
    let first = settings[NAME].clone();
    settings.extend((0..120).map(|index| (format!("SETTING_{index}"), first.clone())));
    let shared = page(&model, &vec![many; 15]);
    let start = std::time::Instant::now();
    let table = shared.table(Filter::All);
    assert_eq!((table.rows.len(), table.hosts.len()), (121, 15));
    assert!(start.elapsed().as_millis() < 1000, "{:?}", start.elapsed());
    eprintln!("table of 121 settings on 15 hosts: {:?}", start.elapsed());
}

/// The dialog of a setting: `Setting` as the host sends it, and what the host has.
fn setting(value: &str) -> Setting {
    let fixture = include_str!("../../contract/yard-rpc/v1/fixtures/settings-list.json");
    let fixture: serde_json::Value = serde_json::from_str(fixture).unwrap();
    let mut setting = fixture["result"]["settings"][0].clone();
    let layer = |scope: &str, role: &str, value: &str, status: &str| {
        let mut layer = setting["provenance"][0].clone();
        layer["scope"] = scope.into();
        layer["role"] = role.into();
        layer["value"] = value.into();
        layer["status"] = status.into();
        layer
    };
    let layers = [
        layer("shared", "Git scalar settings", value, "effective"),
        layer("default", "built-in", "off", "overridden"),
    ];
    setting["name"] = NAME.into();
    setting["scopes"] = serde_json::json!(["shared", "host", "yard"]);
    setting["syncable"] = true.into();
    setting["value"] = value.into();
    setting["provenance"] = serde_json::json!(layers);
    serde_json::from_value(setting).unwrap()
}

#[test]
fn a_save_for_all_reads_the_host_once_more_and_stops_if_it_changed() {
    let model = model(&["a"]);
    let here = key("local");
    let mut shared = SharedHosts::default();
    shared.follow(&model, false);
    let shown = setting("x");
    assert_eq!(
        shared.for_all(&here, &shown),
        ForAll::No,
        "the dialog is not open"
    );
    let asked = shared.draft(&model, &here, NAME);
    assert_eq!(asked.len(), 2);
    assert!(
        asked.iter().all(|question| !question.ask.server),
        "only names and values"
    );
    assert_eq!(shared.for_all(&here, &shown), ForAll::Reading);
    assert!(shared.save(&here, "z").is_none(), "nothing is known yet");
    let first = shared.answered(&here, asked[0].number, Ok(follows()));
    assert_eq!(first, Then::Shown);
    match shared.for_all(&here, &shown) {
        ForAll::Open { text, value } => {
            assert_eq!(value.as_deref(), Some("x"));
            assert!(text == "Checking a.example…", "{text}");
        }
        other => panic!("{other:?}"),
    }
    shared.answered(&key("a"), asked[1].number, Ok(follows()));
    match shared.for_all(&here, &shown) {
        ForAll::Open { text, .. } => {
            assert!(text.starts_with("a.example takes the value"), "{text}")
        }
        other => panic!("{other:?}"),
    }
    // The dialog shows a value that the host does not have.
    assert!(matches!(
        shared.for_all(&here, &setting("old")),
        ForAll::Closed(_)
    ));

    let again = shared.save(&here, "z").unwrap();
    assert!(shared.saving());
    let then = shared.answered(&here, again.number, Ok(follows()));
    assert_eq!(
        then,
        Then::Save(here.clone(), save_for_all(NAME, Some("z")))
    );
    assert!(!shared.saving());

    let again = shared.save(&here, "z").unwrap();
    let moved = read(&[(Place::Default, "off"), (Place::Shared, "other")]);
    assert_eq!(
        shared.answered(&here, again.number, Ok(moved.clone())),
        Then::ReadAgain
    );
    assert!(shared.said().unwrap().contains("has changed on this host"));

    let again = shared.save(&here, "z").unwrap();
    let mut unread = moved.clone();
    unread.yards[0].settings = Err("why".into());
    let then = shared.answered(&here, again.number, Ok(unread));
    assert_eq!((then, shared.saving()), (Then::Nothing, false));
    assert!(shared.said().unwrap().contains("cannot tell"));

    let again = shared.save(&here, "z").unwrap();
    let failed = shared.answered(&here, again.number, Err("Can’t reach it.".into()));
    assert_eq!((failed, shared.saving()), (Then::Nothing, false));
    assert!(shared.said().is_some());
    assert_eq!(
        shared.for_all(&here, &shown),
        ForAll::Closed("Can’t reach it.".into())
    );
    shared.drop_draft();
    assert_eq!(shared.for_all(&here, &shown), ForAll::No);
}

/// What happens around a dialog of this computer, `H`. The other host is `B`.
#[derive(Clone, Copy, Debug)]
enum Step {
    Opens,
    /// The window draws once more.
    Draws,
    /// The window reads the host itself, and its read ends.
    Reads(&'static str),
    HasRead(&'static str),
    /// The connection is gone, and there again while the window still reads the host.
    Lost(&'static str),
    Returns(&'static str),
    Changing(&'static str),
    /// An operation ends that changes nothing on the server, while the page is closed or open.
    Ends(&'static str),
    EndsOnPage(&'static str),
    EndsForAll(&'static str),
    /// The setting gets another value there, and the window shows it.
    Moves,
    /// The page asks the host.
    Asks(&'static str),
    /// To the last question, or to the first one.
    Answers(&'static str),
    Fails(&'static str),
    AnswersFirst(&'static str),
}
const H: &str = "local";
const B: &str = "a";

struct Dialog {
    model: Model,
    shared: SharedHosts,
    asked: Vec<Question>,
    /// What the setting is now.
    value: &'static str,
}
impl Dialog {
    /// Returns how many questions were sent, with those of the next draw.
    fn step(&mut self, step: Step) -> usize {
        let before = self.asked.len();
        let mut asked = vec![];
        let mut answer = |name: &str, first: bool, read| {
            let mut questions = self.asked.iter().filter(|it| it.host == key(name));
            let question = if first {
                questions.next()
            } else {
                questions.next_back()
            };
            let question = question.unwrap();
            self.shared.answered(&question.host, question.number, read);
        };
        let connection = |name: &str| key(name).0;
        let now = || {
            Ok(read(&[
                (Place::Default, "off"),
                (Place::Shared, self.value),
            ]))
        };
        match step {
            Step::Opens => asked = self.shared.draft(&self.model, &key(H), NAME),
            Step::Draws => {}
            Step::Reads(name) | Step::Returns(name) => {
                let id = connection(name);
                if matches!(step, Step::Returns(_)) {
                    self.model.update(&id, Ok(fleet(id.clone())));
                }
                let mut hosts = self.model.hosts.iter_mut();
                hosts.find(|host| host.connection == id).unwrap().phase = Phase::Reading;
            }
            Step::HasRead(name) => {
                let id = connection(name);
                self.model.update(&id, Ok(fleet(id.clone())));
            }
            Step::Lost(name) => {
                let error = NativeError::new("ssh_timeout", "");
                self.model.update(&connection(name), Err(error));
            }
            Step::Changing(name) => self.shared.changing(&key(name)),
            Step::Ends(name) | Step::EndsOnPage(name) | Step::EndsForAll(name) => {
                let request = match step {
                    Step::EndsForAll(_) => save_for_all(NAME, Some("x")),
                    _ => take_shared(),
                };
                let page = matches!(step, Step::EndsOnPage(_));
                let (model, shared) = (&self.model, &mut self.shared);
                asked = shared.ended(model, &key(name), &request, End::Done, page);
            }
            Step::Asks(name) => asked.extend(self.shared.ask(&key(name), ALL)),
            Step::Moves => self.value = "y",
            Step::Answers(name) => answer(name, false, now()),
            Step::AnswersFirst(name) => answer(name, true, now()),
            Step::Fails(name) => answer(name, false, Err("Away.".into())),
        }
        self.asked.extend(asked);
        self.asked.extend(self.shared.follow(&self.model, false));
        self.asked.len() - before
    }
    fn shows(&self) -> &'static str {
        match self.shared.for_all(&key(H), &setting(self.value)) {
            ForAll::No => "no",
            ForAll::Reading => "reading",
            ForAll::Closed(_) => "closed",
            ForAll::Open { text, .. } if text.contains("Checking a.example") => "B checked",
            ForAll::Open { text, .. } if text.contains("Nothing is known") => "B unknown",
            ForAll::Open { .. } => "open",
        }
    }
}

/// Whatever a dialog finds, each host that it names is asked once it can be, and only as often as needed.
/// The steps before the dialog, then those from there on with the number of questions and what it shows.
#[test]
fn a_dialog_waits_for_no_host_that_nobody_asks() {
    use Step::*;
    type Case = (
        &'static str,
        &'static [Step],
        &'static [(Step, usize, &'static str)],
    );
    #[rustfmt::skip]
    let cases: [Case; 23] = [
        ("1 both read", &[], &[
            (Opens, 1, "reading"), (Answers(H), 0, "open"), (Draws, 0, "open"),
        ]),
        ("2 the window reads H", &[Reads(H)], &[
            (Opens, 0, "reading"), (HasRead(H), 1, "reading"), (Draws, 0, "reading"), (Answers(H), 0, "open"),
        ]),
        ("3 H unread after an operation", &[Changing(H), Ends(H)], &[
            (Opens, 1, "reading"), (Answers(H), 0, "open"),
        ]),
        ("3 the same while the window reads H", &[Changing(H), Ends(H), Reads(H)], &[
            (Opens, 0, "reading"), (HasRead(H), 1, "reading"), (Answers(H), 0, "open"),
        ]),
        ("4 a read of H failed", &[Asks(H), Fails(H)], &[
            (Opens, 1, "reading"), (Fails(H), 0, "closed"), (Draws, 0, "closed"),
        ]),
        ("4 the same while the window reads H", &[Asks(H), Fails(H), Reads(H)], &[
            (Opens, 0, "reading"), (HasRead(H), 1, "reading"), (Answers(H), 0, "open"),
        ]),
        ("5 H away", &[Lost(H)], &[
            (Opens, 0, "closed"), (Returns(H), 0, "reading"), (HasRead(H), 1, "reading"), (Answers(H), 0, "open"),
        ]),
        ("5 H lost after the answer, and back with another value", &[], &[
            (Opens, 1, "reading"), (Answers(H), 0, "open"), (Lost(H), 0, "closed"), (Moves, 0, "closed"),
            (Returns(H), 0, "closed"), (HasRead(H), 1, "closed"), (Draws, 0, "closed"), (Answers(H), 0, "open"),
            (Draws, 0, "open"), (Changing(H), 0, "open"), (Ends(H), 0, "open"),
        ]),
        ("5 H lost twice before it answers again", &[], &[
            (Opens, 1, "reading"), (Answers(H), 0, "open"), (Lost(H), 0, "closed"), (HasRead(H), 1, "open"),
            (Lost(H), 0, "closed"), (HasRead(H), 1, "open"), (Draws, 0, "open"), (Answers(H), 0, "open"),
            (Draws, 0, "open"),
        ]),
        ("5 an operation takes the question after the return", &[], &[
            (Opens, 1, "reading"), (Answers(H), 0, "open"), (Lost(H), 0, "closed"), (HasRead(H), 1, "open"),
            (Changing(H), 0, "open"), (Ends(H), 1, "open"), (Answers(H), 0, "open"), (Draws, 0, "open"),
        ]),
        ("6 an operation runs on H", &[Changing(H)], &[
            (Opens, 0, "reading"), (Ends(H), 1, "reading"), (Draws, 0, "reading"), (Answers(H), 0, "open"),
        ]),
        ("7 one that the page follows", &[Changing(H)], &[
            (Opens, 0, "reading"), (EndsOnPage(H), 1, "reading"), (Answers(H), 0, "open"),
        ]),
        ("7 one for all hosts", &[Changing(H)], &[
            (Opens, 0, "reading"), (EndsForAll(H), 2, "reading"), (Answers(H), 0, "B checked"), (Answers(B), 0, "open"),
        ]),
        ("8 H asked by the page", &[Asks(H)], &[
            (Opens, 0, "reading"), (Answers(H), 0, "open"),
        ]),
        ("9 the answer fails", &[], &[
            (Opens, 1, "reading"), (Fails(H), 0, "closed"), (Draws, 0, "closed"),
        ]),
        ("10 an operation after the answer", &[], &[
            (Opens, 1, "reading"), (Answers(H), 0, "open"), (Changing(H), 0, "open"), (Ends(H), 0, "open"),
        ]),
        ("11 an operation before the answer", &[], &[
            (Opens, 1, "reading"), (Changing(H), 0, "reading"), (Ends(H), 1, "reading"),
            (AnswersFirst(H), 0, "reading"), (Answers(H), 0, "open"),
        ]),
        ("13 B unread after an operation", &[Changing(B), Ends(B)], &[
            (Opens, 2, "reading"), (Answers(H), 0, "B checked"), (Answers(B), 0, "open"),
        ]),
        ("13 the same while the window reads B", &[Changing(B), Ends(B), Reads(B)], &[
            (Opens, 1, "reading"), (Answers(H), 0, "B checked"), (HasRead(B), 1, "B checked"), (Answers(B), 0, "open"),
        ]),
        ("14 an operation runs on B", &[Changing(B)], &[
            (Opens, 1, "reading"), (Answers(H), 0, "B checked"), (Ends(B), 1, "B checked"), (Answers(B), 0, "open"),
        ]),
        ("15 a read of B failed", &[Asks(B), Fails(B)], &[
            (Opens, 2, "reading"), (Answers(H), 0, "B checked"), (Fails(B), 0, "B unknown"), (Draws, 0, "B unknown"),
        ]),
        ("16 B away", &[Lost(B)], &[
            (Opens, 1, "reading"), (Answers(H), 0, "B unknown"), (Returns(B), 0, "B checked"),
            (HasRead(B), 1, "B checked"), (Answers(B), 0, "open"),
        ]),
        ("16 B lost while it is asked", &[Asks(B)], &[
            (Opens, 1, "reading"), (Answers(H), 0, "B checked"), (Lost(B), 0, "B unknown"),
            (Returns(B), 0, "B checked"), (HasRead(B), 1, "B checked"), (Answers(B), 0, "open"),
        ]),
    ];
    let mut wrong = vec![];
    for (name, before, after) in cases {
        let model = model(&[B]);
        let shared = page(&model, &[follows(), follows()]);
        let asked = vec![];
        let mut dialog = Dialog {
            model,
            shared,
            asked,
            value: "x",
        };
        for step in before {
            dialog.step(*step);
        }
        for (step, questions, shows) in after {
            let now = (dialog.step(*step), dialog.shows());
            if now != (*questions, *shows) {
                wrong.push(format!("{name}: {step:?} gives {now:?}"));
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A save compares once more. That question can be lost with the connection or to an operation.
#[test]
fn a_save_that_waits_for_its_host_is_asked_for_again() {
    let here = key(H);
    for again in [false, true] {
        for steps in [
            [Step::Changing(H), Step::Ends(H)],
            [Step::Lost(H), Step::HasRead(H)],
        ] {
            let model = model(&[B]);
            let mut shared = page(&model, &[follows(), follows()]);
            let asked = shared.draft(&model, &here, NAME);
            shared.answered(&here, asked[0].number, Ok(follows()));
            if again {
                let basis = shared.basis().unwrap();
                shared.save_again(&here, (NAME, "z"), basis).unwrap();
            } else {
                shared.save(&here, "z").unwrap();
            }
            let asked = vec![];
            let mut dialog = Dialog {
                model,
                shared,
                asked,
                value: "x",
            };
            assert_eq!(steps.map(|step| dialog.step(step)), [0, 1], "{steps:?}");
            let number = dialog.asked[0].number;
            let then = dialog.shared.answered(&here, number, Ok(follows()));
            assert!(matches!(then, Then::Save(..)), "{then:?}");
            assert_eq!(dialog.step(Step::Draws), 0);
        }
    }
}

/// "Did not reach" is said only of what the Git server lacks, and follows the host.
#[test]
fn what_was_not_sent_is_told_by_its_evidence() {
    let model = model(&["a"]);
    let here = key("local");
    let save = save_for_all(NAME, Some("z"));
    let mut shared = page(&model, &[follows(), follows()]);
    let mut told = |request: &Request, before: Option<&Unsent>, change: &dyn Fn(&mut HostRead)| {
        let asked = shared.ended(&model, &here, request, End::NotDone, false);
        assert_eq!(
            shared.not_sent(&here, request, before),
            None,
            "not read yet"
        );
        let mut read = follows();
        copy(&mut read).unsent = true;
        change(&mut read);
        shared.answered(&here, asked[0].number, Ok(read));
        shared.not_sent(&here, request, before).unwrap()
    };
    // The list was asked for and is not known in full.
    let part = |read: &mut HostRead| {
        read.server = Server::Answered(News {
            ahead: 1,
            unsent: Some([].into()),
            ..News::default()
        });
    };
    let lists = |name: &'static str, value: Option<&'static str>| {
        move |read: &mut HostRead| {
            let value = value.map(|value| SettingValue::Text(value.into()));
            read.server = Server::Answered(News {
                ahead: 1,
                unsent: Some([(name.to_owned(), value)].into()),
                ..News::default()
            });
        }
    };
    let proven = told(&save, None, &lists(NAME, Some("z"))).unwrap();
    assert!(proven.saved && proven.text.contains("was saved on this computer"));
    // Another change waits, the list is not known in full, or the server did not answer.
    let general: [&dyn Fn(&mut HostRead); 4] = [
        &lists("ANOTHER", Some("z")),
        &lists(NAME, Some("before")),
        &|_| {},
        &|read| read.server = Server::Failed(Cause::Network),
    ];
    for change in general {
        let unsent = told(&save, None, change).unwrap();
        assert!(!unsent.saved && unsent.text.starts_with("Something saved on this computer"));
    }
    // A removal saved nothing.
    let removal = save_for_all(NAME, None);
    assert!(!told(&removal, None, &lists(NAME, None)).unwrap().saved);
    // It follows what comes later. Only a list can take back what was proven.
    assert!(!told(&save, Some(&proven), &part).unwrap().saved);
    let looked = |read: &mut HostRead| {
        read.server = Server::Answered(News {
            ahead: 1,
            ..News::default()
        });
    };
    assert!(told(&save, Some(&proven), &looked).unwrap().saved);
    let later = told(&save, Some(&proven), &|read| {
        read.server = Server::Failed(Cause::Network);
        copy(read).stuck = Some(Stuck::Diverged);
    });
    let later = later.unwrap();
    assert!(later.saved && later.text.contains("Take the shared version on the page"));
    assert_eq!(
        told(&save, Some(&proven), &|read| copy(read).unsent = false),
        None
    );
}

/// What the host reported as done is confirmed only by a reading from after that.
#[test]
fn a_change_for_all_is_confirmed_by_what_its_host_shows_after_the_end() {
    let model = model(&["a"]);
    let here = key("local");
    let place = |host: &str| StateKey {
        connection: None,
        host: host.into(),
        yard: None,
    };
    let (save, removal) = (save_for_all(NAME, Some("x")), save_for_all(NAME, None));
    let mut shared = page(&model, &[follows(), follows()]);
    let mut shows = |request: &Request, change: &dyn Fn(&mut HostRead)| {
        // It showed the same before, and an answer to an earlier question comes late.
        let early = shared.draft(&model, &here, NAME).remove(0);
        shared.changing(&here);
        assert!(!shared.shows(&place("x"), request));
        let asked = shared.ended(&model, &here, request, End::Done, true);
        for number in [early.number, asked[0].number - 1] {
            shared.answered(&here, number, Ok(follows()));
            assert!(!shared.shows(&place("x"), request), "from before the end");
        }
        let mut read = follows();
        change(&mut read);
        shared.answered(&here, asked[0].number, Ok(read));
        assert!(!shared.shows(&place("y"), request), "another host");
        shared.shows(&place("x"), request)
    };
    let gone =
        |now: &mut HostRead| *now = read(&[(Place::Default, "off"), (Place::Exception, "x")]);
    let hidden = |now: &mut HostRead| {
        let settings = now.yards[0].settings.as_mut().unwrap();
        settings.get_mut(NAME).unwrap().layers[1].value = SettingValue::Hidden;
    };
    assert!(shows(&save, &|_| {}));
    assert!(!shows(&removal, &|_| {}));
    assert!(shows(&removal, &gone));
    assert!(!shows(&save, &gone));
    assert!(!shows(&save_for_all(NAME, Some("z")), &|_| {}));
    assert!(!shows(&save, &hidden) && !shows(&removal, &hidden));
    assert!(!shows(&take_shared(), &|_| {}), "it is about no value");
    let not_known: [&dyn Fn(&mut HostRead); 4] = [
        &|read| copy(read).unsent = true,
        &|read| copy(read).stuck = Some(Stuck::Changed),
        &|read| read.link = Err("not read".into()),
        &|read| read.yards.clear(),
    ];
    for change in not_known {
        assert!(!shows(&save, change));
        let both = |now: &mut HostRead| {
            gone(now);
            change(now);
        };
        assert!(!shows(&removal, &both), "a missing answer is no removal");
    }
}

/// Another attempt is compared with what the dialog of the first one showed.
#[test]
fn a_save_is_reviewed_again_only_if_nothing_changed_since_its_dialog() {
    let model = model(&["a"]);
    let here = key("local");
    let mut shared = SharedHosts::default();
    shared.follow(&model, false);
    let asked = shared.draft(&model, &here, NAME);
    shared.answered(&here, asked[0].number, Ok(follows()));
    let basis = shared.basis().unwrap();
    shared.no_dialog();
    assert!(shared.basis().is_none());
    let mut unread = follows();
    unread.yards[0].settings = Err("why".into());
    let moved = read(&[(Place::Default, "off"), (Place::Shared, "other")]);
    for (now, then) in [
        (
            Ok(follows()),
            Then::Save(here.clone(), save_for_all(NAME, Some("z"))),
        ),
        (Ok(moved), Then::ReadAgain),
        (Ok(unread), Then::ReadAgain),
        (Err("Can’t reach it.".to_owned()), Then::Nothing),
    ] {
        let again = shared
            .save_again(&here, (NAME, "z"), basis.clone())
            .unwrap();
        shared.no_dialog();
        assert!(shared.again() && shared.saving());
        assert_eq!(shared.answered(&here, again.number, now), then);
        assert!(!shared.saving());
        // The dialog that opens then says why.
        let said = shared.said().map(str::to_owned);
        shared.draft(&model, &here, NAME);
        assert_eq!(shared.said().map(str::to_owned), said);
        assert_eq!(said.is_some(), !matches!(then, Then::Save(..)));
        shared.draft(&model, &here, NAME);
        assert_eq!(shared.said(), None);
    }
}

/// The host counts a change that the server has by now.
#[test]
fn an_old_count_does_not_refuse_a_save() {
    let model = model(&["a"]);
    let here = key("local");
    let values = || {
        let mut read = follows();
        copy(&mut read).unsent = true;
        read.server = Server::NotAsked;
        read
    };
    let mut fresh = follows();
    copy(&mut fresh).unsent = true;
    let mut silent = values();
    silent.server = Server::Failed(Cause::Network);
    let open = |shared: &SharedHosts| match shared.for_all(&here, &setting("x")) {
        ForAll::Open { .. } => true,
        ForAll::Closed(why) => {
            assert!(why.contains("not on the Git server"), "{why}");
            false
        }
        other => panic!("{other:?}"),
    };
    for (answer, opens) in [(follows(), true), (silent, true), (fresh, false)] {
        let mut shared = SharedHosts::default();
        shared.follow(&model, false);
        let asked = shared.draft(&model, &here, NAME);
        let look = match shared.answered(&here, asked[0].number, Ok(values())) {
            Then::Look(look) => look,
            other => panic!("{other:?}"),
        };
        assert!(look.ask.server && !look.ask.applied);
        assert_eq!(shared.for_all(&here, &setting("x")), ForAll::Reading);
        let then = shared.answered(&here, look.number, Ok(answer));
        assert_eq!(then, Then::Shown, "it asks once");
        shared.answered(&key("a"), asked[1].number, Ok(follows()));
        assert_eq!(open(&shared), opens);
        // Before the plan only the values are compared.
        if opens {
            let again = shared.save(&here, "z").unwrap();
            assert!(!again.ask.server);
            let then = shared.answered(&here, again.number, Ok(values()));
            assert!(matches!(then, Then::Save(..)), "{then:?}");
        }
    }
    // The page asked the server: the dialog needs no other look.
    let mut shared = page(&model, &[follows(), follows()]);
    let asked = shared.draft(&model, &here, NAME);
    assert_eq!(asked.len(), 1);
    let then = shared.answered(&here, asked[0].number, Ok(values()));
    assert_eq!(then, Then::Shown);
    assert!(open(&shared));
}

#[test]
fn a_save_for_all_names_each_host_by_what_is_known() {
    let mut model = model(&["a", "b", "c", "d"]);
    let own = read(&[(Place::Shared, "x"), (Place::SavedForHost, "y")]);
    let mut waits = follows();
    copy(&mut waits).unsent = true;
    let mut shared = page(
        &model,
        &[follows(), own, waits.clone(), follows(), follows()],
    );
    shared.looked(&key("c"), "14:02".into());
    let lost = Err(NativeError::new("ssh_timeout", ""));
    model.update(&Some("d".into()), lost);
    shared.follow(&model, false);
    let here = key("local");
    let text = |shared: &SharedHosts| match shared.for_all(&here, &setting("x")) {
        ForAll::Open { text, .. } => text,
        other => panic!("{other:?}"),
    };
    let asked = shared.draft(&model, &here, NAME);
    shared.answered(&here, asked[0].number, Ok(follows()));
    let said = "b.example has something that is not sent; it cannot receive before that.\n\
        c.example takes the value when it receives the shared settings.\n\
        a.example keeps its own value until you use the shared one there.\n\
        Nothing is known about d.example.";
    assert_eq!(text(&shared), said);
    // It answers again while the dialog is open.
    model.update(&Some("d".into()), Ok(fleet(Some("d".into()))));
    let asked = shared.follow(&model, false);
    assert_eq!((asked.len(), &asked[0].host), (1, &key("d")));
    assert!(!asked[0].ask.server);
    // What is known of the others stays.
    let known = said.replace("Nothing is known about d.example.", "Checking d.example…");
    assert_eq!(text(&shared), known);
    shared.answered(&key("d"), asked[0].number, Ok(follows()));
    assert!(text(&shared).contains("\nc.example and d.example take the value"));
    // Earlier looks of several hosts are one line.
    let mut old = |host: &str, at: &str| {
        let host = key(host);
        let asked = shared.ask(&host, ALL).unwrap();
        let mut looked = waits.clone();
        looked.server = Server::Answered(News {
            ahead: 1,
            ..News::default()
        });
        shared.answered(&host, asked.number, Ok(looked));
        shared.looked(&host, at.into());
        let asked = shared.ask_with(&host, VALUES, Host::ask_values).unwrap();
        let mut values = waits.clone();
        values.server = Server::NotAsked;
        shared.answered(&host, asked.number, Ok(values));
        text(&shared).lines().next().unwrap().to_owned()
    };
    let end = "something that is not sent; it cannot receive before that.";
    assert_eq!(
        old("c", "14:02"),
        format!("As of 14:02 c.example has {end}")
    );
    let ends = end.replace("it cannot", "they cannot");
    let two = old("d", "14:05");
    let hosts = "c.example (14:02) and d.example (14:05)";
    assert_eq!(two, format!("As of the last look {hosts} have {ends}"));
}

#[test]
fn what_is_in_the_way_of_a_save_for_all_is_said() {
    let model = model(&["a"]);
    let here = key("local");
    let mut shared = SharedHosts::default();
    shared.follow(&model, false);
    let mut answer = |change: &dyn Fn(&mut HostRead)| {
        let asked = shared.draft(&model, &here, NAME);
        let mut read = follows();
        change(&mut read);
        shared.answered(&here, asked[0].number, Ok(read));
        shared.for_all(&here, &setting("x"))
    };
    assert_eq!(
        answer(&|read| read.link = Ok(Link::NotConnected)),
        ForAll::No
    );
    let closed = |choice| match choice {
        ForAll::Closed(why) => why,
        other => panic!("{other:?}"),
    };
    let unsent = closed(answer(&|read| copy(read).unsent = true));
    assert!(unsent.contains("not on the Git server"), "{unsent}");
    let stuck = closed(answer(&|read| copy(read).stuck = Some(Stuck::Changed)));
    assert!(stuck.contains("by hand"), "{stuck}");
    let names = Capability::ALL
        .iter()
        .filter(|&&has| has != Capability::ConfigSetPullV1)
        .map(|has| has.as_str().to_owned())
        .collect::<Vec<_>>();
    let missing = closed(answer(&|read| {
        copy(read).unsent = true;
        read.server = Server::NotAsked;
        read.subyard = Subyard::new("0.46.0", 7, names.to_vec());
    }));
    assert!(missing.contains("does not offer this"), "{missing}");
}
