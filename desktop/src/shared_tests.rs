use super::joining::{Join, Stands, Told};
use super::page::*;
use super::*;
use crate::model::tests::fleet;
use crate::status::Icon;
use veranda_lib::connections::ConnectionSummary;
use veranda_lib::functions::Subyard;
use veranda_lib::protocol::SettingApplication;
use veranda_lib::shared::joining::{connect, Repository};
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
fn saved(name: &str, host_id: &str) -> ConnectionSummary {
    ConnectionSummary {
        id: name.into(),
        host_id: host_id.into(),
        destination: format!("{name}.example"),
        auth_label: String::new(),
    }
}
/// The server answers with the host ID that was saved for it.
fn answers(model: &mut Model, name: &str, host_id: &str) {
    let server = Some(name.to_owned());
    let mut fleet = fleet(server.clone());
    fleet.owner.id = host_id.into();
    model.update(&server, Ok(fleet));
}
/// This computer and these servers, each read.
fn model(servers: &[&str]) -> Model {
    let mut model = Model::new(servers.iter().map(|name| saved(name, name)).collect());
    model.update(&None, Ok(fleet(None)));
    for server in servers {
        answers(&mut model, server, server);
    }
    model.initialize(None);
    model
}
/// The ID of this computer in [`model`].
const HERE: &str = "host";
/// The first server has the ID of this computer, the only pair that the saved connections allow.
fn twins(others: &[&str]) -> Model {
    let mut all = vec![saved("a", HERE)];
    all.extend(others.iter().map(|name| saved(name, name)));
    let mut model = Model::new(all);
    model.update(&None, Ok(fleet(None)));
    answers(&mut model, "a", HERE);
    for other in others {
        answers(&mut model, other, other);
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
        subyard: Subyard::new("0.44.0", 7, known.collect()),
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
    assert!(shared.table(Filter::All).first.is_some());
}

const SHOWN: &str = "git@git.example:team/settings.git";
fn apart(id: &str, own: &[(Place, &str)]) -> HostRead {
    let mut read = read(own);
    read.link = Ok(Link::NotConnected);
    read.host_id = id.into();
    read
}
fn open(told: Told) -> Join {
    match told {
        Told::Open(join) => join,
        other => panic!("{other:?}"),
    }
}
fn closed(told: Told) -> String {
    match told {
        Told::Closed(why) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_page_offers_to_start_and_then_one_host_after_another() {
    let model = model(&["a", "b"]);
    let free = [apart("l", &[]), apart("a", &[]), apart("b", &[])];
    let mut shared = page(&model, &free);
    let first = shared.table(Filter::All).first.unwrap();
    assert!(first.contains("Create an empty one"));
    assert!(shared.address().is_none() && shared.asks(SHOWN));
    // The user typed an address and left.
    shared.keep_address(Some((key("a"), SHOWN.into())));
    let first = shared.table(Filter::All).first.unwrap();
    assert!(first.contains(&format!("You entered {SHOWN} for a.example.")));

    // One host after another, by nothing but the answers.
    let shared = page(&model, &[follows(), apart("a", &[]), apart("b", &[])]);
    let table = shared.table(Filter::All);
    assert!(table.first.is_none() && table.apart_text.contains("The next one is a.example."));
    assert_eq!(table.connect.unwrap().press, Press::Connect(key("a")));
    let shared = page(&model, &[follows(), follows(), apart("b", &[])]);
    let table = shared.table(Filter::All);
    assert_eq!(table.connect.unwrap().press, Press::Connect(key("b")));
    let shared = page(&model, &[follows(), follows(), follows()]);
    assert_eq!(shared.table(Filter::All).connect, None);

    // The server refused the first change.
    let mut broken = follows();
    broken.link = Ok(Link::Broken(Broken::Unlinked));
    let broken_first = [broken.clone(), apart("a", &[]), apart("b", &[])];
    let shared = page(&model, &broken_first);
    let table = shared.table(Filter::All);
    let first = table.first.unwrap();
    let (what, way) = texts::broken(Broken::Unlinked);
    assert!(first.contains(&format!("This computer: {what}. {way}")));
    assert!(table.start && first.contains("Another host can start the list."));
    let free: Vec<_> = shared.candidates().iter().map(|host| &host.key).collect();
    assert_eq!(free, [&key("a"), &key("b")]);
    // It is not offered to be connected again, and nobody else is left.
    let told = shared.joining(&key("local"), SHOWN, Repository::HasList);
    assert_eq!(closed(told), format!("{what}. {way}"));
    assert_eq!(shared.no_start(), None);
    let shared = page(&model, &[broken.clone(), broken.clone(), broken]);
    let table = shared.table(Filter::All);
    assert!(!table.start && table.first.unwrap().contains("No other host is left"));
    let why = shared.no_start().unwrap();
    assert!(why.contains(&format!("a.example: {what}.")), "{why}");
}

#[test]
fn a_copy_that_cannot_be_read_can_be_connected_again_and_one_without_a_repository_not() {
    let model = model(&["a"]);
    let told = |why| {
        let mut broken = apart("a", &[(Place::Default, "x")]);
        broken.link = Ok(Link::Broken(why));
        page(&model, &[follows(), broken]).joining(&key("a"), SHOWN, Repository::HasList)
    };
    open(told(Broken::Unreadable));
    for why in [Broken::Unlinked, Broken::Interrupted] {
        assert!(closed(told(why)).starts_with(texts::broken(why).0));
    }
}

#[test]
fn a_host_with_the_name_of_another_connected_one_is_not_connected() {
    let model = twins(&["b"]);
    let (here, a) = (key("local"), key("a"));
    let bare = || apart(HERE, &[(Place::Default, "off")]);
    let connected = |address: &str| {
        let mut read = follows();
        read.host_id = HERE.into();
        copy(&mut read).address = address.into();
        read
    };
    let told = |shared: &SharedHosts, key| shared.joining(key, SHOWN, Repository::HasList);
    let same = |one: &str, other: &str, is: &str| {
        format!("{one} and {other} have the same name for Subyard, “{HERE}”, and {other} {is} connected to shared settings")
    };
    // The third host alone would compare well.
    let shared = page(&model, &[bare(), connected(SHOWN), follows()]);
    let why = closed(told(&shared, &here));
    assert!(
        why.starts_with(&same("This computer", "a.example", "is")),
        "{why}"
    );
    let mut shared = page(&model, &[connected(SHOWN), bare(), follows()]);
    let is = same("a.example", "this computer", "is");
    assert!(closed(told(&shared, &a)).starts_with(&is));
    // Its last answer counts when it does not answer any more, whatever the third one does.
    let asked = shared.ask(&here, ALL).unwrap();
    assert_eq!(told(&shared, &a), Told::Reading);
    shared.answered(&here, asked.number, Err("No answer.".into()));
    let was = same("a.example", "this computer", "was");
    let asked = shared.ask(&key("b"), ALL).unwrap();
    assert!(closed(told(&shared, &a)).starts_with(&was));
    shared.answered(&key("b"), asked.number, Err("No answer.".into()));
    assert!(closed(told(&shared, &a)).starts_with(&was));

    // One repository can have another spelling, and nobody can tell a path on the host.
    for unclear in [
        "git@work-git:team/settings.git",
        "ssh://git@git.example:2222/team/settings.git",
        "<local-source>",
    ] {
        let shared = page(&model, &[connected(unclear), bare(), follows()]);
        assert!(closed(told(&shared, &a)).starts_with(&is), "{unclear}");
    }
    let other = connected("git@git.example:team/other.git");
    let mut shared = page(&model, &[other, bare(), follows()]);
    let text = open(told(&shared, &a)).text;
    assert!(!text.contains("the same name for Subyard"), "{text}");
    // The same by its last answer.
    let asked = shared.ask(&here, ALL).unwrap();
    shared.answered(&here, asked.number, Err("No answer.".into()));
    assert_eq!(open(told(&shared, &a)).text, text);
}

#[test]
fn a_silent_host_with_the_same_name_leaves_the_offer_open_and_is_named() {
    let (here, a) = (key("local"), key("a"));
    let told = |shared: &SharedHosts| shared.joining(&here, SHOWN, Repository::HasList);
    let says = |why: &str| {
        format!("a.example has the same name for Subyard, “{HERE}”, and {why}, so it is not known whether it follows these settings.")
    };
    let bare = || apart(HERE, &[(Place::Default, "off")]);
    let offline = || Err(NativeError::new("ssh_unreachable", ""));
    let none = "Veranda has no answer from it about the shared settings";
    // Only the saved connection tells its ID.
    let mut model = twins(&["b"]);
    model.update(&Some("a".into()), offline());
    for third in [follows(), apart("b", &[])] {
        let shared = page(&model, &[bare(), third]);
        let text = open(told(&shared)).text;
        assert!(text.contains(&says(none)), "{text}");
    }
    // It answered, and then another machine may be there.
    let mut changed = twins(&["b"]);
    let mut shared = page(&changed, &[bare(), follows(), follows()]);
    let key_changed = Err(NativeError::new("ssh_host_key_changed", ""));
    changed.update(&Some("a".into()), key_changed);
    shared.follow(&changed, false);
    let text = open(told(&shared)).text;
    assert!(text.contains(&says(none)), "{text}");
    // It is awaited while it is asked, and for the plan it is asked too.
    let mut shared = page(&model, &[bare(), follows()]);
    answers(&mut model, "a", HERE);
    shared.joins(true);
    let asked = shared.follow(&model, false);
    assert_eq!(asked.len(), 1);
    assert_eq!(told(&shared), Told::Reading);
    shared.answered(&a, asked[0].number, Ok(bare()));
    assert!(!open(told(&shared)).text.contains("so it is not known"));
    shared.read_to_confirm(&here);
    assert_eq!(shared.follow(&model, false).len(), 3);

    // Its last answer was that it is not connected, or it cannot tell.
    let mut shared = page(&model, &[bare(), bare(), follows()]);
    let asked = shared.ask(&a, ALL).unwrap();
    shared.answered(&a, asked.number, Err("No answer.".into()));
    assert!(open(told(&shared))
        .text
        .contains(&says("does not answer now")));
    let mut mute = bare();
    mute.link = Err("why".into());
    let shared = page(&model, &[bare(), mute, follows()]);
    assert!(open(told(&shared))
        .text
        .contains(&says("does not tell whether it is connected")));
}

#[test]
fn one_machine_under_two_addresses_can_be_connected() {
    let model = twins(&["b"]);
    for link in [Link::NotConnected, Link::Broken(Broken::Unreadable)] {
        let mut read = apart(HERE, &[(Place::Default, "off")]);
        read.link = Ok(link);
        let shared = page(&model, &[read.clone(), read, follows()]);
        for one in ["local", "a"] {
            let text = open(shared.joining(&key(one), SHOWN, Repository::HasList)).text;
            assert!(!text.contains("the same name for Subyard"), "{text}");
        }
    }
}

#[test]
fn a_plan_is_not_called_outdated_while_a_host_is_awaited() {
    let model = model(&["a", "b"]);
    let (a, b) = (key("a"), key("b"));
    let bare = apart("a", &[(Place::Default, "off")]);
    // It does not know the setting, so it tells less.
    let mut older = follows();
    older.yards[0].settings = Ok([].into());
    let mut shared = page(&model, &[follows(), bare.clone(), older.clone()]);
    let connects = (SHOWN, Repository::HasList);
    let before = open(shared.joining(&a, connects.0, connects.1));
    shared.read_to_confirm(&a);
    let asked = shared.follow(&model, true);
    let number = |host: &HostKey| asked.iter().find(|it| it.host == *host).unwrap().number;
    shared.answered(&a, number(&a), Ok(bare));
    shared.answered(&b, number(&b), Ok(older));
    assert_ne!(open(shared.joining(&a, connects.0, connects.1)), before);
    assert_eq!(shared.stands(&a, connects, &before), Stands::Reading);
    let here = key("local");
    let mut late = shared.ask(&here, ALL).unwrap().number;
    shared.answered(&here, late, Ok(follows()));
    assert_eq!(shared.stands(&a, connects, &before), Stands::Yes);
    late = shared.ask(&here, ALL).unwrap().number;
    shared.answered(&here, late, Err("No answer.".into()));
    assert_eq!(shared.stands(&a, connects, &before), Stands::No);
}

#[test]
fn a_host_that_returns_is_read_for_an_open_connection() {
    let mut model = model(&["a"]);
    let mut shared = page(&model, &[follows(), apart("a", &[])]);
    shared.leave();
    shared.joins(true);
    let server = Some("a".to_owned());
    model.update(&server, Err(NativeError::new("ssh_unreachable", "")));
    assert!(shared.follow(&model, false).is_empty());
    answers(&mut model, "a", "a");
    let asked = shared.follow(&model, false);
    assert_eq!((asked.len(), asked[0].ask.server), (1, true));
}

#[test]
fn the_dialog_of_a_setting_keeps_what_an_open_connection_needs() {
    let model = model(&["a"]);
    let a = key("a");
    let bare = apart("a", &[(Place::Default, "off")]);
    let mut shared = page(&model, &[follows(), bare]);
    shared.leave();
    let connects = (SHOWN, Repository::HasList);
    let before = open(shared.joining(&a, connects.0, connects.1));
    shared.joins(true);
    let here = key("local");
    let answer = |shared: &mut SharedHosts, asked: Question| {
        // The Git server is in the answer only if it was asked.
        let mut read = follows();
        if !asked.ask.server {
            read.server = Server::NotAsked;
        }
        let then = shared.answered(&here, asked.number, Ok(read));
        assert_eq!(shared.stands(&a, connects, &before), Stands::Yes);
        then
    };
    let mut asked = shared.draft(&model, &here, NAME);
    assert_eq!(asked.len(), 1);
    answer(&mut shared, asked.remove(0));
    let asked = shared.save(&here, "z").unwrap();
    assert!(matches!(answer(&mut shared, asked), Then::Save(..)));
    let basis = shared.basis().unwrap();
    let asked = shared.save_again(&here, (NAME, "z"), basis).unwrap();
    assert!(matches!(answer(&mut shared, asked), Then::Save(..)));
}

#[test]
fn a_host_that_is_marked_to_be_read_is_not_judged_by_its_old_answer() {
    let model = model(&["a", "b"]);
    let a = key("a");
    let bare = apart("a", &[(Place::Default, "off")]);
    let free = apart("b", &[]);
    let mut shared = page(&model, &[follows(), bare.clone(), free.clone()]);
    let told = |shared: &SharedHosts| shared.joining(&a, SHOWN, Repository::HasList);
    open(told(&shared));
    shared.read_to_confirm(&a);
    // Nothing was asked yet, and the page is left.
    shared.leave();
    assert!(shared.checks(&a) && shared.current(&a).is_none());
    assert_eq!(told(&shared), Told::Reading);
    let asked = shared.follow(&model, false);
    let hosts: Vec<_> = asked.iter().map(|it| it.host.clone()).collect();
    assert_eq!(
        hosts,
        [key("local"), a.clone()],
        "the third one decides nothing"
    );
    for (question, read) in asked.iter().zip([follows(), bare.clone()]) {
        assert!(question.ask.server);
        shared.answered(&question.host, question.number, Ok(read));
    }
    open(told(&shared));
    // The dialog asks every host for a new answer.
    shared.read_to_join();
    assert_eq!(shared.follow(&model, false).len(), 3);
}

#[test]
fn a_host_without_an_answer_is_awaited_only_if_somebody_asks_it() {
    let model = model(&["a"]);
    let a = key("a");
    let mut shared = SharedHosts::default();
    assert!(shared.follow(&model, false).is_empty() && !shared.checks(&a));
    let told = |shared: &SharedHosts| shared.joining(&a, SHOWN, Repository::HasList);
    assert_eq!(closed(told(&shared)), texts::away(&Away::NotRead));
    // The dialog or the plan is open.
    shared.joins(true);
    assert!(shared.checks(&a));
    assert_eq!(told(&shared), Told::Reading);
    assert_eq!(shared.follow(&model, false).len(), 2);
    assert!(
        shared.follow(&model, false).is_empty(),
        "each is asked once"
    );
}

#[test]
fn the_next_host_gets_the_address_that_the_last_one_was_connected_to() {
    let model = model(&["a"]);
    let typed = "ssh://git@git.example/settings.git";
    let mut member = follows();
    copy(&mut member).address = "ssh://git.example/settings.git".into();
    let mut shared = page(&model, &[member.clone(), apart("a", &[])]);
    let shown = shared.address().unwrap();
    assert_eq!(shown, "ssh://git.example/settings.git");
    assert!(shared.lacks_user(&shown).is_some() && shared.lacks_user(typed).is_none());
    assert!(!shared.asks(&shown) && !shared.asks(typed));
    shared.connected_to("git@git.example:another.git");
    assert_eq!(shared.address(), Some(shown));
    shared.connected_to(typed);
    assert_eq!(shared.address().as_deref(), Some(typed));
    // HTTPS has no user, and a path on the host is not shown.
    copy(&mut member).address = "https://git.example/settings.git".into();
    let shared = page(&model, &[member.clone(), apart("a", &[])]);
    assert!(shared.lacks_user(&shared.address().unwrap()).is_none());
    copy(&mut member).address = "<local-source>".into();
    let shared = page(&model, &[member, apart("a", &[])]);
    assert_eq!(shared.address(), None);
}

#[test]
fn a_connection_says_what_it_means_for_its_host() {
    use Repository::{Empty, HasList};
    let model = model(&["a"]);
    let a = key("a");
    let own = apart("a", &[(Place::Default, "off"), (Place::SavedForHost, "y")]);
    let bare = apart("a", &[(Place::Default, "off")]);
    let shared = page(&model, &[apart("l", &[]), own.clone()]);
    let start = open(shared.joining(&a, SHOWN, Empty));
    assert!(start.text.contains("No value changes") && start.values.is_empty());
    let needs = start.needs.unwrap();
    assert!(needs.contains("a name and an email address"));
    assert!(needs.contains("on a.example, and no plan of Subyard sets them"));
    let blind = open(shared.joining(&a, SHOWN, HasList));
    assert!(blind
        .text
        .contains("No host is known to follow this address, so it is not known which"));

    let told =
        |read: &HostRead| page(&model, &[follows(), read.clone()]).joining(&a, SHOWN, HasList);
    let keeps = open(told(&own));
    assert!(keeps
        .text
        .starts_with("a.example keeps the values that are saved on it"));
    assert!(keeps.text.contains("No value in force changes."));
    assert!(keeps.text.contains("stays hidden for “Ask before Git”"));
    // Nobody knows what a value from another place does.
    let odd = apart("a", &[(Place::Default, "off"), (Place::Elsewhere, "y")]);
    let odd = open(told(&odd));
    assert!(odd
        .text
        .contains("from a place that this Veranda does not know"));
    assert!(!odd.text.contains("No value in force changes.") && odd.values.is_empty());
    let changes = open(told(&bare));
    let change = ("Ask before Git".into(), "off now, x afterwards".into());
    assert_eq!(changes.values, [change]);
    assert!(!changes.text.contains("No value in force changes."));

    // What cannot be told is no offer.
    let mut unread = bare.clone();
    unread.yards[0].settings = Err("why".into());
    assert!(closed(told(&unread)).contains("yard default on a.example could not be read"));
    let mut old = bare.clone();
    old.subyard = Subyard::new("0.44.0", 7, vec![]);
    assert!(matches!(told(&old), Told::Closed(_)));
    assert!(closed(told(&follows())).contains("already"));
    let mut behind = follows();
    behind.server = Server::Failed(Cause::Network);
    let mut silent = follows();
    silent.yards[0].settings = Err("why".into());
    let shared = page(&model, &[silent, bare.clone()]);
    assert!(closed(shared.joining(&a, SHOWN, HasList))
        .contains("no yard of this computer could be read"));
    let shared = page(&model, &[behind, bare.clone()]);
    assert!(closed(shared.joining(&a, SHOWN, HasList))
        .contains("this computer does not know everything"));
}

#[test]
fn a_connection_waits_for_the_hosts_that_follow_the_same_settings() {
    let model = model(&["a", "b"]);
    let a = key("a");
    let bare = apart("a", &[(Place::Default, "off")]);
    let mut shared = page(&model, &[follows(), bare.clone(), follows()]);
    let told = |shared: &SharedHosts| shared.joining(&a, SHOWN, Repository::HasList);
    let before = open(told(&shared));
    shared.read_to_confirm(&a);
    let asked = shared.follow(&model, true);
    assert_eq!(asked.len(), 3);
    let mut answer = |host: &HostKey, read: Result<HostRead, String>| {
        let number = asked.iter().find(|it| it.host == *host).unwrap().number;
        shared.answered(host, number, read);
        told(&shared)
    };
    assert_eq!(answer(&a, Ok(bare)), Told::Reading);
    // One of them that does not answer does not hold it up.
    assert_eq!(answer(&key("b"), Err("No answer.".into())), Told::Reading);
    assert_eq!(answer(&key("local"), Ok(follows())), Told::Open(before));
    let asked = shared.ask(&key("local"), ALL).unwrap();
    shared.answered(&asked.host, asked.number, Err("No answer.".into()));
    assert!(
        closed(told(&shared)).contains("this computer follows these settings and does not answer")
    );
}

#[test]
fn a_connection_is_confirmed_by_what_its_host_shows() {
    let model = model(&["a"]);
    let mut member = follows();
    member.host_id = model.state_key_for(&None, None).unwrap().host;
    let shared = page(&model, &[member, apart("a", &[])]);
    let here = model.state_key_for(&None, None).unwrap();
    let there = model.state_key_for(&Some("a".into()), None).unwrap();
    let request = connect(SHOWN, Repository::Empty);
    assert!(shared.shows(&here, &request) && !shared.shows(&there, &request));
    let other = connect("git@git.example:other.git", Repository::HasList);
    assert!(!shared.shows(&here, &other));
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
    let asked = shared.draft(&model, &here, NAME);
    let needs = |ask: AlsoAsk| (ask.server, ask.applied, ask.unsent);
    let both: Vec<_> = asked.iter().map(|it| (&it.host, needs(it.ask))).collect();
    let (full, look) = ((true, true, true), (true, true, false));
    assert_eq!(both, [(&here, full), (&there, look)]);
    shared.answered(&there, late[1].number, Ok(follows()));
    assert!(shared.read(&there).is_none(), "only the newer one counts");
    // A host that could not answer still owes it, and is asked when it is back.
    shared.answered(&there, asked[1].number, Err("Away.".into()));
    shared.drop_draft();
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
        read.subyard = Subyard::new("0.44.0", 7, names.to_vec());
    }));
    assert!(missing.contains("does not offer this"), "{missing}");
}
