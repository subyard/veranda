use super::*;
use serde_json::{json, Value};
use std::time::Duration;
use veranda_lib::local_fleet::NativeError;
use veranda_lib::protected::{Outcome, Password};

const SERVER: Place = Place::Server("atlas.example");
const NO_OBSTACLE: Obstacle = Obstacle {
    helper: None,
    started_over_ssh: false,
};

fn step(id: &str, decision: &str, desired: &str) -> Step {
    serde_json::from_value(json!({
        "id":id, "target":"host", "observed":"absent", "desired":desired, "decision":decision,
        "verify":"read it", "consequence":format!("start Incus instance {id} in project x")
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
fn a_plan_without_root_needs_no_password_and_a_silent_one_may() {
    let none = here(json!({"root":"none","steps":["init.stage.b"]}));
    let told = Notice {
        text: "Not needed.".into(),
        asked_for: vec![],
        steps: vec![],
        restart: None,
        obstacle: None,
    };
    assert_eq!(none, told);
    // Some commands use root although their plan does not say so.
    let later = "The operation then stops, and you can enter it for a new plan.";
    let helper = |problem| Way::Helper(over(problem));
    for (place, way, rest) in [
        (
            Place::Here,
            Way::Helper(NO_OBSTACLE),
            ". Veranda asks for it while the operation runs.",
        ),
        (
            Place::Here,
            helper(Problem::Missing),
            ", but Veranda cannot ask for it. The part of Veranda",
        ),
        (
            Place::Here,
            helper(Problem::OtherVersion),
            ", but Veranda cannot ask for it. Veranda was updated",
        ),
        (SERVER, Way::Refusal, &format!(". {later}")),
        (
            SERVER,
            Way::Closed("This server is too old.".into()),
            ", but Veranda cannot send it. This server is too old.",
        ),
    ] {
        let notice = noticed(Value::Null, place, way);
        let expected = format!("May be needed{rest}");
        assert!(notice.text.starts_with(&expected), "{}", notice.text);
        assert_eq!((notice.steps.len(), notice.obstacle), (0, None));
    }
}
fn over(helper: Problem) -> Obstacle {
    Obstacle {
        helper: Some(helper),
        started_over_ssh: false,
    }
}

#[test]
fn the_review_tells_whether_the_password_is_asked_and_for_which_steps() {
    let asks = "Veranda asks for it while the operation runs. It is for:\n• Starts “init.stage.b” in the project “x” of Incus.";
    let ready = "Not asked: this computer gives administrator rights without it.";
    for (use_, authorization, text) in [
        ("required", "ready", ready.into()),
        ("conditional", "ready", ready.into()),
        ("required", "prompt", format!("Needed. {asks}")),
        ("conditional", "prompt", format!("May be needed. {asks}")),
        // Of a newer Subyard.
        ("later", "prompt", format!("May be needed. {asks}")),
        ("required", "later", format!("Needed. {asks}")),
    ] {
        let notice = here(root(use_, json!(authorization), Value::Null));
        assert_eq!(notice.fact(&[]), text, "{use_} {authorization}");
        assert_eq!(notice.steps, ["init.stage.b"], "only steps of the plan");
        assert_eq!(notice.obstacle, None);
    }
    let unnamed = here(json!({"root":"required","authorization":"prompt","steps":["of-no-step"]}));
    assert!(unnamed.steps.is_empty());
    assert!(unnamed.text.ends_with("while the operation runs."));
    // A long list does not hide the rest of the review.
    let steps: Vec<_> = (0..6)
        .map(|number| step(&format!("step-{number}"), "apply", "present"))
        .collect();
    let ids: Vec<_> = steps.iter().map(Step::id).collect();
    let privilege = json!({"root":"required","authorization":"prompt","steps":ids});
    let privilege: Privilege = serde_json::from_value(privilege).unwrap();
    let way = Way::Helper(NO_OBSTACLE);
    let long = Notice::new(Some(&privilege), &steps, Place::Here, &way);
    let line = long.fact(&[]);
    assert!(line.ends_with(
        "• Starts “step-2” in the project “x” of Incus.\n• 3 more, marked in the details"
    ));
    assert_eq!(long.steps.len(), 6);
    // What the plan says already is marked there and not repeated.
    let told = |numbers: &[usize]| -> Vec<_> {
        let of_step = |number: &usize| Consequence {
            text: format!("Sentence {number}"),
            steps: vec![format!("step-{number}")],
            of_steps: true,
        };
        numbers.iter().map(of_step).collect()
    };
    let line = long.fact(&told(&[0, 1, 2, 3, 4, 9]));
    assert!(line.ends_with("What needs it is marked below. It is also for:\n• Starts “step-5” in the project “x” of Incus."));
    let line = long.fact(&told(&[0, 1, 2, 3, 4, 5]));
    assert!(line.ends_with("while the operation runs. What needs it is marked below."));
    let marks = told(&[5, 9]);
    assert_eq!(long.mark(&marks[0]), "Needs administrator rights.");
    assert_eq!(long.mark(&marks[1]), "");
}

#[test]
fn a_review_that_cannot_get_the_rights_names_the_cause() {
    let unavailable = |use_: &str, reason: &str| root(use_, json!("unavailable"), json!(reason));
    let over_ssh = Obstacle {
        helper: Some(Problem::Missing),
        started_over_ssh: true,
    };
    let no_tool = "This computer has no sudo";
    let restart = "Restart Veranda and plan again.";
    for (reason, obstacle, part) in [
        ("no-sudo", NO_OBSTACLE, no_tool),
        ("no-helper", over_ssh, "Veranda was started over SSH"),
        ("no-helper", over(Problem::Missing), "Reinstall Veranda."),
        ("no-helper", over(Problem::Unsafe), "Reinstall Veranda."),
        ("unsafe-helper", NO_OBSTACLE, "Reinstall Veranda."),
        ("no-helper", over(Problem::NoSocket), restart),
        ("no-helper", NO_OBSTACLE, restart),
    ] {
        let told = |use_| {
            noticed(
                unavailable(use_, reason),
                Place::Here,
                Way::Helper(obstacle),
            )
        };
        let required = told("required");
        assert!(required.text.starts_with("Needed, but "), "{required:?}");
        assert!(required.obstacle.unwrap().contains(part), "{reason}");
        let conditional = told("conditional");
        assert!(conditional.text.starts_with("May be needed, but "));
        assert!(conditional.text.contains(part), "{conditional:?}");
        assert_eq!(conditional.obstacle, None, "{reason}");
    }
    // A reason of a newer Subyard is not explained and refuses nothing.
    let newer = here(unavailable("required", "later"));
    assert!(newer.text.starts_with("Needed. "));
    assert_eq!(newer.obstacle, None);
}

#[test]
fn a_server_is_asked_after_the_confirmation_and_once() {
    let unavailable = |reason: &str| root("required", json!("unavailable"), json!(reason));
    let asks = "Veranda asks for it after you confirm and sends it to atlas.example once";
    let needed = Way::Stream(Password::Needed);
    let needed = noticed(unavailable("no-helper"), SERVER, needed);
    let list = " It is for:\n• Starts “init.stage.b” in the project “x” of Incus.";
    assert_eq!(needed.fact(&[]), format!("Needed. {asks}.{list}"));
    assert_eq!((needed.steps.len(), needed.obstacle), (1, None));
    // A plan that says nothing about root, too: the user can decide.
    for (privilege, end) in [
        (Value::Null, ""),
        (root("conditional", json!("prompt"), Value::Null), list),
    ] {
        let notice = noticed(privilege, SERVER, Way::Stream(Password::Optional));
        assert_eq!(notice.fact(&[]), format!("May be needed. {asks}.{end}"));
    }
    let not_asked = |privilege| noticed(privilege, SERVER, Way::Stream(Password::NotNeeded));
    for privilege in [
        Value::Null,
        root("required", json!("ready"), Value::Null),
        root("required", json!("prompt"), Value::Null),
    ] {
        assert!(not_asked(privilege).text.starts_with("Not asked: atlas"));
    }
    let without = not_asked(unavailable("no-sudo"));
    assert!(without.obstacle.unwrap().contains("atlas.example has no"));
    let older = "Needs Subyard 0.44.0 or newer. This server has 0.42.1.";
    let closed = |privilege| noticed(privilege, SERVER, Way::Closed(older.into()));
    assert_eq!(closed(unavailable("no-helper")).obstacle.unwrap(), older);
    let may = closed(root("conditional", json!("unavailable"), Value::Null));
    assert!(may.text.ends_with(older) && may.obstacle.is_none());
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
            "create yard web on this computer",
            &["set up the network", "add storage"],
        ),
        work(
            "two",
            "start yard api on this computer",
            &["set up the network"],
        ),
        work("three", "do something else", &["never shown"]),
    ];
    let dialog = Dialog::local(&question(&["one"], Asks::Password, false), &works);
    assert_eq!(
        dialog.intro,
        "To create yard web on this computer, Subyard needs administrator rights. With them it does this:"
    );
    assert_eq!(dialog.steps, ["set up the network", "add storage"]);
    assert_eq!(dialog.label, "Administrator password of this computer");
    assert_eq!((dialog.error, &dialog.question), (None, &None));
    let shared = Dialog::local(&question(&["one", "two"], Asks::Password, false), &works);
    assert_eq!(
        shared.intro,
        "To create yard web on this computer and to start yard api on this computer, Subyard needs administrator rights. With them it does this:"
    );
    assert_eq!(shared.steps.len(), 2, "each once");
    assert_eq!(shared.operations, ["one", "two"]);
    // The computer asks although the plan did not say so.
    let silent = [work("one", "update Subyard", &[])];
    let dialog = Dialog::local(&question(&["one"], Asks::Password, false), &silent);
    assert_eq!(
        dialog.intro,
        "To update Subyard, Subyard needs administrator rights on this computer."
    );
    let unknown = Dialog::local(&question(&["one"], Asks::Password, false), &[]);
    assert_eq!(
        unknown.intro,
        "Subyard needs administrator rights on this computer."
    );
}

#[test]
fn the_steps_have_the_sentences_of_the_plan_each_once_and_a_long_list_is_folded() {
    let step = |id: &str, decision: &str, consequence: Value| -> Step {
        serde_json::from_value(json!({
            "id":id, "target":"host", "observed":"absent", "desired":"file:/etc/raw",
            "decision":decision, "verify":"read it", "consequence":consequence
        }))
        .unwrap()
    };
    let steps = [
        step("a", "apply", json!("stop yard instance")),
        step("b", "apply", json!("stop yard instance")),
        step("c", "conditional", json!("start yard instance")),
        step("d", "apply", json!("write HOST_LINKS")),
        step("e", "apply", Value::Null),
        step("f", "skip", json!("never shown")),
        step("g", "apply", json!("not one of the administrator")),
    ];
    let privilege = json!({"root":"required","steps":["a","b","c","d","e","f"]});
    let privilege: Privilege = serde_json::from_value(privilege).unwrap();
    let carried = administrator_steps(Some(&privilege), &steps);
    assert_eq!(carried[0].ids, ["a", "b"]);
    let told: Vec<_> = carried.into_iter().map(|step| step.text).collect();
    assert_eq!(
        told,
        [
            "Stops the yard.",
            "Only if it is needed: Starts the yard.",
            "Subyard says: “write HOST_LINKS”",
            "A step that Subyard does not describe",
        ]
    );
    assert!(administrator_steps(None, &steps).is_empty());
    assert_eq!(folded(&told).1.len(), 0, "a fold of one saves nothing");
    let longer = [&told[..], &told[..1]].concat();
    let (first, more) = folded(&longer);
    assert_eq!((first.len(), more.len()), (3, 2));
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
    let text = dialog.question.as_deref();
    let marked = "This computer asks: “One-time password (OATH) for `tester':”";
    assert_eq!(text, Some(marked));
    assert_eq!(dialog.label, "Answer for this computer");
    assert_eq!(dialog.title, "Code needed");
    let titled = |asks| Dialog::local(&question(&["one"], asks, false), &[]).title;
    assert_eq!(
        titled(Asks::Other("Favourite colour?".into())),
        "Answer needed"
    );
    assert_eq!(titled(Asks::Password), "Administrator password needed");
    let empty = Dialog::local(&question(&["one"], Asks::Other("".into()), false), &[]);
    assert_eq!((empty.question, empty.label), (None, dialog.label));
    let server = Dialog::server(
        "atlas.example",
        &work("one", "create yard web on atlas.example", &["add storage"]),
        Instant::now(),
    );
    assert_eq!(
        server.intro,
        "To create yard web on atlas.example, Subyard needs administrator rights. With them it does this:"
    );
    assert_eq!(server.label, "Administrator password of atlas.example");
    assert_eq!(server.error, None);
    assert!(server.note.contains("goes to atlas.example") && server.note.contains("once"));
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
    assert!(queue.asks_for("operation-4") && !queue.asks_for("operation-5"));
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
        closed: Some("Needs Subyard 0.44.0 or newer. This server has 0.42.1.".into()),
        ..Known::default()
    };
    let again = Next::PlanAgain;
    let enter = Next::EnterPassword;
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
            "Needs Subyard 0.44.0",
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
        (Unavailable, SERVER, &older, "Needs Subyard 0.44.0", again),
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
        assert_eq!(told.next, button, "{refusal:?} {place}");
    }
    for (started, rest) in [(true, STAY_DONE), (false, UNCHANGED)] {
        let cancelled = dialog_cancelled(started);
        let text = format!("You cancelled the password dialog. {rest}");
        assert_eq!((cancelled.text, cancelled.next), (text, Next::PlanAgain));
    }
}

/// The end of a stream as the window hears of it.
fn told(outcome: Outcome, given: bool) -> Told {
    let (error, unchanged) = match outcome {
        Outcome::Done(_) => panic!("it is done"),
        Outcome::Unchanged(error) => (error, true),
        Outcome::Unknown(error) => (error, false),
    };
    ended(&error, unchanged, "atlas.example", &Known::default(), given)
}

#[test]
fn the_end_of_a_stream_says_whether_something_changed() {
    let refused = |code: &str| {
        let data = json!({"schemaVersion":1,"refusals":[{"source":"host","code":code,"text":"t","next":"run it"}]});
        let mut error = NativeError::new("owner_request_failed", "Fixed text.");
        error.refusals = veranda_lib::refusals::parse(&data).ok().map(Box::new);
        error
    };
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
        let unknown = matches!(outcome, Outcome::Unknown(_));
        let told = told(outcome, false);
        // After an unknown end the state of the server comes first.
        assert_eq!(told.next == Next::PlanAgain, !unknown, "{}", told.text);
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
    let way = || Way::Helper(now(Problem::OtherVersion));
    let notice = |use_| noticed(root(use_, json!("prompt"), Value::Null), Place::Here, way());
    let required = notice("required").obstacle.unwrap();
    assert!(required.contains("Restart Veranda"));
    let conditional = notice("conditional");
    assert!(conditional.text.contains("Restart Veranda"));
    assert_eq!(conditional.obstacle, None);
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
    let refused = || {
        let mut error = NativeError::new("owner_request_failed", "Fixed text.");
        error.refusals = veranda_lib::refusals::parse(&data).ok().map(Box::new);
        error
    };
    let used = told(Outcome::Unknown(refused()), true);
    assert!(used.text.starts_with("The password was used"));
    assert!(used.text.contains("unknown") && used.text.contains("read the current state"));
    assert_eq!(used.next, Next::Refresh);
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

#[test]
fn what_is_typed_is_kept_by_characters_and_shown_as_dots() {
    let mut typed = Typed::new(20);
    let shown = |typed: &Typed, plain: bool| {
        let shown = typed.shown(0..typed.count(), plain);
        let (zero, text) = shown.expose().split_last().unwrap();
        assert_eq!(*zero, 0);
        String::from_utf8(text.to_vec()).unwrap()
    };
    assert_eq!((shown(&typed, true).as_str(), typed.count()), ("", 0));
    assert_eq!(typed.insert(0, "grün"), Ok(()));
    assert_eq!(typed.insert(3, "€x"), Ok(()));
    assert_eq!(shown(&typed, true), "grü€xn");
    assert_eq!(shown(&typed, false), "●●●●●●");
    assert_eq!(typed.shown(2..4, true).expose(), "ü€\0".as_bytes());
    typed.remove(2, 5);
    assert_eq!(typed.secret().expose(), "grn".as_bytes());
    // Beyond the end, as GTK says "until the end".
    typed.remove(1, usize::MAX);
    assert_eq!(typed.insert(usize::MAX, "!"), Ok(()));
    assert_eq!(shown(&typed, true), "g!");
    typed.clear();
    assert!(typed.secret().is_empty() && typed.count() == 0);
}

#[test]
fn an_edit_that_is_too_long_changes_nothing() {
    let mut typed = Typed::new(8);
    assert_eq!(typed.insert(0, "123456789"), Err(0..0));
    assert_eq!(typed.insert(0, "abcü"), Ok(()));
    typed.edited();
    // Bytes count: these are four characters of the same number as fit.
    assert_eq!(typed.insert(4, "üüüü"), Err(4..4));
    assert_eq!(typed.insert(4, "xyz"), Ok(()));
    typed.edited();
    // GTK removes a selection before its replacement comes.
    typed.remove(1, 4);
    assert_eq!(typed.insert(1, "1234567"), Err(1..4));
    typed.edited();
    assert_eq!(typed.secret().expose(), "abcüxyz".as_bytes());
    // What an edit before this one removed does not come back.
    typed.remove(0, 2);
    typed.edited();
    assert_eq!(typed.insert(0, "123456789"), Err(0..0));
    assert_eq!(typed.secret().expose(), "cüxyz".as_bytes());
    typed.remove(0, 2);
    assert_eq!(typed.insert(0, "ab"), Ok(()));
    assert_eq!(typed.secret().expose(), b"abxyz");
}
