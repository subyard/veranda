use super::*;
use veranda_lib::connect::keys::Agent;

#[test]
fn a_yard_gets_a_name_that_the_app_takes() {
    use veranda_lib::connect::valid_name;
    for (yard, name) in [
        ("Web App", "web-app"),
        ("_dev", "dev"),
        ("…", "yard"),
        ("a.b", "a.b"),
    ] {
        assert_eq!(orca_name(yard), name);
        assert!(valid_name(name));
    }
    assert!(valid_name(&orca_name(&"long".repeat(20))));
}

#[test]
fn herdr_answers_say_what_to_do_or_leave_it_to_a_check() {
    let users = || Entry::Users("mine".into());
    let is = |linked, added| connected(Connected::Is { linked, added }, "web");
    assert_eq!(
        is(Linked::Yes(users()), true),
        Outcome::Done("Connected yard web to Herdr as “mine”.".into())
    );
    assert_eq!(
        is(Linked::Yes(users()), false),
        Outcome::Done("Herdr has yard web already, as “mine”.".into())
    );
    assert!(matches!(
        is(Linked::Unresolved(Some(users())), true),
        Outcome::Problem(App::Herdr, _)
    ));
    assert_eq!(is(Linked::Absent, false), Outcome::Looked);
    assert!(matches!(
        connected(Connected::NameTaken, "web"),
        Outcome::Name(_)
    ));
    assert_eq!(
        connected(Connected::NameInvalid, "web"),
        Outcome::Name(NAME_FORM)
    );
    // The check of the key offers the other key.
    assert_eq!(refused(&herdr::Failed::NeedsLogin), None);
    assert!(refused(&herdr::Failed::TimedOut).is_some());
}

#[test]
fn an_entry_of_the_user_is_named_and_never_removed() {
    let found = Linked::Yes(Entry::Users("mine".into()));
    let said = leaving(&found, "web").unwrap_err();
    assert_eq!(
        said,
        "You added yard web to Herdr yourself, as “mine”. Remove it there."
    );
    assert!(leaving(&Linked::Absent, "web").is_err());
}

#[test]
fn without_a_look_the_page_waits_and_a_refused_question_keeps_the_last_answer() {
    let asked = Look {
        linked: Some(Ok(Linked::Absent)),
        ..Look::default()
    };
    let mut memory = Memory::default();
    memory.looked(asked);
    memory.looked(Look::default());
    let linked = memory.look.unwrap().linked;
    assert_eq!(linked, Some(Ok(Linked::Absent)));
}

#[test]
fn a_missing_key_is_told_only_after_the_keys_were_looked_at() {
    assert_eq!(Look::default().no_key(), None);
    let look = Look {
        keys: Some(Keys {
            agent: Agent::Unavailable,
            keys: vec![],
            made: None,
        }),
        ..Look::default()
    };
    // Nothing is connected, so it is not the key of a connection.
    assert_eq!(look.no_key(), Some(checks::NO_KEY));
}
