use super::*;
use crate::task::Place;
use serde_json::{json, Value};
use std::sync::LazyLock;
use std::time::Duration;

/// The clock of these tests stands still: a plan arrives at 0 and is valid until 60.
fn at(second: u64) -> Instant {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    *START + Duration::from_secs(second)
}
fn key() -> StateKey {
    StateKey {
        connection: None,
        host: "atlas".into(),
        yard: Some(veranda_lib::local_fleet::YardKey::Name("web".into())),
    }
}
fn operation<P>() -> Operation<P> {
    let scope = Scope {
        connection: None,
        yard: Some("web".into()),
    };
    let place = Place {
        host: "atlas",
        yard: Some("web"),
        new: false,
    };
    let task = Task::new("stop", &[], place);
    let ask = Ask {
        request: 1,
        scope,
        key: key(),
        from: (1, Some(key())),
        command: "stop".into(),
        arguments: vec![],
    };
    Operation::planning(ask, task)
}
fn reviewing() -> Operation<&'static str> {
    let mut op = operation();
    op.phase = Phase::Review;
    op.plan = Some("plan-1");
    op.operation_id = Some("operation-1".into());
    op.deadline = Some(at(60));
    op
}
/// Confirms the plan in time, as the window does when the worker takes it.
fn confirm(op: &mut Operation<&'static str>) -> Option<&'static str> {
    let plan = op.executable(at(1)).copied()?;
    op.admitted("10:00".into());
    Some(plan)
}
fn buttons<P>(op: &Operation<P>) -> Vec<Button> {
    let bar = op.bar(false).expect("the bar is there");
    bar.buttons.iter().map(|(button, _)| *button).collect()
}

#[test]
fn late_results_and_interrupted_operations_never_become_success() {
    let mut op: Operation = operation();
    op.operation_id = Some("operation-1".into());
    op.phase = Phase::Running;
    assert!(!op.terminal("operation-2", "completed", None));
    assert!(!op.terminal("operation-1", "running", None));
    assert!(op.terminal("operation-1", "unknown", None));
    assert_eq!(
        (op.phase, &op.outcome),
        (Phase::Finished, &Some(Outcome::Unknown))
    );
    assert_eq!(op.bar(false), None, "the saved note has its own line");
    assert!(!op.terminal("operation-1", "completed", None));
    assert_eq!(op.outcome, Some(Outcome::Unknown));
    assert!(op.executable(at(1)).is_none());
}

#[test]
fn execute_is_decided_once_and_consumes_the_review() {
    let mut op = reviewing();
    assert_eq!(confirm(&mut op), Some("plan-1"));
    assert_eq!((op.phase, &*op.confirmed), (Phase::Starting, "10:00"));
    assert_eq!(confirm(&mut op), None);

    let mut op = reviewing();
    op.phase = Phase::Planning;
    assert!(op.request_discard().is_none() && op.cancel_planning());
    op.phase = Phase::Review;
    assert!(op.pending_discard());
    assert_eq!(confirm(&mut op), None);
    assert_eq!(op.phase, Phase::Review);
}

#[test]
fn the_time_of_a_plan_ends_its_review_and_nothing_else() {
    let refused = NativeError::new("connection_store_busy", "Try again.");
    let mut op = reviewing();
    assert!(!op.settle(at(59), |_| false));
    assert_eq!(op.executable(at(59)), Some(&"plan-1"));
    // Admission asks no clock again, and what was sent has no time of its own.
    op.admitted("10:00".into());
    assert!(!op.settle(at(61), |_| true));
    assert_eq!(op.phase, Phase::Starting);
    // It turns out not to be sent: in time the same review goes on, later it is over.
    op.execution_not_submitted(&refused);
    assert_eq!(op.phase, Phase::Review);
    assert!(op.note.is_some());
    assert_eq!(op.executable(at(59)), Some(&"plan-1"));
    op.admitted("10:01".into());
    op.execution_not_submitted(&refused);
    assert!(op.executable(at(60)).is_none());
    assert_eq!((op.phase, &op.note), (Phase::Expired, &None));

    // It stays on the screen, but nothing brings it back.
    assert_eq!(buttons(&op), [Button::ReviewAgain, Button::Discard]);
    assert!(op.reviewing() && !op.busy() && op.plan.is_some());
    assert!(op.executable(at(1)).is_none());
    assert!(!op.settle(at(1), |_| true) && op.phase == Phase::Expired);
}

#[test]
fn an_event_moves_only_the_request_and_the_phase_that_it_is_about() {
    let phases = [
        Phase::Planning,
        Phase::Review,
        Phase::Expired,
        Phase::Starting,
        Phase::Running,
        Phase::Cancelling,
        Phase::Discarding,
        Phase::Finished,
    ];
    let in_phase = |phase| {
        let mut op = reviewing();
        op.phase = phase;
        op
    };
    for phase in phases {
        for asked in phases {
            assert_eq!(in_phase(phase).awaits(1, asked), phase == asked);
            assert!(!in_phase(phase).awaits(2, asked), "another request");
        }
        let review = phase == Phase::Review;
        let mut op = in_phase(phase);
        assert_eq!(op.executable(at(1)).is_some(), review, "{phase:?}");
        assert_eq!(op.phase, phase);
        assert_eq!(op.settle(at(60), |_| false), review, "{phase:?}");
        assert_eq!(op.phase, if review { Phase::Expired } else { phase });

        // The user closed the dialog: a plan under review is discarded at the host, one whose
        // time is over is only dropped, and the dialog of another request never counts.
        let mut op = in_phase(phase);
        assert_eq!(op.reviews(1), review || phase == Phase::Expired);
        assert!(!op.reviews(2));
        assert_eq!(op.request_discard().is_some(), review, "{phase:?}");
    }
}

#[test]
fn only_the_user_discards_a_plan_by_closing_its_dialog() {
    // Closing tells of itself at once, or after another review took the place of the first one.
    for late in [false, true] {
        let mut showing = Showing::default();
        assert!(showing.show(1) && showing.open());
        assert!(showing.leave() && !showing.open());
        if late {
            assert!(!showing.show(2), "it has to leave the screen first");
            assert_eq!(showing.closed(), Closed::Again);
        } else {
            assert_eq!(showing.closed(), Closed::ByProgram);
        }
        assert!(showing.show(2));
        assert_eq!(showing.closed(), Closed::ByUser(2));
        assert!(!showing.leave(), "there is nothing left to close");
        assert_eq!(showing.closed(), Closed::ByProgram);
    }
}

fn step(decision: &str, consequence: &str) -> Value {
    json!({"id": decision, "target": "yard web", "observed": "a", "desired": "b",
        "decision": decision, "verify": "read it", "consequence": consequence})
}
/// Marked as the words of Subyard.
fn words(texts: &[&str]) -> Vec<String> {
    let texts = texts.iter();
    texts
        .map(|text| format!("Subyard says: “{text}”"))
        .collect()
}
fn judged(confirmation: &str, plan: Value) -> Judgement {
    judged_with(confirmation, plan, false)
}
fn judged_with(confirmation: &str, plan: Value, advanced: bool) -> Judgement {
    let assessment = serde_json::from_value(plan["assessment"].clone()).unwrap();
    let request = serde_json::from_value(plan["confirmationRequest"].clone()).unwrap();
    let steps: Vec<_> = serde_json::from_value(plan["steps"].clone()).unwrap();
    let consequences: Option<Vec<_>> =
        serde_json::from_value(plan["consequences"].clone()).unwrap();
    let assessment: Option<PlanAssessment> = assessment;
    let request: Option<ConfirmationRequest> = request;
    judge(
        &operation::<()>().task,
        &Told {
            target: "local-owner",
            confirmation,
            consequences: &consequences.unwrap_or_default(),
            assessment: assessment.as_ref(),
            request: request.as_ref(),
            steps: &steps,
            digest: "abc",
        },
        advanced,
    )
}

#[test]
fn a_plan_that_changes_nothing_says_so_and_a_skipped_step_promises_nothing() {
    let nothing = "Nothing changes: everything is already as this plan wants it.";
    let assessment = |changed: bool| json!({"action": "stop", "effect": "mutation", "changed": changed, "recovery": "not-needed"});
    let skipped = json!([step("skip", "The yard stops.")]);
    for plan in [
        json!({"steps": skipped, "assessment": assessment(false)}),
        json!({"steps": skipped}),
    ] {
        let shown = judged("never", plan);
        assert_eq!(shown.consequences, [nothing]);
        assert_eq!(shown.changes, "nothing");
        assert!(shown.said.contains(&(
            "Confirmation".into(),
            "The host does not ask for one.".into()
        )));
    }
    let mixed = json!([
        step("skip", "The yard stops."),
        step("conditional", "A link is made."),
        step("apply", "A file is written.")
    ]);
    // A step that is carried out goes before a word that denies it.
    for changed in [true, false] {
        let shown = judged(
            "prompt-default-yes",
            json!({"steps": mixed, "assessment": assessment(changed)}),
        );
        assert_eq!(
            shown.consequences,
            [
                "Only if it is needed: Subyard says: “A link is made.”",
                "Subyard says: “A file is written.”"
            ]
        );
        assert_eq!(shown.changes, "this yard");
    }
}

#[test]
fn everything_that_the_host_says_about_a_plan_is_shown_once() {
    let plan = json!({
        "steps": [step("apply", "Stops it.")],
        "consequences": ["Stops it."],
        "assessment": {"action": "stop", "effect": "mutation", "changed": true,
            "recovery": "reversible", "impacts": ["yard-runtime"],
            "consequences": ["Stops it.", "Work that runs there ends."]},
        "confirmationRequest": {"summary": "Stop the yard", "default": "yes",
            "consequences": ["Sessions are closed."]},
    });
    let shown = judged("prompt-default-yes", plan.clone());
    assert_eq!(
        shown.consequences,
        words(&[
            "Stops it.",
            "Work that runs there ends.",
            "Sessions are closed."
        ])
    );
    let yes = "Yes. To go back, start it again.";
    assert_eq!(shown.undo.as_deref(), Some(yes));
    assert!(!shown.guarded && shown.warnings.is_empty());
    let said: Vec<_> = shown.said.iter().map(|(_, text)| text.as_str()).collect();
    let plain = [
        "The host asks for one and suggests: yes.",
        "Subyard says: “Stop the yard”",
    ];
    assert_eq!(said, plain);
    // Advanced details stand beside that.
    let advanced = judged_with("prompt-default-yes", plan.clone(), true);
    assert_eq!(advanced.consequences, shown.consequences);
    let said: Vec<_> = advanced
        .said
        .iter()
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(said[..2], plain);
    assert_eq!(
        said[2..],
        [
            "atlas (local-owner)",
            "mutation, reversible, yard-runtime",
            "Stops it.\nWork that runs there ends.\nSessions are closed.",
            "abc"
        ]
    );

    // Either place can ask for a deliberate decision, and what is not known gets a warning.
    let changed = |path: &str, value: &str| {
        let mut plan = plan.clone();
        *plan.pointer_mut(path).unwrap() = value.into();
        judged("prompt-default-yes", plan)
    };
    let deliberate = "The host asks to decide this deliberately.";
    for shown in [
        judged("prompt-default-no", plan.clone()),
        changed("/confirmationRequest/default", "no"),
    ] {
        assert!(shown.guarded && shown.warnings == [deliberate]);
    }
    assert!(changed("/assessment/effect", "destruction").guarded);
    for recovery in ["irreversible", "later"] {
        let shown = changed("/assessment/recovery", recovery);
        assert!(shown.guarded && shown.warnings.len() == 1);
    }
    let silent = json!({"steps": [step("apply", "Stops it.")]});
    let unsure = ["Subyard does not say whether this can be undone."];
    for policy in ["prompt-default-yes", "unknown"] {
        let shown = judged(policy, silent.clone());
        assert!(shown.guarded && shown.undo.as_deref() == Some("Subyard does not say."));
        assert_eq!(shown.warnings, unsure);
    }
    // A policy does not stand in for the rest of an assessment that is there.
    let mut unknown = plan.clone();
    unknown["assessment"]["recovery"] = "later".into();
    assert_eq!(judged("never", unknown).warnings, unsure);
}

/// Shaped like the plan of a host for the start of a yard: nothing to confirm, no assessment.
#[test]
fn two_things_that_read_alike_stay_two() {
    let text = |id: u32| {
        format!("Install or upgrade Incus, initialize storage and grant the operator native socket access; storage pool default; operator UID {id}")
    };
    let steps = [text(1000), text(1001), text(1000)].map(|text| step("apply", &text));
    let shown = judged("prompt", json!({"steps": steps}));
    assert_eq!(shown.consequences.len(), 2);
    assert!(shown.consequences[0].contains("The account with number 1000"));
    assert!(shown.consequences[1].contains("The account with number 1001"));
}

#[test]
fn a_plan_that_needs_no_confirmation_gets_no_warning() {
    let consequences = [
        "The yard uses memory and processor time",
        "Its services start",
        "Its ports open on this host",
    ];
    let plan = json!({
        "steps": [step("apply", "The yard runs")],
        "consequences": consequences,
    });
    let shown = judged("never", plan);
    assert_eq!(shown.undo, None);
    assert!(shown.warnings.is_empty() && !shown.guarded);
    assert_eq!(shown.consequences, words(&consequences));
    assert_eq!(shown.changes, "this yard");
}

#[test]
fn only_a_review_ends_with_its_session() {
    let mut op = reviewing();
    assert!(!op.settle(at(1), |_| false));
    assert_eq!(op.executable(at(1)), Some(&"plan-1"));
    assert!(op.settle(at(1), |_| true));
    assert_eq!(op.outcome, Some(Outcome::ReviewEnded));
    assert!(op.plan.is_none() && !op.busy());
    assert_eq!(buttons(&op), [Button::ReviewAgain, Button::Dismiss]);

    for phase in [
        Phase::Planning,
        Phase::Expired,
        Phase::Starting,
        Phase::Running,
        Phase::Cancelling,
        Phase::Discarding,
        Phase::Finished,
    ] {
        let mut op = reviewing();
        op.phase = phase;
        assert!(!op.settle(at(1), |_| true));
        assert_eq!(
            (op.phase, op.plan, op.outcome),
            (phase, Some("plan-1"), None)
        );
    }
}

#[test]
fn retryable_nonstart_restores_the_same_review_and_admits_only_one_retry() {
    for code in ["connection_store_busy", "connection_store_io"] {
        let mut op = reviewing();
        assert_eq!(confirm(&mut op), Some("plan-1"));
        assert!(confirm(&mut op).is_none());
        for _ in 0..2 {
            op.execution_not_submitted(&NativeError::new(code, "Try again."));
            assert_eq!(op.phase, Phase::Review);
            assert_eq!(op.operation_id.as_deref(), Some("operation-1"));
            assert_eq!(op.executable(at(1)), Some(&"plan-1"));
            assert_eq!(op.request_discard(), Some(&"plan-1"));
            let bar = op.bar(false).unwrap();
            assert!(bar.detail.starts_with("Nothing was started") && !bar.detail.contains(code));
            assert!(op.bar(true).unwrap().detail.ends_with(&format!("({code})")));
            assert_eq!(buttons(&op), [Button::Review, Button::Discard]);
            assert_eq!(confirm(&mut op), Some("plan-1"));
            assert!(op.note.is_none() && confirm(&mut op).is_none());
        }
        op.execution_started("operation-1".into());
        assert!(confirm(&mut op).is_none() && op.plan.is_none());
        assert_eq!(op.phase, Phase::Running);
        assert_eq!(op.cancel_target(), Some("operation-1"));
    }
}

#[test]
fn nonretryable_nonstart_finishes_and_drops_the_review() {
    for code in ["plan_stale", "connection_changed", "desktop_state_changed"] {
        let mut op = reviewing();
        assert!(confirm(&mut op).is_some());
        op.execution_not_submitted(&NativeError::new(code, "Prepare a new plan."));
        assert_eq!(op.phase, Phase::Finished);
        assert!(op.plan.is_none() && confirm(&mut op).is_none());
        assert_eq!(op.failure().unwrap().code, code);
        assert_eq!(
            op.bar(false).unwrap().detail,
            "Nothing was sent to the host."
        );
    }
}

#[test]
fn refused_deferred_discard_returns_to_an_ordinary_review() {
    let mut op = reviewing();
    op.phase = Phase::Planning;
    assert!(op.cancel_planning());
    op.phase = Phase::Review;
    assert!(op.pending_discard() && !op.cancel_planning());
    assert_eq!(op.request_discard(), Some(&"plan-1"));
    op.discard_refused();
    assert_eq!(op.bar(false).unwrap().detail, BUSY_DISCARD);
    assert!(!op.pending_discard());
    assert_eq!(op.executable(at(1)), Some(&"plan-1"));
    assert_eq!(op.request_discard(), Some(&"plan-1"));
    op.discard_admitted();
    assert_eq!((op.phase, op.bar(false)), (Phase::Discarding, None));
    assert!(op.plan.is_none() && !op.discard_requested);
    assert!(op.executable(at(1)).is_none());
}

#[test]
fn cancellation_targets_only_a_running_operation_and_reports_refusal() {
    let mut op = reviewing();
    assert!(op.cancel_target().is_none() && !op.submitted());
    assert!(confirm(&mut op).is_some());
    assert!(op.cancel_target().is_none() && op.submitted());
    op.phase = Phase::Running;
    op.cancel_refused();
    assert_eq!(
        (op.phase, op.bar(false).unwrap().detail.as_str()),
        (Phase::Running, BUSY_CANCEL)
    );
    op.cancel_admitted();
    assert_eq!(op.phase, Phase::Cancelling);
    assert!(op.cancel_target().is_none() && op.submitted());
    op.cancel_answered(Ok(()));
    assert_eq!(op.phase, Phase::Cancelling);
    // A request that was not sent leaves an operation that can be cancelled again.
    op.cancel_answered(Err(NativeError::new("request_capacity", "Retry.")));
    assert_eq!(op.phase, Phase::Running);
    assert!(op.bar(false).unwrap().detail.ends_with("runs on."));
    let shown = op.bar(true).unwrap().detail;
    assert!(shown.ends_with("runs on. (request_capacity)"));
    assert_eq!(op.cancel_target(), Some("operation-1"));
    // The session that runs it may not be able to.
    op.cancellation = Some("Needs an update.".into());
    let bar = op.bar(false).unwrap();
    assert_eq!(
        bar.buttons[1],
        (Button::Cancel, Some("Needs an update.".into()))
    );
    op.cancel_admitted();
    assert!(op.terminal("operation-1", "cancelled", None));
    assert!(!op.submitted() && op.outcome == Some(Outcome::Cancelled));
}

#[test]
fn a_failure_says_what_was_reported_without_a_command() {
    let mut op = reviewing();
    op.phase = Phase::Running;
    let mut error = NativeError::new("precondition-blocked", "Subyard refused it.");
    let plain = causes(&error);
    assert_eq!(plain.rows, [("Subyard refused it.".to_owned(), None)]);
    assert_eq!(plain.missing, None);
    let refusal: serde_json::Value = serde_json::from_str(include_str!(
        "../../contract/yard-rpc/v1/fixtures/error-gate-refusal.json"
    ))
    .unwrap();
    error.refusals = veranda_lib::refusals::parse(&refusal["error"]["data"]).ok();
    assert!(
        error.detail().contains("yard "),
        "the command is for support"
    );
    assert!(op.terminal("operation-1", "failed", Some(&error)));
    let shown = causes(op.failure().unwrap());
    assert!(
        !shown.rows.is_empty() && !format!("{shown:?}").contains("yard -Y"),
        "{shown:?}"
    );
    assert_eq!(buttons(&op), [Button::Details, Button::Dismiss]);
}

#[test]
fn what_only_a_command_does_is_named_as_missing_and_nothing_else_is() {
    let with = |refusal: Value| {
        let mut error = NativeError::new("a", "b");
        let data = json!({"schemaVersion": 1, "refusals": [refusal]});
        error.refusals = veranda_lib::refusals::parse(&data).ok();
        causes(&error)
    };
    let action = json!({"verb": "migrate", "command": "yard migrate"});
    let shown = with(
        json!({"source": "config", "code": "x", "text": "HOST_LINKS is old", "action": action}),
    );
    assert_eq!(
        shown.rows,
        [("Subyard says: “HOST_LINKS is old”".to_owned(), None)]
    );
    assert!(shown.missing.is_some());
    let shown = with(
        json!({"source": "config", "code": "x", "text": "t", "next": "change SSH_PORT", "action": action}),
    );
    // What the command does is still missing in Veranda.
    let next = "What helps, as Subyard says: “change SSH_PORT”";
    assert_eq!(shown.rows[0].1.as_deref(), Some(next));
    assert!(shown.missing.is_some());
    let shown =
        with(json!({"source": "config", "code": "x", "text": "t", "next": "change SSH_PORT"}));
    assert_eq!(shown.rows[0].1.as_deref(), Some(next));
    assert_eq!(shown.missing, None);
    let shown = with(
        json!({"source": "host", "code": "root-authorization-unavailable",
        "text": "t", "next": "run yard init"}),
    );
    assert_eq!(
        shown.missing,
        Some("This needs administrator rights on the host, and Veranda cannot ask for the password yet.")
    );
    let shown = with(json!({"source": "config", "code": "x", "text": "t"}));
    assert_eq!((shown.rows[0].1.as_ref(), shown.missing), (None, None));
}

#[test]
fn steps_are_told_in_words_and_with_advanced_details_as_subyard_has_them() {
    let step = |decision: &str, id: &str, consequence: &str| {
        let step = json!({"id": id, "target": "yard web", "observed": "fingerprint:1", "desired": "b",
            "decision": decision, "verify": "read it", "consequence": consequence});
        Step::new(&serde_json::from_value(step).unwrap())
    };
    let plan = [
        step("apply", "init.host-id", "record owner HostID atlas"),
        step(
            "conditional",
            "init.runtime.a",
            "refresh installed profile runtime orca-runtime",
        ),
        step(
            "conditional",
            "init.runtime.b",
            "refresh installed profile runtime orca-runtime",
        ),
        step("skip", "config.set", "set SSH_PORT"),
    ];
    let own = |title: &str, text: &str| (title.to_owned(), text.to_owned());
    let parts = "Updates the installed part for Orca.";
    assert_eq!(
        steps(&plan, false),
        [
            own("Gives this host the lasting name atlas.", ""),
            own(parts, "Only if it is needed."),
            own("A step that is skipped", "It changes nothing."),
        ]
    );
    let shown = steps(&plan, true);
    assert_eq!(shown.len(), plan.len());
    assert_eq!(shown[1].0, parts);
    assert_eq!(
        shown[1].1,
        "Only if it is needed.\ninit.runtime.a · conditional · yard web\nfingerprint:1 → b\nrefresh installed profile runtime orca-runtime\nVerify: read it"
    );
}

#[test]
fn unknown_outcomes_have_one_line_of_their_own() {
    assert_eq!(unknown_bar(&[], None), None);
    let titles = ["Stop yard web on atlas".to_owned(), "Start yard".into()];
    let bar = unknown_bar(&titles[..1], None).unwrap();
    assert_eq!(bar.title, "Outcome unknown: Stop yard web on atlas");
    let bar = unknown_bar(&titles, None).unwrap();
    assert_eq!(bar.title, "Outcome unknown of 2 operations");
    assert_eq!(
        bar.buttons,
        [(Button::Details, None), (Button::Refresh, None)]
    );
    let bar = unknown_bar(&titles, Some("It was removed.")).unwrap();
    assert_eq!(bar.detail, "Nothing was repeated. It was removed.");
    assert_eq!(
        bar.buttons[1],
        (Button::Refresh, Some("It was removed.".into()))
    );
}

#[test]
fn the_password_is_promised_only_as_far_as_the_plan_says() {
    let privilege = |root: &str, authorization: Option<&str>| Privilege {
        root: root.into(),
        authorization: authorization.map(RootAuthorization::from),
        reason: None,
        steps: vec![],
    };
    for (plan, text) in [
        (None, "may be asked"),
        (Some(privilege("none", None)), "not needed"),
        (Some(privilege("required", Some("prompt"))), "needed"),
        (
            Some(privilege("conditional", Some("prompt"))),
            "may be asked",
        ),
        (Some(privilege("later", None)), "may be asked"),
        (
            Some(privilege("required", Some("ready"))),
            "not asked: atlas gives administrator rights without one",
        ),
        (
            Some(privilege("required", Some("unavailable"))),
            "needed, but atlas has no way to ask for it",
        ),
    ] {
        assert_eq!(password(plan.as_ref(), "atlas"), text);
    }
}

#[test]
fn a_planning_that_takes_long_says_so_and_can_be_cancelled_the_whole_time() {
    let mut op = reviewing();
    op.phase = Phase::Planning;
    let first = op.bar(false).unwrap();
    assert_eq!(first.buttons, [(Button::Cancel, None)]);
    assert!(!op.takes_long(op.request + 1), "another request");
    assert_eq!(op.bar(false).unwrap(), first);
    assert!(op.takes_long(op.request));
    let long = op.bar(false).unwrap();
    assert!(long.detail.contains("can take a minute"));
    assert_eq!(long.buttons, first.buttons);
    assert!(op.cancel_planning());
    let bar = op.bar(false).unwrap();
    assert!(bar.title.starts_with("Cancelling: "));
    assert_eq!(bar.buttons, [(Button::Cancel, Some(String::new()))]);

    // A timer that comes after the plan changes nothing.
    let mut op = reviewing();
    let bar = op.bar(false);
    assert!(!op.takes_long(op.request) && op.bar(false) == bar);
}
