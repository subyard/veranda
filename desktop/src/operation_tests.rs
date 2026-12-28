use super::*;
use crate::task::Place;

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
    Operation::planning(1, scope, "stop".into(), vec![], task)
}
fn reviewing() -> Operation<&'static str> {
    let mut op = operation();
    op.phase = Phase::Review;
    op.plan = Some("plan-1");
    op.operation_id = Some("operation-1".into());
    op
}
fn buttons<P>(op: &Operation<P>) -> Vec<Button> {
    let bar = op.bar().expect("the bar is there");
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
    assert_eq!(op.bar(), None, "the saved note has its own line");
    assert!(!op.terminal("operation-1", "completed", None));
    assert_eq!(op.outcome, Some(Outcome::Unknown));
    assert!(op.take_review().is_none());
}

#[test]
fn execute_is_decided_before_admission_and_consumes_the_review() {
    let mut op = reviewing();
    assert_eq!(op.executable_review(), Some(&"plan-1"));
    assert_eq!(op.take_review(), Some("plan-1"));
    assert_eq!(op.phase, Phase::Starting);
    assert!(op.executable_review().is_none());

    let mut op = reviewing();
    op.phase = Phase::Planning;
    assert!(op.request_discard().is_none());
    op.phase = Phase::Review;
    assert!(op.pending_discard());
    assert!(op.executable_review().is_none() && op.take_review().is_none());
    assert_eq!(op.phase, Phase::Review);
}

#[test]
fn a_plan_whose_time_is_over_is_never_executed() {
    let mut op = reviewing();
    assert!(op.expire() && !op.expire());
    assert!(op.executable_review().is_none() && op.take_review().is_none());
    assert_eq!(buttons(&op), [Button::ReviewAgain, Button::Discard]);
    let mut op = reviewing();
    op.phase = Phase::Running;
    assert!(!op.expire() && !op.expired);
}

#[test]
fn only_a_review_ends_with_its_session() {
    let mut op = reviewing();
    assert!(!op.withdraw_review(|_| false));
    assert_eq!(op.executable_review(), Some(&"plan-1"));
    assert!(op.withdraw_review(|_| true));
    assert_eq!(op.outcome, Some(Outcome::ReviewEnded));
    assert!(op.plan.is_none() && !op.busy());
    assert_eq!(buttons(&op), [Button::ReviewAgain, Button::Dismiss]);

    for phase in [
        Phase::Planning,
        Phase::Starting,
        Phase::Running,
        Phase::Cancelling,
        Phase::Discarding,
        Phase::Finished,
    ] {
        let mut op = reviewing();
        op.phase = phase;
        assert!(!op.withdraw_review(|_| true));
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
        assert_eq!(op.take_review(), Some("plan-1"));
        assert!(op.take_review().is_none());
        for _ in 0..2 {
            op.execution_not_submitted(&NativeError::new(code, "Try again."));
            assert_eq!(op.phase, Phase::Review);
            assert_eq!(op.operation_id.as_deref(), Some("operation-1"));
            assert_eq!(op.executable_review(), Some(&"plan-1"));
            assert_eq!(op.request_discard(), Some(&"plan-1"));
            let bar = op.bar().unwrap();
            assert!(bar.detail.starts_with("Nothing was started") && bar.detail.contains(code));
            assert_eq!(buttons(&op), [Button::Review, Button::Discard]);
            assert_eq!(op.take_review(), Some("plan-1"));
            assert!(op.note.is_none() && op.take_review().is_none());
        }
        op.execution_started("operation-1".into());
        assert!(op.take_review().is_none() && op.plan.is_none());
        assert_eq!(op.phase, Phase::Running);
        assert_eq!(op.cancel_target(), Some("operation-1"));
    }
}

#[test]
fn nonretryable_nonstart_finishes_and_drops_the_review() {
    for code in ["plan_stale", "connection_changed", "desktop_state_changed"] {
        let mut op = reviewing();
        assert!(op.take_review().is_some());
        op.execution_not_submitted(&NativeError::new(code, "Prepare a new plan."));
        assert_eq!(op.phase, Phase::Finished);
        assert!(op.plan.is_none() && op.take_review().is_none());
        assert_eq!(op.failure().unwrap().code, code);
        assert_eq!(op.bar().unwrap().detail, "Nothing was sent to the host.");
    }
}

#[test]
fn refused_deferred_discard_returns_to_an_ordinary_review() {
    let mut op = reviewing();
    op.phase = Phase::Planning;
    assert!(op.request_discard().is_none());
    op.phase = Phase::Review;
    assert!(op.pending_discard());
    assert_eq!(op.request_discard(), Some(&"plan-1"));
    op.discard_refused();
    assert_eq!(op.bar().unwrap().detail, BUSY_DISCARD);
    assert!(!op.pending_discard());
    assert_eq!(op.executable_review(), Some(&"plan-1"));
    assert_eq!(op.request_discard(), Some(&"plan-1"));
    op.discard_admitted();
    assert_eq!((op.phase, op.bar()), (Phase::Discarding, None));
    assert!(op.plan.is_none() && !op.discard_requested);
    assert!(op.executable_review().is_none());
}

#[test]
fn cancellation_targets_only_a_running_operation_and_reports_refusal() {
    let mut op = reviewing();
    assert!(op.cancel_target().is_none() && !op.submitted());
    assert!(op.take_review().is_some());
    assert!(op.cancel_target().is_none() && op.submitted());
    op.phase = Phase::Running;
    op.cancel_refused();
    assert_eq!(
        (op.phase, op.bar().unwrap().detail.as_str()),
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
    assert!(op
        .bar()
        .unwrap()
        .detail
        .contains("runs on. (request_capacity)"));
    assert_eq!(op.cancel_target(), Some("operation-1"));
    // The session that runs it may not be able to.
    op.cancellation = Some("Needs an update.".into());
    let bar = op.bar().unwrap();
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
    assert_eq!(causes(&error), [("Subyard refused it.".to_owned(), None)]);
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
        !shown.is_empty() && !format!("{shown:?}").contains("yard -Y"),
        "{shown:?}"
    );
    assert_eq!(buttons(&op), [Button::Details, Button::Dismiss]);
}

#[test]
fn unknown_outcomes_have_one_line_of_their_own() {
    assert_eq!(unknown_bar(&[]), None);
    let titles = ["Stop yard web on atlas".to_owned(), "Start yard".into()];
    let bar = unknown_bar(&titles[..1]).unwrap();
    assert_eq!(bar.title, "Outcome unknown: Stop yard web on atlas");
    let bar = unknown_bar(&titles).unwrap();
    assert_eq!(bar.title, "Outcome unknown of 2 operations");
    assert_eq!(
        bar.buttons,
        [(Button::Details, None), (Button::Refresh, None)]
    );
}

#[test]
fn the_password_is_promised_only_as_far_as_the_plan_says() {
    let privilege = |root: &str, authorization: Option<&str>| Privilege {
        root: root.into(),
        authorization: authorization.map(RootAuthorization::from),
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
