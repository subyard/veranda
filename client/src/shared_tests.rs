//! Rows, their action and the words, each from plain answers of hosts.
use super::joining::{connect, joins, knows, Joined, Repository, Untold};
use super::plan::*;
use super::state::*;
use super::texts;
use crate::functions::Subyard;
use crate::protocol::SettingApplication;
use crate::vocabulary::Capability;

const NAME: &str = "CODING_TOOL_GIT_APPROVAL";
const ADDRESS: &str = "ssh://git@git.example/settings.git";

type Change = fn(&mut HostRead);
type Case<'a> = (State, &'a [(Place, &'a str)], Change);

fn key(name: &str) -> HostKey {
    HostKey((name != "local").then(|| name.into()))
}
fn text(value: &str) -> SettingValue {
    SettingValue::Text(value.into())
}
fn yard(name: &str, layers: &[(Place, &str)]) -> YardRead {
    let mut layers: Vec<_> = layers.to_vec();
    layers.sort_by_key(|(place, _)| *place);
    let layers = layers.into_iter().map(|(place, value)| Layer {
        place,
        value: text(value),
    });
    let layers: Vec<_> = layers.collect();
    let reading = Reading {
        title: "How Git is approved".into(),
        file: false,
        adds_up: false,
        yes_no: false,
        shareable: true,
        editable: true,
        own: true,
        application: SettingApplication::YardInit,
        value: layers.last().map(|layer| layer.value.clone()),
        layers,
    };
    YardRead {
        name: name.into(),
        running: Running::Yes,
        settings: Ok([(NAME.to_owned(), reading)].into()),
    }
}
fn read(yards: Vec<YardRead>) -> HostRead {
    let applied = |yard: &YardRead| {
        let is = YardApplied {
            state: YardState::Compared,
            ..YardApplied::default()
        };
        (yard.name.clone(), is)
    };
    let names = Capability::ALL.iter().map(|has| has.as_str().to_owned());
    HostRead {
        host_id: "sample".into(),
        subyard: Subyard::new("0.44.0", 7, names.collect()),
        link: Ok(Link::Connected(Copy {
            address: ADDRESS.into(),
            behind: 0,
            unsent: false,
            stuck: None,
        })),
        server: Server::Answered(News {
            complete: true,
            ..News::default()
        }),
        kept: false,
        applied: AppliedRead::Read {
            tracked: [NAME.to_owned()].into(),
            complete: true,
            yards: yards.iter().map(applied).collect(),
        },
        yards,
    }
}
fn one(layers: &[(Place, &str)]) -> HostRead {
    read(vec![yard("default", layers)])
}
fn shared() -> HostRead {
    one(&[(Place::Default, "off"), (Place::Shared, "x")])
}
fn host(name: &str, read: HostRead) -> Host {
    let mut host = Host::new(key(name), name);
    let number = host.ask();
    assert!(host.answered(number, Ok(read)));
    host
}
fn copy(read: &mut HostRead) -> &mut Copy {
    match &mut read.link {
        Ok(Link::Connected(copy)) => copy,
        _ => panic!(),
    }
}
fn reading(read: &mut HostRead) -> &mut Reading {
    let settings = read.yards[0].settings.as_mut().unwrap();
    settings.get_mut(NAME).unwrap()
}
/// `None` as the setting: the list is not whole.
fn waits(read: &mut HostRead, setting: Option<&str>) {
    let change = setting.map(|setting| WaitingChange {
        time: String::new(),
        host: None,
        shared: [(setting.to_owned(), Some(text("new")))].into(),
        own: [].into(),
    });
    let news = News {
        ahead: 0,
        behind: 1,
        complete: change.is_some(),
        changes: change.into_iter().collect(),
        ..News::default()
    };
    copy(read).settle(&news);
    read.server = Server::Answered(news);
}
fn missing_functions(read: &mut HostRead) {
    let known = Capability::ALL.iter().filter(|has| {
        !matches!(
            has,
            Capability::ConfigSetPullV1
                | Capability::YardReadinessDetailV1
                | Capability::HostSyncHistoryV1
                | Capability::SettingsAppliedV1
        )
    });
    let names = known.map(|has| has.as_str().to_owned());
    read.subyard = Subyard::new("0.44.0", 7, names.collect());
    read.server = Server::Unavailable("This server does not offer this.".into());
    read.applied = AppliedRead::Unavailable("This server does not offer this.".into());
}
fn row(read: HostRead) -> Cell {
    cell(NAME, &host("local", read)).unwrap()
}
fn words(request: &Request) -> String {
    let yard = request.yard.as_deref().unwrap_or("-");
    format!("{yard} {} {}", request.command, request.arguments.join(" "))
}
fn asks(action: &Action) -> String {
    action.request(NAME).map_or("-".into(), |it| words(&it))
}

/// The six places, the weakest first, as the contract of Subyard has them. It is written out here, so that
/// a wrong order in the code cannot agree with itself.
const ORDER: [(Place, &str); 6] = [
    (
        Place::Shared,
        "- config unset NAME --scope shared --git --pull",
    ),
    (
        Place::Exception,
        "- config unset NAME --scope host --git --pull",
    ),
    (
        Place::YardException,
        "YARD config unset NAME --scope yard --git --pull",
    ),
    (
        Place::SavedForAll,
        "- config unset NAME --scope shared --local",
    ),
    (
        Place::SavedForHost,
        "- config unset NAME --scope host --local",
    ),
    (
        Place::SavedForYard,
        "YARD config unset NAME --scope yard --local",
    ),
];

/// Every combination of values in the six places of a host with two yards, with and without a newer
/// shared value on the server and a yard that is not applied. The user takes what is offered until
/// nothing is. No yard ever shows a value that is neither its first one nor the shared one.
#[test]
fn what_is_offered_leads_to_the_shared_value_and_shows_no_third_one() {
    // The places of one yard count twice: for the first yard, for the second and for both.
    for bits in 0..1_u32 << 8 {
        for newer in [false, true] {
            let has = |bit: usize| bits & (1 << bit) != 0;
            let yard_has = |at: usize, place: usize| match place {
                2 => has(if at == 0 { 2 } else { 6 }),
                5 => has(if at == 0 { 5 } else { 7 }),
                place => has(place),
            };
            let name = |at: usize| ["default", "web"][at];
            let value = |at: usize, place: usize| match place {
                2 | 5 => format!("{place} in {at}"),
                _ => place.to_string(),
            };
            let of = |at: usize| {
                let own = (0..6).filter(|place| yard_has(at, *place));
                own.map(|place| (place, value(at, place))).collect()
            };
            let mut places: [Vec<(usize, String)>; 2] = [of(0), of(1)];
            let in_force = |own: &[(usize, String)]| own.last().map(|(_, value)| value.clone());
            let first: Vec<_> = places.iter().map(|own| in_force(own)).collect();
            let goal = if newer {
                Some("new")
            } else {
                has(0).then_some("0")
            };
            let mut installed = first.clone();
            let (mut waiting, mut last) = (newer, 0);
            for step in 0.. {
                assert!(step < 14, "{bits:b} {newer}: it does not end");
                let of = |at: usize| {
                    let own = places[at].iter();
                    let own = own.map(|(place, value)| (ORDER[*place].0, value.as_str()));
                    yard(name(at), &own.collect::<Vec<_>>())
                };
                let mut now = read(vec![of(0), of(1)]);
                if waiting {
                    waits(&mut now, Some(NAME));
                }
                let AppliedRead::Read { yards, .. } = &mut now.applied else {
                    panic!()
                };
                for at in 0..2 {
                    if installed[at] != in_force(&places[at]) {
                        yards.get_mut(name(at)).unwrap().differences = [NAME.to_owned()].into();
                    }
                }
                let hosts = [host("local", now)];
                // An exception is not suggested, but it can be removed.
                let cell = cell(NAME, &hosts[0]).unwrap();
                let action = match next(NAME, &hosts).and_then(|cell| cell.action) {
                    None => cell.action.filter(|_| cell.state == State::Exception),
                    action => action,
                };
                let Some(action) = action else { break };
                let said = asks(&action);
                if said == "- config sync pull" {
                    assert!(waiting, "{bits:b}");
                    waiting = false;
                    for own in &mut places {
                        own.retain(|(place, _)| *place != 0);
                        own.insert(0, (0, "new".into()));
                    }
                } else if let Some(at) = (0..2).find(|at| said == format!("{} init ", name(*at))) {
                    installed[at] = in_force(&places[at]);
                } else {
                    let of = |at: usize| {
                        let is = |place: &usize| {
                            let says = ORDER[*place].1.replace("NAME", NAME);
                            says.replace("YARD", name(at)) == said
                        };
                        (0..6).find(is).map(|place| (at, place))
                    };
                    let (at, place) = of(0).or(of(1)).expect("a known request");
                    assert!(place > 0 && place >= last, "{bits:b}: {place} after {last}");
                    last = place;
                    let one = matches!(place, 2 | 5);
                    for (other, own) in places.iter_mut().enumerate() {
                        let before = own.len();
                        own.retain(|(own, _)| *own != place || (one && other != at));
                        assert!(other != at || own.len() < before, "{bits:b}: nothing there");
                    }
                }
                for at in 0..2 {
                    let shows = in_force(&places[at]);
                    let fits = shows == first[at] || shows.as_deref() == goal;
                    assert!(fits, "{bits:b} {newer}: {} shows {shows:?}", name(at));
                }
            }
            // Without a shared value nothing is in the way of one.
            for at in 0..2 {
                let shows = in_force(&places[at]);
                let ends = shows.as_deref() == goal || (goal.is_none() && shows == first[at]);
                assert!(
                    ends && installed[at] == shows,
                    "{bits:b} {newer}: {shows:?}"
                );
            }
        }
    }
}

#[test]
fn each_state_has_its_evidence_and_its_action() {
    let is = |change: fn(&mut HostRead), layers: &[(Place, &str)]| {
        let mut read = one(layers);
        change(&mut read);
        let cell = row(read);
        (cell.state, cell.action.as_ref().map_or("none".into(), asks))
    };
    let same: fn(&mut HostRead) = |_| {};
    let all = [(Place::Default, "off"), (Place::Shared, "x")];
    let own = [(Place::Shared, "x"), (Place::SavedForHost, "y")];
    let exception = [(Place::Shared, "x"), (Place::Exception, "y")];
    let none = || "none".to_owned();
    let link = || "-".to_owned();
    let receive = || "- config sync pull".to_owned();
    assert_eq!(is(same, &all), (State::Shared, none()));
    assert_eq!(is(same, &all[..1]), (State::Default, none()));
    assert_eq!(is(same, &own[1..]), (State::NotShared, none()));
    assert_eq!(
        is(|it| waits(it, Some(NAME)), &all),
        (State::NotReceived, receive())
    );
    assert_eq!(
        is(|it| waits(it, None), &all),
        (State::NotReceived, receive())
    );
    assert_eq!(
        is(|it| waits(it, Some("OTHER")), &all),
        (State::Shared, none())
    );
    // Removing its own value first would show the old shared one.
    assert_eq!(
        is(|it| waits(it, Some(NAME)), &own),
        (State::NotReceived, receive())
    );
    // Without an answer of the server only the count that the host kept.
    let kept = |it: &mut HostRead| {
        copy(it).behind = 1;
        it.server = Server::Failed(Cause::Network);
    };
    assert_eq!(is(kept, &all), (State::NotReceived, receive()));
    let unsent = |it: &mut HostRead| copy(it).unsent = true;
    assert_eq!(is(unsent, &all), (State::NotSent, link()));
    assert_eq!(is(unsent, &all[..1]), (State::NotSent, link()));
    // Without its own value the host would show one that nobody else has.
    assert_eq!(is(unsent, &own), (State::OwnValue, link()));
    let sends = |it: &mut HostRead| {
        copy(it).unsent = true;
        it.yards.push(yard(
            "web",
            &[(Place::Shared, "x"), (Place::YardException, "y")],
        ));
    };
    assert_eq!(is(sends, &all), (State::YardDiffers, link()));
    let stuck = |it: &mut HostRead| copy(it).stuck = Some(Stuck::Diverged);
    assert_eq!(is(stuck, &own), (State::Stuck, receive()));
    let lacks = |it: &mut HostRead| it.yards[0].settings = Ok([].into());
    assert_eq!(is(lacks, &all), (State::NotKnown, link()));
    assert_eq!(
        is(|it| it.link = Err("why".into()), &all),
        (State::Unknown, none())
    );
    assert_eq!(
        is(|it| it.link = Ok(Link::Broken(Broken::Unlinked)), &all),
        (State::Unknown, none())
    );
    let elsewhere = [(Place::Shared, "x"), (Place::Elsewhere, "y")];
    assert_eq!(is(same, &elsewhere), (State::Unknown, none()));
    assert_eq!(
        is(|it| reading(it).adds_up = true, &own),
        (State::AddsUp, none())
    );
    for change in [
        (|it| reading(it).editable = false) as fn(&mut HostRead),
        |it| reading(it).file = true,
    ] {
        assert_eq!(is(change, &own), (State::OwnValue, none()));
    }
    // This host lacks both `--pull` and the repair. It cannot tell what waits, so it receives
    // before its own values are removed.
    for (layers, stuck) in [(&exception, false), (&own, true)] {
        let mut read = one(layers);
        missing_functions(&mut read);
        read.server = Server::Received;
        copy(&mut read).stuck = stuck.then_some(Stuck::Diverged);
        let Some(Action::Update(why)) = row(read).action else {
            panic!()
        };
        assert_eq!(why, "This server does not offer this.");
    }
    let mut read = one(&own);
    missing_functions(&mut read);
    assert_eq!(row(read.clone()).action, Some(Action::Receive));
    read.server = Server::Received;
    assert!(matches!(row(read).action, Some(Action::Remove(..))));
    let mut read = shared();
    read.link = Ok(Link::NotConnected);
    assert!(cell(NAME, &host("local", read)).is_none());
}

#[test]
fn what_is_not_read_now_is_unknown_and_never_the_same() {
    let hosts = |other: &Host| [host("local", shared()), other.clone()];
    assert_eq!(
        texts::verdict(NAME, &hosts(&host("b", shared()))).text,
        "x on 2 hosts"
    );
    let mut left = shared();
    left.link = Ok(Link::NotConnected);
    // An earlier answer leaves no host out either: it can be connected by now.
    for before in [shared(), left] {
        let mut changing = host("b", before);
        changing.changing();
        let mut checking = changing.clone();
        let number = checking.ask();
        let mut failed = checking.clone();
        assert!(failed.answered(number, Err("why".into())));
        let left_out = "could not be compared on 1";
        for (away, open) in [
            (changing, left_out),
            (checking, "checking 1"),
            (failed, left_out),
            (Host::new(key("b"), "b"), left_out),
        ] {
            let row = cell(NAME, &away).unwrap();
            assert!(row.state == State::Unknown && row.action.is_none() && row.away.is_some());
            assert_eq!(
                (row.unproven, row.receive, row.keep),
                (None, false, Keep::No)
            );
            let verdict = texts::verdict(NAME, &hosts(&away)).text;
            assert_eq!(verdict, format!("x on 1 host · {open}"));
            assert!(others(&key("local"), &hosts(&away)).is_empty());
        }
    }
}

/// An answer that was asked for before a change says nothing about the host after it.
#[test]
fn only_the_answer_to_the_last_question_counts() {
    let mut host = host("local", shared());
    let first = host.ask();
    host.changing();
    assert!(!host.answered(first, Ok(shared())) && host.read().is_none());
    let second = host.ask();
    let third = host.ask();
    assert!(!host.answered(second, Ok(shared())) && host.read().is_none());
    assert!(host.answered(third, Ok(shared())) && host.read().is_some());
    assert!(!host.answered(third, Err("late".into())) && host.read().is_some());
}

/// Whatever else is known about a host, what it did not show is not the same.
#[test]
fn a_host_that_shows_a_part_is_not_compared_in_any_state() {
    let own = [(Place::Shared, "x"), (Place::SavedForHost, "x")];
    let of_yard = [(Place::Shared, "x"), (Place::YardException, "x")];
    let exception = [(Place::Shared, "x"), (Place::Exception, "x")];
    let all = [(Place::Shared, "x")];
    let states: [Case; 11] = [
        (State::Shared, &all, |_| {}),
        (State::Exception, &exception, |_| {}),
        (State::OwnValue, &own, |_| {}),
        (State::YardDiffers, &of_yard, |_| {}),
        (State::Stuck, &all, |it| {
            copy(it).stuck = Some(Stuck::Diverged)
        }),
        (State::NotReceived, &all, |it| waits(it, Some(NAME))),
        (State::NotApplied, &all, |it| {
            if let AppliedRead::Read { yards, .. } = &mut it.applied {
                yards.get_mut("default").unwrap().differences = [NAME.to_owned()].into();
            }
        }),
        (State::NotSent, &all, |it| copy(it).unsent = true),
        (State::NotShared, &own[1..], |_| {}),
        (State::Default, &[(Place::Default, "x")], |_| {}),
        (State::AddsUp, &all, |it| reading(it).adds_up = true),
    ];
    let parts: [Change; 4] = [
        |it| {
            it.yards.push(yard("web", &[]));
            it.yards[1].settings = Err("why".into());
        },
        // The yard does not know the setting.
        |it| {
            it.yards.push(yard("web", &[]));
            it.yards[1].settings = Ok([].into());
        },
        |it| it.yards.push(yard("web", &[(Place::Elsewhere, "x")])),
        |it| reading(it).value = Some(SettingValue::Hidden),
    ];
    for (state, layers, change) in states {
        let mut whole = one(layers);
        change(&mut whole);
        let is = row(whole.clone());
        assert_eq!((is.state, is.compares), (state, true));
        let hosts = |read: &HostRead| [host("local", shared()), host("b", read.clone())];
        if state != State::AddsUp {
            let verdict = texts::verdict(NAME, &hosts(&whole)).text;
            assert!(verdict.starts_with("x on 2 hosts"), "{verdict}");
        }
        for (at, part) in parts.iter().enumerate() {
            let mut read = whole.clone();
            part(&mut read);
            let row = row(read.clone());
            assert!(!row.compares, "{state:?} {at}");
            let calm = matches!(
                state,
                State::Shared | State::Exception | State::NotShared | State::Default
            );
            if calm && at < 3 {
                assert_eq!(row.state, State::Unknown, "{state:?} {at}");
            }
            // Nothing is removed that could show the value of a yard that was not read.
            let removes = matches!(row.action, Some(Action::Remove(..)));
            assert!(at > 1 || !removes, "{state:?} {at}");
            if state != State::AddsUp {
                let verdict = texts::verdict(NAME, &hosts(&read)).text;
                let left_out = verdict.contains("could not be compared on 1");
                assert!(
                    verdict.starts_with("x on 1 host ·") && left_out,
                    "{verdict}"
                );
            }
        }
    }
    // Two values that are not shown are not said to differ.
    let mut hidden = shared();
    reading(&mut hidden).value = Some(SettingValue::Hidden);
    let verdict = texts::verdict(NAME, &[host("local", hidden.clone()), host("b", hidden)]).text;
    assert_eq!(verdict, "Not compared · could not be compared on 2");
    let hidden = Some(&SettingValue::Hidden);
    assert!(!SettingValue::same(hidden, hidden));
}

/// A host without settings history, or one whose Git server cannot be asked.
#[test]
fn a_host_that_cannot_tell_is_offered_to_receive_and_not_called_behind() {
    let own = [(Place::Shared, "x"), (Place::SavedForHost, "y")];
    let failed = |read: &mut HostRead| read.server = Server::Failed(Cause::Network);
    for change in [missing_functions as Change, failed] {
        let mut free = one(&[(Place::Default, "off")]);
        change(&mut free);
        let row = row(free.clone());
        assert_eq!((row.state, row.newer), (State::Default, Newer::CannotTell));
        assert!(row.receive && row.action.is_none() && !row.needs_attention());
        assert!(texts::cell(&row).contains(&"Cannot tell whether newer settings wait.".into()));

        let mut hosts = vec![host("local", shared()), host("b", free)];
        let offered = next(NAME, &hosts).unwrap();
        assert_eq!(
            (offered.host, offered.action),
            (key("b"), Some(Action::Receive))
        );
        let mut with_own = one(&own);
        change(&mut with_own);
        hosts[1] = host("b", with_own.clone());
        let row = next(NAME, &hosts).unwrap();
        assert_eq!(
            (row.state, row.action),
            (State::OwnValue, Some(Action::Receive))
        );

        // After a receive, also one that had nothing to do, it goes on.
        let receive = Action::Receive.request(NAME).unwrap();
        for (done, action) in [
            (false, Action::Receive),
            (true, Action::Remove(Place::SavedForHost, None)),
        ] {
            hosts[1].changing();
            let asked = ended(&key("b"), &receive, done, &mut hosts);
            assert_eq!(asked.len(), 1);
            assert!(hosts[1].answered(asked[0].1, Ok(with_own.clone())));
            assert_eq!(next(NAME, &hosts).unwrap().action, Some(action));
        }
        // Until somebody saves for all.
        let save = save_for_all(NAME, Some("z"));
        let asked = ended(&key("local"), &save, true, &mut hosts);
        for ((asked, number), host) in asked.iter().zip(&mut hosts) {
            assert!(*asked == host.key && host.away() == Some(&Away::Checking));
            let read = if *asked == key("b") {
                with_own.clone()
            } else {
                shared()
            };
            assert!(host.answered(*number, Ok(read)));
        }
        assert_eq!(next(NAME, &hosts).unwrap().action, Some(Action::Receive));
    }
}

#[test]
fn a_change_on_the_git_server_reads_every_host_of_the_repository_again() {
    let at = |name: &str, address: &str| {
        let mut read = shared();
        copy(&mut read).address = address.into();
        host(name, read)
    };
    let mut left = shared();
    left.link = Ok(Link::NotConnected);
    let hosts = || {
        let mut away = at("d", ADDRESS);
        away.changing();
        vec![
            at("local", ADDRESS),
            at("b", ADDRESS),
            at("c", "ssh://git.example/other.git"),
            away,
            at("e", "<local-source>"),
            host("f", left.clone()),
            Host::new(key("g"), "g"),
        ]
    };
    let asked = |request: &Request, done| {
        let mut hosts = hosts();
        hosts[0].changing();
        let asked = ended(&key("local"), request, done, &mut hosts);
        asked.into_iter().map(|(key, _)| key).collect::<Vec<_>>()
    };
    let all = ["local", "b", "d", "e"].map(key);
    for done in [true, false] {
        for request in [
            save_for_all(NAME, Some("x")),
            save_for_all(NAME, None),
            Action::Remove(Place::Exception, None)
                .request(NAME)
                .unwrap(),
            Request {
                yard: None,
                command: "config".into(),
                arguments: vec!["sync".into(), "push".into()],
            },
        ] {
            assert_eq!(asked(&request, done), all, "{request:?}");
        }
        for action in [
            Action::Receive,
            Action::Apply("default".into()),
            Action::Remove(Place::SavedForHost, None),
        ] {
            assert_eq!(asked(&action.request(NAME).unwrap(), done), all[..1]);
        }
    }
}

/// The send failed; the host has the new value and hides it itself.
#[test]
fn what_is_not_sent_is_said_beside_every_state() {
    let own = [(Place::Shared, "x"), (Place::SavedForHost, "y")];
    let of_yard = [(Place::Shared, "x"), (Place::SavedForYard, "y")];
    for layers in [&own[..1], &own[1..], &own, &of_yard] {
        for stuck in [None, Some(Stuck::Diverged)] {
            let mut read = one(layers);
            copy(&mut read).unsent = true;
            copy(&mut read).stuck = stuck;
            let hosts = [host("studio", read)];
            let row = next(NAME, &hosts).unwrap();
            let action = if stuck.is_some() {
                Action::TakeShared
            } else {
                Action::Send
            };
            assert_eq!(row.action, Some(action));
            let said = texts::cell(&row).join(" ");
            assert!(
                said.contains("Something saved on studio is not on the Git server"),
                "{said}"
            );
            // A host that differs cannot send it.
            let sends = said.contains("the page Repository of studio");
            assert_eq!(sends, stuck.is_none(), "{said}");
            assert!(texts::verdict(NAME, &hosts).text.contains("not sent on 1"));
        }
    }
    // Not even a value of an unknown place hides it.
    let mut unknown = one(&[(Place::Elsewhere, "x")]);
    copy(&mut unknown).unsent = true;
    let row = row(unknown);
    assert!(row.state == State::Unknown && row.needs_attention());
    let title = "How Git is approved";
    let mut read = one(&own);
    for (saved, what) in [
        (true, "“How Git is approved” was saved on studio"),
        (false, "Something saved on studio is not on the Git server"),
    ] {
        for (stuck, way) in [
            (None, "Save it on the page Repository of studio"),
            (
                Some(Stuck::Diverged),
                "Take the shared version on the page Repository of studio",
            ),
        ] {
            copy(&mut read).stuck = stuck;
            let said = texts::save_not_sent("studio", title, saved, copy(&mut read));
            assert!(said.starts_with(what) && said.contains(way), "{said}");
        }
    }
}

#[test]
fn applied_is_said_only_with_evidence_of_the_same_answer() {
    let is = |change: fn(&mut HostRead)| {
        let mut read = shared();
        change(&mut read);
        let cell = row(read);
        (cell.state, cell.unproven)
    };
    fn answer(read: &mut HostRead) -> &mut YardApplied {
        match &mut read.applied {
            AppliedRead::Read { yards, .. } => yards.get_mut("default").unwrap(),
            _ => panic!(),
        }
    }
    let differs = |it: &mut HostRead| answer(it).differences = [NAME.to_owned()].into();
    assert_eq!(is(|_| {}), (State::Shared, None));
    assert_eq!(is(differs), (State::NotApplied, None));
    let table: [(Change, Why); 8] = [
        (|it| it.applied = AppliedRead::NotAsked, Why::NotAsked),
        (
            |it| it.applied = AppliedRead::Unavailable("why".into()),
            Why::NotOffered,
        ),
        (
            |it| it.applied = AppliedRead::Failed("why".into()),
            Why::Failed,
        ),
        (|it| answer(it).state = YardState::Stopped, Why::Stopped),
        (|it| answer(it).state = YardState::Missing, Why::Missing),
        (|it| answer(it).state = YardState::Unread, Why::NotCompared),
        (
            |it| answer(it).unknown = [NAME.to_owned()].into(),
            Why::NotCompared,
        ),
        (|it| it.yards[0].name = "other".into(), Why::NotCompared),
    ];
    for (change, why) in table {
        assert_eq!(is(change), (State::Shared, Some(why)));
    }
    // A yard that does not run is not started for it.
    let stopped = |it: &mut HostRead| {
        answer(it).differences = [NAME.to_owned()].into();
        it.yards[0].running = Running::No;
    };
    assert_eq!(is(stopped), (State::Shared, Some(Why::Stopped)));
    let incomplete = |it: &mut HostRead| {
        if let AppliedRead::Read { complete, .. } = &mut it.applied {
            *complete = false;
        }
    };
    assert_eq!(is(incomplete), (State::Shared, Some(Why::NotCompared)));
    let untracked = |it: &mut HostRead| {
        if let AppliedRead::Read { tracked, .. } = &mut it.applied {
            tracked.clear();
        }
    };
    assert_eq!(is(untracked), (State::Shared, Some(Why::NotTracked)));
    let later = |it: &mut HostRead| {
        reading(it).application = SettingApplication::Unknown("later".into());
    };
    assert_eq!(is(later), (State::Shared, Some(Why::NewerSubyard)));
}

/// One host at a time: the others are only shown, and what Veranda can do comes first.
#[test]
fn the_next_row_is_one_that_can_be_done_here() {
    let mut old = one(&[(Place::Shared, "x")]);
    missing_functions(&mut old);
    copy(&mut old).stuck = Some(Stuck::Diverged);
    let mut behind = shared();
    waits(&mut behind, Some(NAME));
    let mut hosts = vec![host("a", shared()), host("b", old), host("c", behind)];
    assert_eq!(next(NAME, &hosts).unwrap().host, key("c"));
    let shown = cells(NAME, &hosts).into_iter().map(|cell| cell.host);
    assert_eq!(shown.collect::<Vec<_>>(), [key("b"), key("c"), key("a")]);
    hosts[2] = host("c", shared());
    let row = next(NAME, &hosts).unwrap();
    assert!(row.host == key("b") && matches!(row.action, Some(Action::Update(_))));
    // An exception can be removed, but nothing asks for it.
    hosts[1] = host("b", one(&[(Place::Shared, "x"), (Place::Exception, "y")]));
    assert!(cell(NAME, &hosts[1]).unwrap().action.is_some());
    assert!(next(NAME, &hosts).is_none());
    assert_eq!(names(&hosts), [NAME]);
}

/// Every combination of places in two yards: after "Keep this host's value" each yard has what it had, and
/// still has it after the host received something else.
#[test]
fn a_value_is_kept_only_if_that_changes_no_yard() {
    // The default differs by yard in one half.
    for bits in 0..1_u32 << 9 {
        let has = |bit: usize| bits & (1 << bit) != 0;
        let of = |at: usize| {
            let base = if at == 1 && has(8) { "other" } else { "off" };
            let mut own = vec![(Place::Default, base)];
            for (place, (at_, _)) in ORDER.iter().enumerate() {
                let bit = match (place, at) {
                    (2, 1) => 6,
                    (5, 1) => 7,
                    _ => place,
                };
                if has(bit) {
                    own.push((*at_, ["0", "1", "2", "3", "4", "5"][place]));
                }
            }
            own
        };
        let yards = [of(0), of(1)];
        let mut now = read(vec![yard("default", &yards[0]), yard("web", &yards[1])]);
        waits(&mut now, Some(NAME));
        let own = yards[0]
            .iter()
            .rfind(|(place, _)| !place.of_a_yard())
            .unwrap();
        let kept = own.0 >= Place::SavedForAll;
        let with_it = |own: &[(Place, &'static str)], value: &'static str| {
            let mut own = own.to_vec();
            own.push((Place::SavedForHost, value));
            own.iter().max_by_key(|(place, _)| *place).unwrap().1
        };
        let changed = ["default", "web"].iter().zip(&yards);
        let changed =
            changed.filter(|(_, layers)| with_it(layers, own.1) != layers.last().unwrap().1);
        let changed: Vec<_> = changed.map(|(name, _)| (*name).to_owned()).collect();
        let keeps = format!("- config set {NAME} {} --scope host --local", own.1);
        match row(now).keep {
            Keep::No => assert!(kept, "{bits:b}"),
            Keep::Offered(request) => {
                assert!(!kept && changed.is_empty(), "{bits:b}");
                assert_eq!(words(&request), keeps);
            }
            Keep::Changes(names) => assert_eq!((kept, names), (false, changed), "{bits:b}"),
        }
    }

    let kept = |change: Change| {
        let mut read = shared();
        waits(&mut read, Some(NAME));
        change(&mut read);
        row(read).keep
    };
    let offered = |change| matches!(kept(change), Keep::Offered(_));
    assert!(offered(|_| {}));
    assert!(offered(missing_functions));
    assert!(offered(|it| {
        copy(it).behind = 0;
        copy(it).stuck = Some(Stuck::Changed);
    }));
    let nothing: [Change; 5] = [
        // Nothing arrives.
        |it| copy(it).behind = 0,
        |it| reading(it).own = false,
        |it| reading(it).adds_up = true,
        |it| reading(it).layers[1].value = SettingValue::Hidden,
        |it| {
            it.yards.push(yard("web", &[]));
            it.yards[1].settings = Err("why".into());
        },
    ];
    for change in nothing {
        assert_eq!(kept(change), Keep::No);
    }
    // The review of the case: the exception of one yard would be hidden.
    let web = |it: &mut HostRead| {
        it.yards.push(yard(
            "web",
            &[(Place::Shared, "x"), (Place::YardException, "y")],
        ));
    };
    assert_eq!(kept(web), Keep::Changes(vec!["web".into()]));
    let mut read = shared();
    waits(&mut read, Some(NAME));
    web(&mut read);
    let said = texts::cell(&row(read)).join(" ");
    assert!(
        said.contains("cannot be kept: it would also change yard web"),
        "{said}"
    );
}

/// A dialog that shows an old value does not go on to its plan.
#[test]
fn a_dialog_is_compared_in_every_yard() {
    let shown = one(&[]);
    let absent = |read: &HostRead| {
        let mut read = read.clone();
        read.yards[0].settings = Ok([].into());
        read
    };
    let unread = |read: &HostRead| {
        let mut read = read.clone();
        read.yards[0].settings = Err("why".into());
        read
    };
    let valued = |value: SettingValue| {
        let mut read = shared();
        reading(&mut read).value = Some(value);
        read
    };
    let two = |other: &[(Place, &str)]| {
        let mut read = shared();
        read.yards.push(yard("web", other));
        read
    };
    let hidden = valued(SettingValue::Hidden);
    let mut partly = two(&[]);
    partly.yards[1].settings = Err("why".into());
    let mut partly_other = partly.clone();
    partly_other.yards[0] = yard("default", &[(Place::Shared, "y")]);
    let table = [
        (&shared(), &shared(), Still::Unchanged),
        (&shown, &shown, Still::Unchanged),
        (&two(&[]), &two(&[]), Still::Unchanged),
        (
            &shared(),
            &one(&[(Place::Default, "off"), (Place::Shared, "y")]),
            Still::Changed,
        ),
        // The value stays and its place does not.
        (
            &shared(),
            &one(&[
                (Place::Default, "off"),
                (Place::Shared, "x"),
                (Place::SavedForHost, "x"),
            ]),
            Still::Changed,
        ),
        // The places stay and the value does not.
        (&shared(), &valued(text("y")), Still::Changed),
        // Nothing was set, and now the setting is gone.
        (&shown, &absent(&shown), Still::Changed),
        // A yard without a value is gone.
        (&two(&[]), &shared(), Still::Changed),
        (&partly, &partly_other, Still::Changed),
        (&shared(), &unread(&shared()), Still::CannotVerify),
        (&partly, &partly, Still::CannotVerify),
        (&hidden, &hidden, Still::CannotVerify),
        (&absent(&shown), &absent(&shown), Still::CannotVerify),
        (&read(vec![]), &read(vec![]), Still::CannotVerify),
    ];
    for (at, (shown, now, still_is)) in table.into_iter().enumerate() {
        assert_eq!(still(NAME, shown, now), still_is, "{at}");
        assert_eq!(still(NAME, now, shown), still_is, "{at}");
        assert_eq!(
            texts::still(still_is).is_none(),
            still_is == Still::Unchanged
        );
    }
}

/// Subyard shows neither the user name nor a path on the host.
#[test]
fn only_hosts_of_the_same_repository_are_compared() {
    let at = |name: &str, address: &str| {
        let mut read = shared();
        copy(&mut read).address = address.into();
        host(name, read)
    };
    let mut hosts = vec![
        at("local", ADDRESS),
        at("b", "SSH://Git.Example/settings.git/"),
    ];
    let takes = |hosts: &[Host]| others(&key("local"), hosts).len();
    assert_eq!(takes(&hosts), 1);
    assert_eq!(texts::verdict(NAME, &hosts).text, "x on 2 hosts");
    for other in ["ssh://git.example/other.git", "<local-source>", ""] {
        hosts[1] = at("b", other);
        assert_eq!(takes(&hosts), 0, "{other}");
        let verdict = |hosts: &[Host]| texts::verdict(NAME, hosts);
        let all = verdict(&hosts);
        assert!(all.text.starts_with("Not compared") && !all.differs);
        assert!(!all.text.contains(" on "), "{}", all.text);
        // One that was not read in full is counted there too.
        let mut read = shared();
        copy(&mut read).address = other.into();
        read.yards.push(yard("web", &[]));
        read.yards[1].settings = Err("why".into());
        let mut part = hosts.clone();
        part[1] = host("b", read);
        let text = verdict(&part).text;
        assert!(text.ends_with(" · could not be compared on 1"), "{text}");
    }
    // The same for a file and for values that add up, in whatever state the host is.
    let kinds: [Change; 2] = [
        |it| reading(it).file = true,
        |it| reading(it).adds_up = true,
    ];
    for change in kinds {
        let mut whole = shared();
        change(&mut whole);
        let mut part = whole.clone();
        copy(&mut part).unsent = true;
        let left_out = |read: &HostRead| {
            let hosts = [host("local", whole.clone()), host("b", read.clone())];
            let text = texts::verdict(NAME, &hosts).text;
            text.contains("could not be compared on 1")
        };
        assert!(!left_out(&part));
        part.yards.push(yard("web", &[]));
        part.yards[1].settings = Err("why".into());
        assert!(left_out(&part));
    }
    assert!(!same_repository("<local-source>", "<local-source>"));
    for (one, other, differ) in [
        (ADDRESS, "git.example:settings.git", false),
        (ADDRESS, "ssh://git.example:22/Settings", false),
        (ADDRESS, "<local-source>", false),
        ("<local-source>", "<local-source>", false),
        (ADDRESS, "https://git.example/other.git", true),
        // SSH can have another name for the same server.
        (ADDRESS, "ssh://another.example/settings.git", false),
        (ADDRESS, "https://git.example/settings.GIT", false),
        // A path can start in the home folder, and a server can put its own folders before it.
        (
            "git@git.example:settings.git",
            "ssh://git@git.example/srv/git/settings.git",
            false,
        ),
        (
            "ssh://git@bb.example:7999/proj/settings.git",
            "https://bb.example/scm/proj/settings.git",
            false,
        ),
        (
            "git@[2001:db8::1]:team/settings.git",
            "ssh://git@[2001:db8::1]/team/settings.git",
            false,
        ),
        (
            "git@[2001:db8::1]:settings.git",
            "ssh://git@[2001:db8::1]/settings.git",
            false,
        ),
        (
            "git@git.example:team/settings.git",
            "git@git.example:team/other.git",
            true,
        ),
    ] {
        assert_eq!(another_repository(one, other), differ, "{other}");
    }
    assert!(same_repository(
        "git@git.example:a.git",
        "git.example:a.git"
    ));
}

#[test]
fn a_value_for_all_receives_and_saves_in_one_plan() {
    let set = save_for_all(NAME, Some("x"));
    assert_eq!(
        words(&set),
        format!("- config set {NAME} x --scope shared --git --pull")
    );
    let unset = save_for_all(NAME, None);
    assert_eq!(words(&unset), ORDER[0].1.replace("NAME", NAME));
}

#[test]
fn the_words_name_what_is_open_and_have_no_command() {
    let mut behind = shared();
    waits(&mut behind, Some(NAME));
    let mut unsent = one(&[(Place::Default, "off")]);
    copy(&mut unsent).unsent = true;
    let own = one(&[(Place::Shared, "x"), (Place::SavedForHost, "y")]);
    let mut stuck = shared();
    copy(&mut stuck).stuck = Some(Stuck::Changed);
    let hosts = [
        host("a", shared()),
        host("b", behind),
        host("c", unsent),
        host("d", own),
        host("e", stuck),
    ];
    let verdict = "Differs: x on 3, off on 1, y on 1 · own value in the way on 1 · \
                   differs from the shared copy on 1 · not received on 1 · not sent on 1";
    assert_eq!(texts::verdict(NAME, &hosts).text, verdict);
    let mut all = vec![verdict.to_owned()];
    for (cell, host) in cells(NAME, &hosts).iter().zip(&hosts) {
        all.extend(texts::cell(cell));
        all.push(texts::standing(host));
        all.extend(
            cell.action
                .iter()
                .map(|action| action.label().unwrap_or_default().into()),
        );
    }
    assert!(all.iter().any(|line| line.contains("page Repository")));
    for line in all {
        for word in ["config", "sync", "--"] {
            assert!(!line.contains(word), "{line}");
        }
    }
}

#[test]
fn without_the_shared_value_each_yard_has_its_next_one() {
    let own = &[
        (Place::Default, "off"),
        (Place::Shared, "x"),
        (Place::SavedForHost, "y"),
    ];
    let mut two = one(&own[..2]);
    two.yards.push(yard("lab", own));
    let left = without_shared(NAME, &two);
    let left: Vec<_> = left
        .iter()
        .map(|(yard, layer)| (*yard, layer.map(|layer| layer.place)))
        .collect();
    let name = two.yards[0].name.clone();
    assert_eq!(
        left,
        [
            (name.as_str(), Some(Place::Default)),
            ("lab", Some(Place::SavedForHost))
        ]
    );
}

#[test]
fn a_save_for_all_is_told_from_every_other_request() {
    let save = save_for_all(NAME, Some("x"));
    assert_eq!(save.saves_for_all(), Some((NAME, "x")));
    // A removal is another kind: it settles no text of a user.
    let removal = save_for_all(NAME, None);
    assert!(removal.saves_for_all().is_none() && removal.publishes());
    for (place, yard) in [
        (Place::Exception, None),
        (Place::SavedForAll, None),
        (Place::SavedForHost, None),
    ] {
        let request = Action::Remove(place, yard).request(NAME).unwrap();
        assert_eq!(request.saves_for_all(), None, "{place:?}");
    }
    assert_eq!(take_shared().saves_for_all(), None);
}

/// The window gives them a sign. They count as space, and must not end as one before that.
#[test]
fn a_hidden_separator_in_a_value_is_not_taken_for_a_space() {
    let said = |text: &str| texts::of(None, Some(&SettingValue::Text(text.into())));
    assert_eq!(said("a\u{2028}b \n c"), "a\u{2028}b c");
    assert_eq!(said("\u{2029}"), "\u{2029}");
}

/// A read of the values keeps what the Git server said, marked as older, until something is done.
#[test]
fn a_look_at_the_server_counts_until_something_is_done() {
    // The host's own count is old: its push arrived.
    let values = || {
        let mut read = shared();
        copy(&mut read).unsent = true;
        read.server = Server::NotAsked;
        read
    };
    type End = fn(&mut Host);
    let ends: [(bool, End); 6] = [
        (true, |_| {}),
        (true, |host| {
            let number = host.ask_values();
            assert!(host.answered(number, Err("why".into())));
        }),
        (false, Host::changing),
        (false, |host| _ = host.ask()),
        (false, |host| _ = host.ask_again()),
        (false, |host| host.lost("why".into())),
    ];
    for (at, (counts, end)) in ends.into_iter().enumerate() {
        let mut host = host("b", shared());
        // It lasts for more than one read.
        for _ in 0..2 {
            let number = host.ask_values();
            assert!(host.answered(number, Ok(values())));
            let read = host.read().unwrap();
            assert!(!read.copy().unwrap().unsent && read.kept && !read.is_fresh());
        }
        end(&mut host);
        let number = host.ask_values();
        assert!(host.answered(number, Ok(values())));
        let read = host.read().unwrap();
        assert_eq!(read.copy().unwrap().unsent, !counts, "{at}");
        assert_eq!(read.kept, counts, "{at}");
    }
    // What is known of one repository says nothing about another one, or about another host.
    let moved: [Change; 3] = [
        |read| copy(read).address = "ssh://git.example/other.git".into(),
        |read| copy(read).address = "<local-source>".into(),
        |read| read.host_id = "another".into(),
    ];
    for change in moved {
        let mut host = host("b", shared());
        let mut read = values();
        change(&mut read);
        let number = host.ask_values();
        host.answered(number, Ok(read));
        let read = host.read().unwrap();
        assert!(read.copy().unwrap().unsent && !read.kept);
        assert!(matches!(read.server, Server::NotAsked));
    }
    // An operation on another host of the repository ends it as well.
    let mut hosts = [host("local", shared()), host("b", shared())];
    let save = save_for_all(NAME, Some("x"));
    ended(&key("local"), &save, false, &mut hosts);
    let number = hosts[1].ask_values();
    hosts[1].answered(number, Ok(values()));
    assert!(!hosts[1].read().unwrap().kept);
}

#[test]
fn a_save_for_all_promises_each_host_only_what_is_known_of_it() {
    let own = (Place::SavedForHost, "y");
    let shared_one = (Place::Shared, "x");
    let of = |layers: &[(Place, &str)]| peer(NAME, &one(layers));
    assert_eq!(of(&[shared_one]), [Peer::Takes]);
    assert_eq!(of(&[]), [Peer::Takes]);
    assert_eq!(of(&[shared_one, own]), [Peer::Keeps]);
    assert_eq!(of(&[shared_one, (Place::Exception, "y")]), [Peer::Keeps]);
    assert_eq!(of(&[(Place::YardException, "y")]), [Peer::YardKeeps]);
    assert_eq!(of(&[(Place::Elsewhere, "y")]), [Peer::Unknown]);
    let with = |change: Change| {
        let mut read = one(&[shared_one, own]);
        change(&mut read);
        peer(NAME, &read)
    };
    assert_eq!(
        with(|it| copy(it).unsent = true),
        [Peer::Unsent(true), Peer::Keeps]
    );
    assert_eq!(
        with(|it| {
            copy(it).unsent = true;
            it.server = Server::NotAsked;
        }),
        [Peer::Unsent(false), Peer::Keeps]
    );
    let diverged: Change = |it| copy(it).stuck = Some(Stuck::Diverged);
    assert_eq!(with(diverged), [Peer::Stuck, Peer::Keeps]);
    let unread: Change = |it| {
        it.yards.push(yard("web", &[]));
        it.yards[1].settings = Err("why".into());
    };
    assert_eq!(with(unread), [Peer::Unknown]);
    assert_eq!(
        with(|it| it.yards[0].settings = Ok([].into())),
        [Peer::Lacks]
    );
    // No value hides another one there.
    assert_eq!(with(|it| reading(it).adds_up = true), [Peer::Takes]);

    let named = |hosts: &[&str]| texts::peers(Peer::Keeps, None, hosts);
    let end = " until you use the shared one there.";
    assert_eq!(named(&["a"]), format!("a keeps its own value{end}"));
    let own = format!(" keep their own values{end}");
    assert_eq!(named(&["a", "b"]), format!("a and b{own}"));
    assert_eq!(named(&["a", "b", "c"]), format!("a, b and c{own}"));
    let waits = |fresh, at| texts::peers(Peer::Unsent(fresh), at, &["a"]);
    let text = "a has something that is not sent; it cannot receive before that.";
    assert_eq!(waits(true, Some("14:02")), text);
    assert_eq!(waits(false, Some("14:02")), format!("As of 14:02 {text}"));
    assert_eq!(waits(false, None), format!("As of the last look {text}"));
    let many = ["a", "b", "c", "d", "e"];
    assert_eq!(texts::checking(&many), "Checking a, b and 3 more hosts…");
    assert_eq!(named(&many), format!("a, b and 3 more hosts{own}"));
}

/// What a lost connection showed is an earlier answer, and a late one of before counts no more.
#[test]
fn a_host_that_is_lost_shows_what_it_had() {
    let mut host = host("b", shared());
    let number = host.ask();
    host.lost("Away.".into());
    assert!(host.read().is_none() && host.earlier().is_some());
    assert!(!host.answered(number, Ok(shared())));
    assert_eq!(texts::standing(&host), "Away.");
}

#[test]
fn a_connection_says_whether_the_repository_is_empty() {
    let start = connect(ADDRESS, Repository::Empty);
    assert_eq!(start.arguments, ["sync", "connect", ADDRESS, "--init"]);
    assert_eq!(start.connects(), Some((ADDRESS, Repository::Empty)));
    let join = connect(ADDRESS, Repository::HasList);
    assert_eq!(join.arguments, ["sync", "connect", ADDRESS]);
    assert_eq!(join.connects(), Some((ADDRESS, Repository::HasList)));
    assert!(start.publishes() && join.publishes());
    assert_eq!(take_shared().connects(), None);
}

#[test]
fn a_host_that_joins_is_told_every_value_that_changes() {
    use Place::*;
    let fresh = |layers: &[(Place, &str)]| {
        let mut member = read(vec![yard("default", layers)]);
        member.host_id = "member".into();
        member.server = Server::Answered(News {
            complete: true,
            ..News::default()
        });
        member
    };
    let member = fresh(&[(Default, "off"), (Shared, "prompt")]);
    let texts = |told: &Joined| -> Vec<String> {
        let changes = told.changes.iter();
        changes.map(|change| change.text.clone()).collect()
    };
    let host = |yards| read(yards);
    // Only the yard without a value of its own changes.
    let two = host(vec![
        yard("a", &[(Default, "off")]),
        yard("b", &[(Default, "off"), (SavedForYard, "no")]),
    ]);
    let told = joins(&two, &member).unwrap();
    assert_eq!(texts(&told), ["off now, prompt afterwards (yard a)"]);
    assert_eq!((told.changes[0].yards.len(), told.hides.len()), (1, 1));
    // The same value is no change, whatever place it comes from.
    for layers in [
        &[(Default, "prompt")][..],
        &[(Default, "off"), (SavedForHost, "prompt")],
    ] {
        let told = joins(&host(vec![yard("a", layers)]), &member).unwrap();
        assert_eq!(told, Joined::default());
    }
    let plain = || host(vec![yard("a", &[(Default, "off")])]);
    let unset = fresh(&[(Default, "off"), (SavedForHost, "prompt")]);
    assert_eq!(joins(&plain(), &unset), Ok(Joined::default()));

    // A value that waits for the other host arrives at once.
    let waits = |complete, value: Option<&str>| {
        let mut member = member.clone();
        let change = WaitingChange {
            time: String::new(),
            host: None,
            shared: [(NAME.to_owned(), value.map(text))].into(),
            own: std::collections::BTreeSet::new(),
        };
        member.server = Server::Answered(News {
            behind: 1,
            complete,
            changes: vec![change],
            ..News::default()
        });
        member
    };
    let told = joins(&plain(), &waits(true, Some("later"))).unwrap();
    assert_eq!(texts(&told), ["off now, later afterwards"]);
    assert_eq!(joins(&plain(), &waits(true, None)), Ok(Joined::default()));
    assert_eq!(joins(&plain(), &waits(false, None)), Err(Untold::Behind));

    // The template of a yard is weaker than a shared value.
    assert_eq!(Place::of("yard", "shipped profile"), Template);
    let of_template = [(Default, "off"), (Template, "ask")];
    let told = joins(&host(vec![yard("a", &of_template)]), &member).unwrap();
    assert_eq!(texts(&told), ["ask now, prompt afterwards"]);
    assert_eq!((told.hides.len(), told.unclear.len()), (0, 0));
    // Nobody knows how strong another place is, unless nothing can change.
    for role in ["derived", "later"] {
        let place = Place::of("yard", role);
        let told = |value| {
            let layers = [(Default, "off"), (place, value)];
            joins(&host(vec![yard("a", &layers)]), &member).unwrap()
        };
        assert_eq!(told("prompt"), Joined::default());
        let told = told("ask");
        assert_eq!((told.changes.len(), told.hides.len()), (0, 0));
        assert_eq!(told.unclear.len(), 1);
    }

    // Values that add up hide nothing.
    let mut adds = host(vec![yard("a", &[(SavedForHost, "one")])]);
    let settings = adds.yards[0].settings.as_mut().unwrap();
    settings.get_mut(NAME).unwrap().adds_up = true;
    let told = joins(&adds, &member).unwrap();
    assert_eq!(texts(&told), ["prompt is added to what it has now: one"]);

    // A value that is not shown in full can be another one.
    let mut hidden = plain();
    let settings = hidden.yards[0].settings.as_mut().unwrap();
    settings.get_mut(NAME).unwrap().value = Some(SettingValue::Hidden);
    assert_eq!(joins(&hidden, &member).unwrap().changes.len(), 1);
}

/// It is of one yard, so it is no value of the host.
#[test]
fn a_template_in_force_is_shown_as_one() {
    let template = [(Place::Default, "off"), (Place::Template, "ask")];
    let plain = &template[..1];
    let shows = |yards| {
        let row = row(read(yards));
        assert_eq!(row.state, State::Default);
        (row.value.clone().unwrap(), texts::cell(&row)[0].clone())
    };
    let (value, says) = shows(vec![yard("lab", &template)]);
    assert_eq!(value, text("ask"));
    assert_eq!(
        says,
        "Uses the template of yard lab, which comes with Subyard."
    );
    let (value, says) = shows(vec![yard("lab", &template), yard("web", plain)]);
    assert_eq!(value, text("off"));
    assert_eq!(
        says,
        "Uses the default of Subyard, and the template of yard lab."
    );
    let (_, says) = shows(vec![yard("web", plain)]);
    assert_eq!(says, "Uses the default of Subyard.");
}

#[test]
fn what_cannot_be_told_of_a_host_that_joins_is_said() {
    let host = read(vec![yard("a", &[(Place::Default, "off")])]);
    let mut member = host.clone();
    member.server = Server::Answered(News::default());
    assert_eq!(joins(&host, &member), Ok(Joined::default()));
    // The other host has an older Subyard without the setting.
    let mut older = member.clone();
    older.yards[0].settings = Ok(Default::default());
    assert_eq!(joins(&host, &older).unwrap().unknown.len(), 1);
    for spoil in [
        (|it| it.kept = true) as Change,
        |it| it.server = Server::NotAsked,
        |it| {
            if let Ok(Link::Connected(copy)) = &mut it.link {
                copy.unsent = true;
            }
        },
    ] {
        let mut member = member.clone();
        spoil(&mut member);
        assert_eq!(joins(&host, &member), Err(Untold::Behind));
    }
    let mut silent = member.clone();
    silent.yards[0].settings = Err("no answer".into());
    assert_eq!(knows(&silent).unwrap_err(), Untold::Unread);
    assert_eq!(joins(&host, &silent), Err(Untold::Unread));
    let mut unread = host.clone();
    unread.yards[0].settings = Err("no answer".into());
    assert_eq!(joins(&unread, &member), Err(Untold::Yard("a".into())));
    unread.yards.clear();
    assert_eq!(joins(&unread, &member), Err(Untold::NoYard));
}
