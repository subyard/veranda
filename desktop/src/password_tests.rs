use super::*;
use serde_json::{json, Value};
use std::time::Duration;
use veranda_lib::local_fleet::NativeError;
use veranda_lib::protected::Password;

const SERVER: Place = Place::Server("atlas.example");
const NO_OBSTACLE: Obstacle = Obstacle {
    helper: None,
    started_over_ssh: false,
};

fn step(id: &str, decision: &str, desired: &str) -> Step {
    serde_json::from_value(json!({
        "id":id, "target":"host", "observed":"absent", "desired":desired, "decision":decision,
        "verify":"read it", "consequence":null
    }))
    .unwrap()
}
fn steps() -> Vec<Step> {
    ["init.stage.a", "init.stage.b"]
        .map(|id| step(id, "apply", "present"))
        .into()
}
fn noticed(privilege: Value, place: Place, way: Way) -> Notice {
    let privilege: Option<Privilege> = serde_json::from_value(privilege).unwrap();
    Notice::new(privilege.as_ref(), &steps(), place, &way)
}
fn here(privilege: Value) -> Notice {
    noticed(privilege, Place::Here, Way::Helper(NO_OBSTACLE))
}
fn root(root: &str, authorization: Value, reason: Value) -> Value {
    json!({"root":root,"authorization":authorization,"reason":reason,
        "steps":["init.stage.b","of-no-step"]})
}

#[test]
fn a_plan_without_root_says_nothing() {
    for privilege in [Value::Null, json!({"root":"none","steps":["init.stage.b"]})] {
        let nothing = Notice {
            text: None,
            steps: vec![],
            restart: None,
            confirm: true,
        };
        assert_eq!(here(privilege), nothing);
    }
}

#[test]
fn the_review_tells_whether_the_password_is_asked_and_for_which_steps() {
    let asks = "ask for the administrator password of this computer, for the marked steps.";
    let may_ask = format!("May {asks}");
    let uses = "use administrator rights for the marked steps. No password is asked.";
    for (use_, authorization, text) in [
        ("required", "ready", uses.replacen("use", "Uses", 1)),
        ("conditional", "ready", format!("May {uses}")),
        ("required", "prompt", asks.replacen("ask", "Asks", 1)),
        ("conditional", "prompt", may_ask.clone()),
        // Of a newer Subyard.
        ("later", "prompt", may_ask),
        (
            "required",
            "later",
            "Subyard may need administrator rights on this computer for the marked steps.".into(),
        ),
    ] {
        let notice = here(root(use_, json!(authorization), Value::Null));
        assert_eq!(notice.text, Some(text), "{use_} {authorization}");
        assert_eq!(notice.steps, ["init.stage.b"], "only steps of the plan");
        assert!(notice.confirm);
    }
    let unnamed = here(json!({"root":"required","authorization":"prompt","steps":["of-no-step"]}));
    assert!(unnamed.steps.is_empty());
    assert!(unnamed.text.unwrap().ends_with("for some steps."));
}

#[test]
fn a_review_that_cannot_get_the_rights_names_the_cause() {
    let unavailable = |use_: &str, reason: &str| root(use_, json!("unavailable"), json!(reason));
    let over_ssh = Obstacle {
        helper: Some(Problem::Missing),
        started_over_ssh: true,
    };
    let helper = |problem| Obstacle {
        helper: Some(problem),
        started_over_ssh: false,
    };
    let no_tool = "This computer has no sudo, so Subyard cannot do the marked steps.";
    let restart = "Restart Veranda and plan again.";
    for (reason, obstacle, part) in [
        ("no-sudo", NO_OBSTACLE, no_tool),
        ("no-helper", over_ssh, "Veranda was started over SSH"),
        ("no-helper", helper(Problem::Missing), "Reinstall Veranda."),
        ("no-helper", helper(Problem::Unsafe), "Reinstall Veranda."),
        ("unsafe-helper", NO_OBSTACLE, "Reinstall Veranda."),
        ("no-helper", helper(Problem::NoSocket), restart),
        ("no-helper", NO_OBSTACLE, restart),
    ] {
        for (use_, confirm) in [("required", false), ("conditional", true)] {
            let way = Way::Helper(obstacle);
            let notice = noticed(unavailable(use_, reason), Place::Here, way);
            assert!(notice.text.as_ref().unwrap().contains(part), "{notice:?}");
            assert_eq!(notice.confirm, confirm, "{reason} {use_}");
        }
    }
    // A reason of a newer Subyard is not explained and refuses nothing.
    let newer = here(unavailable("required", "later"));
    assert!(newer.text.unwrap().starts_with("Subyard may need"));
    assert!(newer.confirm);
}

#[test]
fn a_server_is_asked_after_the_confirmation_and_once() {
    let unavailable = |reason: &str| root("required", json!("unavailable"), json!(reason));
    let asks = "After you confirm, Veranda asks for the administrator password of atlas.example and sends it once.";
    let needed = noticed(
        unavailable("no-helper"),
        SERVER,
        Way::Stream(Password::Needed),
    );
    assert_eq!(needed.text.as_deref(), Some(asks));
    assert_eq!((needed.steps.len(), needed.confirm), (1, true));
    // A plan that says nothing about root, too: the user can decide.
    for privilege in [
        Value::Null,
        root("conditional", json!("prompt"), Value::Null),
    ] {
        let notice = noticed(privilege, SERVER, Way::Stream(Password::Optional));
        let text = format!("{asks} The operation may turn out not to need it.");
        assert_eq!(notice.text, Some(text));
    }
    let not_asked = |privilege| noticed(privilege, SERVER, Way::Stream(Password::NotNeeded));
    let ready = not_asked(root("required", json!("ready"), Value::Null));
    assert!(ready.text.unwrap().ends_with("No password is asked."));
    let without = not_asked(unavailable("no-sudo"));
    assert_eq!(
        without.text.as_deref(),
        Some("atlas.example has no sudo, so Subyard cannot do the marked steps.")
    );
    assert!(!without.confirm);
    let older = "Needs Subyard 0.43.0 or newer. This server has 0.42.1.";
    let closed = noticed(unavailable("no-helper"), SERVER, Way::Closed(older.into()));
    assert!(closed.text.unwrap().ends_with(older));
}

#[test]
fn a_restart_of_the_host_is_told_from_the_network_step() {
    let told = |step: Step| Notice::new(None, &[step], SERVER, &Way::Helper(NO_OBSTACLE)).restart;
    let desired = "NetworkManager reads the guard; reboot the host once";
    let text = told(step(NETWORK_STEP, "apply", desired)).unwrap();
    assert!(text.starts_with("atlas.example may have to be restarted"));
    assert!(told(step(NETWORK_STEP, "conditional", desired)).is_some());
    for other in [
        step(NETWORK_STEP, "skip", desired),
        step(NETWORK_STEP, "apply", "the bridge is ready"),
        step("init.stage.storage", "apply", desired),
    ] {
        assert_eq!(told(other), None);
    }
}

fn work(operation: &str, purpose: &str, steps: &[&str]) -> Work {
    Work {
        operation: operation.into(),
        purpose: purpose.into(),
        steps: steps.iter().map(|step| (*step).into()).collect(),
    }
}
fn question(operations: &[&str], asks: Asks, repeated: bool) -> Question {
    Question {
        id: 1,
        yard: None,
        operations: operations.iter().map(|id| (*id).into()).collect(),
        asks,
        repeated,
        reply: Reply::new(511, |_| {}),
    }
}

#[test]
fn the_dialog_names_every_waiting_operation_and_its_administrator_steps() {
    let works = [
        work(
            "one",
            "create your first yard",
            &["set up the network", "add storage"],
        ),
        work("two", "turn on Herdr in web", &["set up the network"]),
        work("three", "do something else", &["never shown"]),
    ];
    let dialog = Dialog::local(&question(&["one"], Asks::Password, false), &works);
    assert_eq!(
        dialog.intro,
        "To create your first yard on this computer, Subyard will:"
    );
    assert_eq!(dialog.steps, ["set up the network", "add storage"]);
    assert_eq!((dialog.label.as_str(), dialog.error), ("Password", None));
    let shared = Dialog::local(&question(&["one", "two"], Asks::Password, false), &works);
    assert_eq!(
        shared.intro,
        "To create your first yard and to turn on Herdr in web on this computer, Subyard will:"
    );
    assert_eq!(shared.steps.len(), 2, "each once");
    assert_eq!(shared.operations, ["one", "two"]);
    // The computer asks although the plan did not say so.
    let silent = [work("one", "update Subyard", &[])];
    let dialog = Dialog::local(&question(&["one"], Asks::Password, false), &silent);
    assert_eq!(
        dialog.intro,
        "To update Subyard on this computer, Subyard needs administrator rights."
    );
    let unknown = Dialog::local(&question(&["one"], Asks::Password, false), &[]);
    assert_eq!(
        unknown.intro,
        "Subyard needs administrator rights on this computer."
    );
}

#[test]
fn a_repeated_or_another_question_is_shown_as_such() {
    let again = Dialog::local(&question(&["one"], Asks::Password, true), &[]);
    assert_eq!(
        again.error,
        Some("The answers were not accepted. Try again.")
    );
    let code = Asks::Other("One-time password (OATH) for `tester':".into());
    let dialog = Dialog::local(&question(&["one"], code, false), &[]);
    assert_eq!(dialog.label, "One-time password (OATH) for `tester':");
    let empty = Dialog::local(&question(&["one"], Asks::Other("".into()), false), &[]);
    assert_eq!(empty.label, "Answer");
    let server = Dialog::server(
        "atlas.example",
        &work("one", "create a yard", &["add storage"]),
        Instant::now(),
    );
    assert_eq!(
        server.intro,
        "To create a yard on atlas.example, Subyard will:"
    );
    assert_eq!((server.label.as_str(), server.error), ("Password", None));
    assert!(server.note.contains("goes to atlas.example") && server.note.contains("once"));
}

#[test]
fn only_applied_administrator_steps_of_the_plan_are_listed() {
    let mut told = step("a", "apply", "present");
    let mut value = serde_json::to_value(&told).unwrap();
    value["consequence"] = json!("the network of the yards is set up");
    told = serde_json::from_value(value).unwrap();
    let steps = [
        told,
        step("b", "conditional", "storage is present"),
        step("c", "skip", "done already"),
        step("d", "apply", "without the rights"),
    ];
    let privilege = json!({"root":"required","steps":["b","a","c","e"]});
    let privilege: Privilege = serde_json::from_value(privilege).unwrap();
    assert_eq!(
        administrator_steps(Some(&privilege), &steps),
        ["the network of the yards is set up", "storage is present"]
    );
    assert!(administrator_steps(None, &steps).is_empty());
}

/// What each reply got: the length of the answer, or nothing.
type Answers = std::sync::mpsc::Receiver<(u64, Option<usize>)>;
fn filled(numbers: &[u64]) -> (Queue, Answers) {
    let (sender, answers) = std::sync::mpsc::channel();
    let mut queue = Queue::default();
    let start = Instant::now();
    for number in numbers.iter().copied() {
        let sender = sender.clone();
        let reply = Reply::new(8, move |answer: Option<Secret>| {
            let _ = sender.send((number, answer.map(|answer| answer.len())));
        });
        let operation = format!("operation-{number}");
        let dialog = Dialog::server(
            "atlas.example",
            &work(&operation, "test", &[]),
            start + Duration::from_secs(number),
        );
        queue.add(Key::Question(number), dialog, reply);
    }
    (queue, answers)
}
fn shown(queue: &Queue) -> Option<Key> {
    queue.front().map(|(key, _)| key.clone())
}
fn secret(value: &str) -> Secret {
    Secret::new(value.as_bytes().to_vec())
}

#[test]
fn dialogs_are_shown_one_after_the_other_and_each_gives_one_answer() {
    let (mut queue, answers) = filled(&[1, 2, 3, 4]);
    let key = Key::Question;
    assert_eq!(shown(&queue), Some(key(1)));
    for (value, why) in [
        ("", Unfit::Empty),
        ("too long!", Unfit::TooLong),
        ("a\n", Unfit::LineEnd),
    ] {
        assert_eq!(queue.answer(&key(1), secret(value)), Err(why));
        assert!(!unfit(why).is_empty());
        assert_eq!(shown(&queue), Some(key(1)), "still open");
    }
    assert!(answers.try_recv().is_err());
    assert_eq!(queue.answer(&key(1), secret("INVENTED")), Ok(()));
    assert_eq!(answers.try_recv(), Ok((1, Some(8))));
    // The second one ends while it is shown, and an answer comes too late for it.
    assert_eq!(shown(&queue), Some(key(2)));
    assert!(queue.remove(&key(2)) && !queue.remove(&key(2)));
    assert_eq!(answers.try_recv(), Ok((2, None)));
    assert_eq!(queue.answer(&key(2), secret("INVENTED")), Ok(()));
    assert!(answers.try_recv().is_err());
    assert_eq!(queue.cancel(&key(3)), ["operation-3"]);
    assert_eq!(answers.try_recv(), Ok((3, None)));
    assert!(queue.cancel(&key(3)).is_empty());
    assert_eq!(shown(&queue), Some(key(4)));
    queue.clear();
    assert_eq!(answers.try_recv(), Ok((4, None)));
    assert_eq!(shown(&queue), None);
}

#[test]
fn every_refusal_has_plain_words_for_its_place_and_one_button() {
    use RootRefusal::*;
    let nothing = Known::default();
    let no_tool = Known {
        reason: Some(NoAuthorization::NoSudo),
        ..Known::default()
    };
    let older = Known {
        closed: Some("Needs Subyard 0.43.0 or newer. This server has 0.42.1.".into()),
        ..Known::default()
    };
    let again = "Plan again";
    let enter = "Enter the password and plan again";
    for (refusal, place, known, part, button) in [
        (Unavailable, Place::Here, &nothing, "Restart Veranda", again),
        (
            Unavailable,
            Place::Here,
            &no_tool,
            "This computer has no sudo.",
            again,
        ),
        (
            Unavailable,
            Place::Here,
            &older,
            "Needs Subyard 0.43.0",
            again,
        ),
        (
            Unavailable,
            SERVER,
            &nothing,
            "This server needs the administrator password.",
            enter,
        ),
        (
            Unavailable,
            SERVER,
            &no_tool,
            "atlas.example has no sudo.",
            again,
        ),
        (Unavailable, SERVER, &older, "Needs Subyard 0.43.0", again),
        (
            Failed,
            Place::Here,
            &nothing,
            "was not accepted, or this account may not",
            again,
        ),
        (
            Failed,
            SERVER,
            &nothing,
            "asks for more than a password",
            again,
        ),
        (TimedOut, Place::Here, &nothing, "within two minutes", again),
        (TimedOut, SERVER, &nothing, "got no answer in time", again),
        (
            NotSessionWide,
            Place::Here,
            &nothing,
            "policy of this computer",
            again,
        ),
        (
            NotSessionWide,
            SERVER,
            &nothing,
            "policy of this server",
            again,
        ),
    ] {
        let told = refused(refusal, place, known, NO_OBSTACLE);
        assert!(
            told.text.contains(part),
            "{refusal:?} {place}: {}",
            told.text
        );
        assert!(told.text.ends_with(" Steps that were completed stay done."));
        assert_eq!(told.next.label(), button, "{refusal:?} {place}");
    }
    let cancelled = dialog_cancelled();
    assert_eq!(
        cancelled.text,
        "You cancelled the password dialog. Steps that were completed stay done."
    );
    assert_eq!(cancelled.next, Next::PlanAgain);
}

#[test]
fn a_dialog_ends_with_the_plan_behind_it() {
    let start = Instant::now();
    let (mut queue, answers) = filled(&[30, 10, 20]);
    let mut local = Dialog::local(&question(&["one"], Asks::Password, false), &[]);
    assert_eq!(local.expires, None);
    local.operations.clear();
    queue.add(Key::Question(1), local, Reply::new(8, |_| {}));
    assert!(queue.expiry().unwrap() < start + Duration::from_secs(11));
    assert!(queue.expire(start).is_empty());
    let late = start + Duration::from_secs(25);
    assert_eq!(queue.expire(late), ["operation-10", "operation-20"]);
    let mut ends: Vec<_> = answers.try_iter().collect();
    ends.sort();
    assert_eq!(ends, [(10, None), (20, None)]);
    assert_eq!(shown(&queue), Some(Key::Question(30)));
    assert!(queue.remove(&Key::Question(30)));
    assert_eq!(queue.expiry(), None, "no timer for this computer");
    let told = plan_expired();
    assert_eq!(told.text, "The plan expired. Nothing was changed.");
    assert_eq!(told.next, Next::PlanAgain);
}

#[test]
fn the_end_of_a_stream_says_whether_something_changed() {
    let known = Known::default();
    let refused = |code: &str| {
        let data = json!({"schemaVersion":1,"refusals":[{"source":"host","code":code,"text":"t","next":"run it"}]});
        NativeError {
            refusals: veranda_lib::refusals::parse(&data).ok(),
            ..NativeError::new("owner_request_failed", "Fixed text.")
        }
    };
    let told = |outcome| ended(&outcome, "atlas.example", &known, false);
    assert_eq!(told(Outcome::Done(None)), None);
    for (outcome, start, end) in [
        (
            Outcome::Unchanged(refused("root-authorization-failed")),
            "The password is wrong, or",
            UNCHANGED,
        ),
        (
            Outcome::Unknown(refused("root-authorization-unavailable")),
            "This server needs the administrator password.",
            STAY_DONE,
        ),
        (
            Outcome::Unchanged(NativeError::new("cancelled", "Fixed text.")),
            "The operation was cancelled.",
            UNCHANGED,
        ),
        (
            Outcome::Unchanged(NativeError::new("plan_stale", "Fixed text.")),
            "The plan is no longer valid.",
            UNCHANGED,
        ),
        (
            Outcome::Unchanged(NativeError::new("protected_value_refused", "Fixed text.")),
            "atlas.example did not take the password.",
            UNCHANGED,
        ),
        (
            Outcome::Unchanged(NativeError::new("connection_changed", "Fixed text.")),
            "Fixed text.",
            UNCHANGED,
        ),
        // The cancellation came too late to know.
        (
            Outcome::Unknown(NativeError::new("cancelled", "Read the state.")),
            "Read the state.",
            STAY_DONE,
        ),
    ] {
        let told = told(outcome).unwrap();
        assert!(told.text.starts_with(start), "{}", told.text);
        assert!(told.text.ends_with(end), "{}", told.text);
        assert!(!told.text.contains("run it"), "no command of the owner");
    }
}

#[test]
fn an_updated_or_missing_helper_explains_a_refusal_of_this_computer() {
    let known = Known::default();
    let now = |problem| Obstacle {
        helper: Some(problem),
        started_over_ssh: false,
    };
    for refusal in [RootRefusal::Unavailable, RootRefusal::Failed] {
        let updated = refused(refusal, Place::Here, &known, now(Problem::OtherVersion));
        assert!(updated.text.contains("was updated while it was open"));
        assert!(updated.text.contains("Restart Veranda"));
        assert!(!updated.text.contains("not accepted"));
    }
    let missing = now(Problem::Missing);
    let told = refused(RootRefusal::Unavailable, Place::Here, &known, missing);
    assert!(told.text.contains("Reinstall Veranda."));
    // The next review says it before the confirmation.
    for (use_, confirm) in [("required", false), ("conditional", true)] {
        let way = Way::Helper(now(Problem::OtherVersion));
        let notice = noticed(root(use_, json!("prompt"), Value::Null), Place::Here, way);
        assert!(notice.text.unwrap().contains("Restart Veranda"));
        assert_eq!(notice.confirm, confirm);
    }
}

#[test]
fn the_restart_notice_agrees_with_what_the_plan_asks() {
    let steps = [step(NETWORK_STEP, "apply", "guard; reboot the host once")];
    let told = |privilege: Value, place, way: Way| {
        let privilege: Option<Privilege> = serde_json::from_value(privilege).unwrap();
        let notice = Notice::new(privilege.as_ref(), &steps, place, &way);
        notice.restart.unwrap()
    };
    let again = "the administrator password is asked once more.";
    let later = "the administrator password can be needed after the restart.";
    let helper = || Way::Helper(NO_OBSTACLE);
    let prompt = root("required", json!("prompt"), Value::Null);
    let ready = root("required", json!("ready"), Value::Null);
    assert!(told(prompt.clone(), Place::Here, helper()).ends_with(again));
    assert!(told(prompt, SERVER, Way::Stream(Password::Needed)).ends_with(again));
    assert!(told(ready.clone(), Place::Here, helper()).ends_with(later));
    assert!(told(ready, SERVER, Way::Stream(Password::NotNeeded)).ends_with(later));
    assert!(told(Value::Null, Place::Here, helper()).ends_with(later));
}

#[test]
fn a_used_password_is_not_asked_for_again_at_once() {
    let data = json!({"schemaVersion":1,"refusals":[
        {"source":"host","code":"root-authorization-unavailable","text":"t"}]});
    let refused = || NativeError {
        refusals: veranda_lib::refusals::parse(&data).ok(),
        ..NativeError::new("owner_request_failed", "Fixed text.")
    };
    let known = Known::default();
    let told = |outcome, given| ended(&outcome, "atlas.example", &known, given).unwrap();
    let used = told(Outcome::Unknown(refused()), true);
    assert!(used.text.starts_with("The password was used"));
    assert!(used.text.contains("unknown") && used.text.contains("read the current state"));
    assert_eq!((used.next, used.next.label()), (Next::Refresh, "Refresh"));
    let none = told(Outcome::Unknown(refused()), false);
    assert_eq!(none.next, Next::EnterPassword);
}

#[test]
fn a_dialog_of_a_server_ends_with_its_stream() {
    let start = Instant::now();
    let (mut queue, answers) = filled(&[10, 20]);
    let lost = queue.lose(&Key::Question(10), start).unwrap();
    assert_eq!(
        lost.text,
        "The connection to the server was lost. Nothing was changed."
    );
    assert_eq!(answers.try_recv(), Ok((10, None)));
    assert_eq!(queue.lose(&Key::Question(10), start), None);
    let late = start + Duration::from_secs(25);
    assert_eq!(queue.lose(&Key::Question(20), late), Some(plan_expired()));
    assert_eq!(shown(&queue), None);
}
