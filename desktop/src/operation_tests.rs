use super::*;
use crate::password::Carried;
use crate::result::Finding;
use crate::task::Place;
use serde_json::{json, Value};
use std::sync::LazyLock;
use std::time::Duration;
use veranda_lib::functions::{Function, Subyard};
use veranda_lib::protocol::ProjectMode;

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
        named: "atlas",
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
        enter: false,
        place: Asked::Object,
        take: false,
        basis: None,
        project: None,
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
            recovery: assessment.as_ref().map(|said| &said.recovery),
            own: OwnWords::default(),
            request: request.as_ref(),
            steps: &steps,
            digest: "abc",
        },
        advanced,
    )
}

fn texts(shown: &Judgement) -> Vec<&str> {
    let texts = shown.consequences.iter();
    texts.map(|told| told.text.as_str()).collect()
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
        assert_eq!(texts(&shown), [nothing]);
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
            texts(&shown),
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
        texts(&shown),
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
    assert!(shown.consequences[0]
        .text
        .contains("The account with number 1000"));
    assert!(shown.consequences[1]
        .text
        .contains("The account with number 1001"));
}

#[test]
fn a_sentence_is_marked_only_for_the_steps_that_need_administrator_rights() {
    let start = "start yard instance";
    let step = |id: &str, decision: &str| {
        json!({"id": id, "target": "yard", "observed": "a", "desired": "b", "decision": decision,
            "consequence": start, "verify": "read it"})
    };
    // The administrator steps are those with an ID that starts with "root".
    let marks = |steps: &[Value], consequences: &[&str]| {
        let plan = json!({"steps": steps, "consequences": consequences});
        let shown = judged("prompt-default-yes", plan);
        let ids = steps.iter().filter_map(|step| step["id"].as_str());
        let ids = ids.filter(|id| id.starts_with("root")).map(str::to_owned);
        let notice = Notice {
            text: "Needed.".into(),
            asked_for: vec![Carried {
                text: "Only if it is needed: Starts the yard.".into(),
                ids: ids.collect(),
            }],
            steps: vec![],
            restart: None,
            obstacle: None,
        };
        let rows = shown.consequences.iter();
        let rows: Vec<_> = rows
            .map(|told| (told.text.clone(), notice.mark(told)))
            .collect();
        (rows, notice.fact(&shown.consequences))
    };
    let row = |text: &str, mark: &'static str| (text.to_owned(), mark);
    let (plain, unsure) = ("Starts the yard.", "Only if it is needed: Starts the yard.");
    let needs = "Needs administrator rights.";
    let below = "Needed. What needs it is marked below.";

    let differ = [step("a", "apply"), step("root-b", "conditional")];
    let (rows, fact) = marks(&differ, &[]);
    assert_eq!(rows, [row(plain, ""), row(unsure, needs)]);
    assert_eq!(fact, below);
    // The host told the sentence for the whole plan, so only the list can tell which step.
    let (rows, fact) = marks(&differ, &[start]);
    assert_eq!(rows, [row(plain, "")]);
    assert_eq!(fact, format!("Needed. It is for:\n• {unsure}"));
    // A skipped step needs nothing, and the others all need the rights.
    let all = [
        step("root-a", "apply"),
        step("root-b", "conditional"),
        step("c", "skip"),
    ];
    let (rows, fact) = marks(&all, &[start]);
    assert_eq!(rows, [row(plain, needs)]);
    assert_eq!(fact, below);
    // One row for several steps says that it is not all of them.
    let mut alike = vec![step("a", "apply"), step("root-b", "apply")];
    let (rows, fact) = marks(&alike, &[]);
    let one = "One of these steps needs administrator rights.";
    assert_eq!(rows, [row(plain, one)]);
    assert_eq!(fact, below);
    alike.push(step("root-c", "apply"));
    let some = "Some of these steps need administrator rights.";
    assert_eq!(marks(&alike, &[]).0, [row(plain, some)]);
    // A sentence of no step promises nothing.
    assert_eq!(marks(&differ, &["other"]).0[0].1, "");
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
    assert_eq!(texts(&shown), words(&consequences));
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
    let said = |op: &Operation<&'static str>| {
        let causes = op.causes(|_| None).rows.into_iter();
        causes.map(|cause| cause.text).collect::<Vec<_>>()
    };
    op.outcome = Some(Outcome::Failed(error.clone()));
    // Without a cause the usual one is named: the yard is stopped.
    let shown = said(&op);
    assert_eq!(shown[0], "Subyard refused it.");
    assert!(shown[1].starts_with("Disconnect Herdr, VS Code and terminals"));
    op.outcome = None;
    let refusal: serde_json::Value = serde_json::from_str(include_str!(
        "../../contract/yard-rpc/v1/fixtures/error-gate-refusal.json"
    ))
    .unwrap();
    error.refusals = veranda_lib::refusals::parse(&refusal["error"]["data"])
        .ok()
        .map(Box::new);
    assert!(
        error.detail().contains("yard "),
        "the command is for support"
    );
    assert!(op.terminal("operation-1", "failed", Some(&error)));
    let shown = op.causes(|_| None);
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
        error.refusals = veranda_lib::refusals::parse(&data).ok().map(Box::new);
        let mut op = planned("start", &[]);
        op.not_planned(error);
        op.causes(|_| None)
    };
    let action = json!({"verb": "migrate", "command": "yard migrate"});
    let shown = with(
        json!({"source": "config", "code": "x", "text": "HOST_LINKS is old", "action": action}),
    );
    let [cause] = &shown.rows[..] else { panic!() };
    assert_eq!(cause.text, "Subyard says: “HOST_LINKS is old”");
    assert_eq!((&cause.next, &cause.offer), (&None, &None));
    assert!(shown.missing.is_some());
    let shown = with(
        json!({"source": "config", "code": "x", "text": "t", "next": "change SSH_PORT", "action": action}),
    );
    // What the command does is still missing in Veranda.
    let next = "What helps, as Subyard says: “change SSH_PORT”";
    assert_eq!(shown.rows[0].next.as_deref(), Some(next));
    assert!(shown.missing.is_some());
    let shown =
        with(json!({"source": "config", "code": "x", "text": "t", "next": "change SSH_PORT"}));
    assert_eq!(shown.rows[0].next.as_deref(), Some(next));
    assert_eq!(shown.missing, None);
    let shown = with(
        json!({"source": "host", "code": "root-authorization-unavailable",
        "text": "t", "next": "run yard init"}),
    );
    assert_eq!(
        shown.missing,
        Some("This needs administrator rights on the host, and it did not get them.")
    );
    let shown = with(json!({"source": "config", "code": "x", "text": "t"}));
    assert_eq!((shown.rows[0].next.as_ref(), shown.missing), (None, None));
}

#[test]
fn steps_are_told_in_words_and_with_advanced_details_as_subyard_has_them() {
    let step = |decision: &str, id: &str, consequence: &str| {
        let step = json!({"id": id, "target": "yard web", "observed": "fingerprint:1", "desired": "b",
            "decision": decision, "verify": "read it", "consequence": consequence});
        Step::new(&serde_json::from_value(step).unwrap(), false)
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

/// An operation of a server or of this computer that waits for its password.
fn asking(streamed: bool) -> Operation<&'static str> {
    let mut op = reviewing();
    if streamed {
        op.key.connection = Some("server".into());
    }
    confirm(&mut op);
    op.execution_started("operation-1".into());
    op.root.streamed = streamed;
    op.root.asking = true;
    op
}
fn root_refusal(code: &str) -> NativeError {
    let data = json!({"schemaVersion":1,"refusals":[{"source":"host","code":code,"text":"t"}]});
    let mut error = NativeError::new("owner_request_failed", "Fixed text.");
    error.refusals = veranda_lib::refusals::parse(&data).ok().map(Box::new);
    error
}

#[test]
fn a_blocked_plan_cannot_be_confirmed_whoever_presses_the_button() {
    let mut op = reviewing();
    let notice = |obstacle: Option<&str>| {
        Some(Notice {
            text: "Needed.".into(),
            asked_for: vec![],
            steps: vec![],
            restart: None,
            obstacle: obstacle.map(str::to_owned),
        })
    };
    op.root.notice = notice(Some("Reinstall Veranda."));
    assert_eq!(confirm(&mut op), None);
    assert_eq!(op.phase, Phase::Review);
    op.root.notice = notice(None);
    assert_eq!(confirm(&mut op), Some("plan-1"));
}

#[test]
fn a_closed_password_dialog_is_told_as_a_cancellation() {
    // The host may answer with the refusal instead, if there was nothing left to cancel.
    let failed = root_refusal("root-authorization-failed");
    for (state, error) in [("cancelled", None), ("failed", Some(&failed))] {
        let mut op = asking(false);
        assert!(op
            .bar(false)
            .unwrap()
            .detail
            .contains("Waits for the admin"));
        op.declined();
        let bar = op.bar(false).unwrap();
        assert!(bar.title.starts_with("Cancelling: "), "until it answers");
        assert!(op.terminal("operation-1", state, error));
        op.explain(error, Obstacle::default());
        let bar = op.bar(false).unwrap();
        assert_eq!(bar.title, "Cancelled: Stop yard web on atlas");
        assert!(bar.detail.starts_with("You cancelled the password"));
        assert_eq!(buttons(&op), [Button::ReviewAgain, Button::Dismiss]);
    }
    let mut op = asking(true);
    op.not_sent(password::dialog_cancelled(false), true);
    let bar = op.bar(false).unwrap();
    assert!(bar.title.starts_with("Cancelled: "));
    assert!(bar.detail.ends_with("Nothing was changed."));
    assert!(!op.busy() && !op.root.asking);
}

#[test]
fn the_end_of_an_operation_says_what_the_password_had_to_do_with_it() {
    let end = |streamed, given, state: &str, code: &str| {
        let mut op = asking(streamed);
        op.root.asking = false;
        op.root.given = given;
        let error = root_refusal(code);
        assert!(op.terminal("operation-1", state, Some(&error)));
        if streamed && state == "failed" {
            op.nothing_started();
        }
        op.explain(Some(&error), Obstacle::default());
        op
    };
    let details = [Button::Details, Button::ReviewAgain, Button::Dismiss];
    let op = end(false, true, "failed", "root-authorization-timed-out");
    let bar = op.bar(false).unwrap();
    assert!(bar.title.starts_with("Failed: ") && bar.detail.contains("two minutes"));
    assert_eq!(buttons(&op), details);
    let op = end(true, true, "failed", "root-authorization-failed");
    assert!(op
        .bar(false)
        .unwrap()
        .detail
        .starts_with("The password is wrong"));
    assert_eq!(buttons(&op), details);
    // The plan of a session did not say that it needs the password.
    let mut op = asking(false);
    op.key.connection = Some("server".into());
    let error = root_refusal("root-authorization-unavailable");
    assert!(op.terminal("operation-1", "failed", Some(&error)));
    op.explain(Some(&error), Obstacle::default());
    assert_eq!(buttons(&op), [Button::EnterPassword, Button::Dismiss]);
    let op = end(true, true, "unknown", "root-authorization-unavailable");
    let bar = op.bar(false).unwrap();
    assert!(bar.title.starts_with("Outcome unknown: ") && op.tells_unknown());
    assert_eq!(buttons(&op), [Button::Refresh, Button::Dismiss]);
    // Another cause has the words of the host and no line about a password.
    let op = end(false, true, "failed", "disk-full");
    assert_eq!(op.root.told, None);
    let mut op = asking(true);
    assert!(op.terminal("operation-1", "completed", None));
    op.explain(None, Obstacle::default());
    assert_eq!((op.root.told, op.outcome), (None, Some(Outcome::Completed)));
}

#[test]
fn a_failure_is_explained_with_the_new_name_of_its_server() {
    let named = |host: &str| {
        let place = Place {
            host,
            named: host,
            yard: Some("web"),
            new: false,
        };
        Task::new("stop", &[], place)
    };
    let mut op = asking(true);
    op.key.connection = Some("server".into());
    op.root.asking = false;
    op.root.known.reason = Some(veranda_lib::protocol::NoAuthorization::NoSudo);
    op.task = named("Workshop");
    let error = root_refusal("root-authorization-unavailable");
    assert!(op.terminal("operation-1", "failed", Some(&error)));
    op.nothing_started();
    op.explain(Some(&error), Obstacle::default());
    let says = |op: &Operation<_>, host: &str| {
        let bar = op.bar(false).unwrap();
        assert_eq!(bar.title, format!("Failed: Stop yard web on {host}"));
        assert_eq!(
            bar.detail,
            format!("{host} has no sudo. Nothing was changed.")
        );
    };
    says(&op, "Workshop");
    op.task = named("Studio");
    op.explain_again(Obstacle::default());
    says(&op, "Studio");
}

#[test]
fn an_answered_server_is_silent_until_the_end() {
    let mut op = asking(true);
    op.root.asking = false;
    op.root.given = true;
    assert_eq!(op.bar(false).unwrap().detail, password::SERVER_RUNS);
    assert_eq!(op.cancel_target(), Some("operation-1"));
}

/// Refused rights have the words that depend on the plan. Every other refusal of a server keeps its own
/// words and its way out, also after a password.
#[test]
fn a_failure_on_a_stream_has_the_causes_of_any_other() {
    let causes = |code: &str| {
        let mut op = asking(true);
        op.root.asking = false;
        op.root.given = true;
        let error = root_refusal(code);
        assert!(op.terminal("operation-1", "failed", Some(&error)));
        op.nothing_started();
        op.explain(Some(&error), Obstacle::default());
        // The host was not changed, so nothing that it shows now is the result of this.
        let shown = NativeError::new("unread", "Nobody asked for it.");
        assert!(!op.ran() && !op.verifying() && !op.verified(op.request, Err(&shown)));
        assert!(op.finding.is_none() && op.follow_ups.is_empty());
        assert!(op.bar(false).unwrap().title.starts_with("Failed: "));
        op.causes(|refusal| {
            assert_eq!(refusal.code, code);
            let needs = Function::UpdateSubyard.needs().iter();
            let needs = needs.map(|need| need.as_str().to_owned()).collect();
            Offer::of_host(Action::UPDATE_SUBYARD, &Subyard::new("0.47.0", 7, needs))
        })
    };
    let rights = causes("root-authorization-failed");
    let [only] = &rights.rows[..] else {
        panic!("{rights:?}");
    };
    assert!(only.text.starts_with("The password is wrong") && only.offer.is_none());
    assert_eq!(rights.missing, None, "the password helps");
    let other = causes("config-checkout-diverged");
    let [only] = &other.rows[..] else {
        panic!("{other:?}");
    };
    assert!(only.offer.is_some());
    assert!(!only.text.contains("password") && !only.text.contains("stay done"));
}

#[test]
fn an_unexplained_stop_after_a_restart_notice_says_what_to_do() {
    let end = |streamed: bool, state: &str, restart: bool, error: NativeError| {
        let mut op = asking(streamed);
        op.root.asking = false;
        op.root.notice = Some(Notice {
            text: "Needed.".into(),
            asked_for: vec![],
            steps: vec![],
            restart: restart.then(String::new),
            obstacle: None,
        });
        assert!(op.terminal("operation-1", state, Some(&error)));
        op.explain(Some(&error), Obstacle::default());
        op.bar(false).unwrap()
    };
    let plain = || NativeError::new("owner_request_failed", "Fixed text.");
    let says = |bar: &Bar| {
        bar.detail
            .contains("was not restarted since the setup began, restart it")
    };
    let pressed = |bar: &Bar| bar.buttons.iter().map(|(one, _)| *one).collect::<Vec<_>>();
    let bar = end(false, "failed", true, plain());
    assert!(says(&bar) && bar.detail.contains("If this computer was"));
    assert!(pressed(&bar).contains(&Button::ReviewAgain));
    // A server is read first, because nobody knows how far it came.
    let bar = end(true, "unknown", true, plain());
    assert!(says(&bar) && pressed(&bar).contains(&Button::Refresh));
    // With a reason, or without the notice, that is told.
    let refused = root_refusal("root-authorization-failed");
    assert!(!says(&end(false, "failed", true, refused)));
    assert!(!says(&end(false, "failed", false, plain())));
    let other = NativeError::new("deadline_exceeded", "Fixed text.");
    assert!(!says(&end(false, "failed", true, other)));
}

#[test]
fn a_closing_window_knows_which_operation_was_never_sent() {
    let id = Some("operation-1".to_owned());
    assert_eq!(asking(true).leave_unsent(), id);
    // The server has the password, this computer runs the operation, or it ended.
    let mut answered = asking(true);
    answered.root.asking = false;
    assert_eq!(answered.leave_unsent(), None);
    assert_eq!(asking(false).leave_unsent(), None);
    let mut ended = asking(true);
    ended.not_sent(password::dialog_cancelled(false), true);
    assert_eq!(ended.leave_unsent(), None);
}

/// What waits on the host stands beside the end of the operation, unless it is what it saved.
#[test]
fn what_is_not_sent_hides_no_end_of_an_operation() {
    let ended = |outcome: &str, saved: bool| {
        let mut op = reviewing();
        confirm(&mut op);
        op.execution_started("operation-1".into());
        assert!(op.terminal("operation-1", outcome, None));
        op.unsent = Some(Unsent {
            saved,
            text: "Something waits.".into(),
        });
        op.bar(false).map(|bar| (bar, buttons(&op)))
    };
    let (bar, offered) = ended("failed", false).unwrap();
    assert!(bar.title.starts_with("Failed") && bar.detail == "Something waits.");
    let all = [Button::Details, Button::Repository, Button::Dismiss];
    assert_eq!(offered, all);
    let (bar, offered) = ended("cancelled", false).unwrap();
    assert!(bar.title.starts_with("Cancelled") && bar.detail == "Something waits.");
    assert_eq!(offered, [Button::Repository, Button::Dismiss]);
    // The unknown outcome has its own line. This one says what is known, and leads there.
    let (bar, offered) = ended("unknown", false).unwrap();
    assert!(bar.title == "Not everything was sent" && bar.detail == "Something waits.");
    assert_eq!(offered, [Button::Repository, Button::Dismiss]);
    // What is left to do after it is told beside that.
    let mut op = reviewing();
    op.phase = Phase::Finished;
    op.outcome = Some(Outcome::Completed);
    op.follow_ups = vec![FollowUp::RestartHost];
    op.unsent = Some(Unsent {
        saved: true,
        text: "Something waits.".into(),
    });
    let said =
        "Something waits. Restart this computer to finish. The change takes effect after that.";
    assert_eq!(op.bar(false).unwrap().detail, said);
    for outcome in ["failed", "unknown", "completed"] {
        let (bar, offered) = ended(outcome, true).unwrap();
        assert!(bar.title.starts_with("Not sent") && offered.contains(&Button::Repository));
    }
}

/// The end of an operation with a password and what waits on its host are told together. A plan that
/// was never sent did nothing there.
#[test]
fn a_password_hides_nothing_that_waits_on_the_host() {
    let waits = |saved| {
        Some(Unsent {
            saved,
            text: "Something waits.".into(),
        })
    };
    let end = |state: &str, saved: bool| {
        let mut op = asking(true);
        op.root.asking = false;
        op.root.given = true;
        let error = root_refusal("root-authorization-unavailable");
        assert!(op.terminal("operation-1", state, Some(&error)));
        op.explain(Some(&error), Obstacle::default());
        assert!(op.ran());
        op.unsent = waits(saved);
        op
    };
    let op = end("unknown", false);
    let bar = op.bar(false).unwrap();
    assert!(bar.title.starts_with("Outcome unknown") && op.tells_unknown());
    assert!(bar.detail.starts_with("The password was used"));
    assert!(bar.detail.ends_with("\nSomething waits."));
    let all = [Button::Refresh, Button::Repository, Button::Dismiss];
    assert_eq!(buttons(&op), all);
    // The save takes the line, so the saved note tells of the unknown outcome.
    let op = end("unknown", true);
    let bar = op.bar(false).unwrap();
    assert!(bar.title.starts_with("Not sent") && !op.tells_unknown());

    // Only the owner of a stream proves that it started nothing. The same refusal of this computer
    // can come from a step after others.
    for proven in [true, false] {
        let mut op = asking(proven);
        op.root.asking = false;
        op.root.given = true;
        let error = root_refusal("root-authorization-failed");
        assert!(op.terminal("operation-1", "failed", Some(&error)));
        if proven {
            op.nothing_started();
        }
        op.explain(Some(&error), Obstacle::default());
        assert_eq!(op.ran(), !proven);
        let detail = op.bar(false).unwrap().detail;
        assert_eq!(detail.ends_with("Nothing was changed."), proven, "{detail}");
    }
    for by_user in [true, false] {
        let mut op = asking(true);
        assert!(!op.ran());
        op.not_sent(password::dialog_cancelled(false), by_user);
        assert!(!op.ran());
    }
}

const GONE: &str = "No: what is deleted does not come back.";

fn planned(command: &str, arguments: &[&str]) -> Operation<()> {
    let mut op = operation();
    op.command = command.into();
    op.arguments = arguments.iter().map(|word| (*word).to_owned()).collect();
    let place = Place {
        host: "atlas",
        named: "atlas",
        yard: Some("web"),
        new: false,
    };
    op.task = Task::new(command, &op.arguments, place);
    op
}
/// The plan of a command, judged with everything that Veranda adds.
fn weighed(op: &Operation<()>, confirmation: &str, plan: Value) -> Judgement {
    stored(op, confirmation, plan, &[])
}
/// The same with the ways in which the yard has the project `shop`; a folder used in place without
/// any.
fn stored(
    op: &Operation<()>,
    confirmation: &str,
    plan: Value,
    modes: &[Option<ProjectMode>],
) -> Judgement {
    let assessment: Option<PlanAssessment> =
        serde_json::from_value(plan["assessment"].clone()).unwrap();
    let recovery = assessment.as_ref().map(|said| &said.recovery);
    let steps: Vec<_> = serde_json::from_value(plan["steps"].clone()).unwrap();
    let mut yard = crate::model::tests::fleet(None).owner.yards.remove(0);
    yard.name = "web".into();
    yard.projects[0].name = "shop".into();
    yard.projects[0].mode = Some(ProjectMode::Bound);
    for mode in modes {
        let mut project = yard.projects[0].clone();
        project.mode = mode.clone();
        yard.projects.push(project);
    }
    if !modes.is_empty() {
        yard.projects.remove(0);
    }
    judge(
        &op.task,
        &Told {
            target: "local-owner",
            confirmation,
            consequences: &["The host says this.".into()],
            assessment: assessment.as_ref(),
            recovery,
            own: op.known(Some(&yard), assessment.as_ref()),
            request: None,
            steps: &steps,
            digest: "abc",
        },
        false,
    )
}
fn assessed(recovery: &str) -> Value {
    json!({"steps": [step("apply", "It is done.")], "assessment":
        {"action": "x", "effect": "mutation", "changed": true, "recovery": recovery}})
}

#[test]
fn what_is_lost_is_named_whatever_the_host_says() {
    let teardown = planned("teardown", &[]);
    for (confirmation, plan) in [
        ("prompt-default-yes", assessed("reversible")),
        ("never", json!({"steps": [step("apply", "It is done.")]})),
    ] {
        let shown = weighed(&teardown, confirmation, plan);
        assert!(shown.guarded, "the safe answer has the focus");
        assert_eq!(shown.undo.as_deref(), Some(GONE));
        assert!(shown.warnings[0].contains("Deletes yard web with everything in it."));
        assert!(shown.warnings[1].starts_with("Its projects: "));
        assert!(shown.warnings[2].contains("commits that were not pushed"));
        assert!(shown.consequences[0]
            .text
            .contains("use in place stay: shop"));
        let said = "Subyard says: “The host says this.”";
        assert_eq!(shown.consequences.last().unwrap().text, said);
    }
    // Only a folder used in place stays, unless the host contradicts that.
    let remove = planned("remove", &["shop"]);
    let kept = weighed(&remove, "prompt-default-yes", assessed("reversible"));
    assert!(kept.warnings.is_empty() && kept.guarded);
    assert!(kept.consequences[0].text.contains("stay in their folder"));
    assert_eq!(
        kept.undo.as_deref(),
        Some("Yes. Veranda has no button for going back.")
    );
    let bound = Some(ProjectMode::Bound);
    for (modes, recovery) in [
        (vec![bound.clone()], "irreversible"),
        (vec![Some(ProjectMode::Cloned)], "reversible"),
        (vec![Some(ProjectMode::Copied)], "reversible"),
        (
            vec![Some(ProjectMode::Unknown("later".into()))],
            "reversible",
        ),
        (vec![None], "reversible"),
        (vec![bound, None], "not-needed"),
    ] {
        // The host asks for nothing special, which is no evidence.
        let lost = stored(&remove, "prompt-default-yes", assessed(recovery), &modes);
        assert!(lost.warnings[0].contains("Deletes the files of shop"));
        assert_eq!(lost.undo.as_deref(), Some(GONE));
        assert!(!lost
            .consequences
            .iter()
            .any(|told| told.text.contains("stay")));
    }
    let clean = weighed(
        &planned("cleanup", &["--soft"]),
        "prompt-default-yes",
        assessed("recreatable"),
    );
    assert!(!clean.guarded && clean.warnings.is_empty());
    assert_eq!(clean.undo.as_deref(), Some(GONE));
    assert!(!clean
        .consequences
        .iter()
        .any(|told| told.text.contains("stay")));
}

#[test]
fn a_yard_without_anything_to_clean_up_is_no_failure() {
    let unsupported = || NativeError::new("operation_steps_unsupported", "Update Subyard.");
    let mut clean = planned("cleanup", &["--soft"]);
    clean.not_planned(unsupported());
    let bar = clean.bar(false).unwrap();
    assert_eq!(bar.title, "Nothing to do: Clean up yard web on atlas");
    assert!(!bar.detail.contains("Update"));
    assert_eq!(buttons(&clean), [Button::Dismiss]);
    assert_eq!(clean.failure(), None);
    // A refusal that names its reason is one, with what it offers.
    let refusal = json!({"source": "plan", "code": "steps", "text": "Not now."});
    let data = json!({"schemaVersion": 1, "refusals": [refusal]});
    let mut named = unsupported();
    named.refusals = veranda_lib::refusals::parse(&data).ok().map(Box::new);
    assert!(named.refusals.is_some());
    let mut clean = planned("cleanup", &["--soft"]);
    clean.not_planned(named);
    assert!(clean.failure().is_some());
    // It says nothing else about another operation, and another error is one here as well.
    let mut rebuild = planned("cleanup", &["--hard"]);
    rebuild.not_planned(unsupported());
    assert!(rebuild.failure().is_some());
    let mut clean = planned("cleanup", &["--soft"]);
    clean.not_planned(NativeError::new("timeout", "No answer."));
    assert!(clean.failure().is_some());
}

#[test]
fn a_result_says_what_is_still_to_do() {
    let mut op = planned("update", &[]);
    op.phase = Phase::Running;
    op.operation_id = Some("operation-1".into());
    assert!(op.terminal("operation-1", "completed", None));
    // The word of the host alone is no result.
    let bar = op.bar(false).unwrap();
    assert_eq!(bar.icon, Icon::Busy);
    assert!(bar.title.starts_with("Checking the result: Update Subyard"));
    op.finding = Some(Finding::Updated("0.47.0".into()));
    let bar = op.bar(false).unwrap();
    assert_eq!(
        (bar.icon, &*bar.title),
        (Icon::Ok, "Updated Subyard on atlas")
    );
    assert_eq!(bar.detail, "Its version is 0.47.0 now.");
    op.follow_ups = vec![FollowUp::Reconnect];
    let bar = op.bar(false).unwrap();
    assert_eq!(bar.icon, Icon::Ok, "Veranda does this itself");
    assert!(bar.detail.contains("Veranda connects again"));
    op.follow_ups.push(FollowUp::RestartHost);
    let bar = op.bar(false).unwrap();
    assert_eq!(bar.icon, Icon::Attention);
    assert!(bar.detail.contains("Restart this computer to finish."));
    // What was done meanwhile is told neither here nor on the page of the host.
    let left = |host: &StateKey| {
        let marks = crate::follow_ups::Marks::default();
        Left::new(host, &FollowUp::RestartHost, &marks, Instant::now())
    };
    op.settle_follow_ups(&[left(&op.key.clone())]);
    assert_eq!(op.follow_ups, [FollowUp::RestartHost]);
    let mut other = op.key.clone();
    other.connection = Some("other".into());
    op.settle_follow_ups(&[left(&other)]);
    assert_eq!(op.bar(false).unwrap().icon, Icon::Ok);
}

#[test]
fn a_result_that_the_host_does_not_show_is_not_claimed() {
    let mut op = planned("update", &[]);
    let failed = NativeError::new("rpc_timeout", "Late.");
    assert!(!op.verified(op.request, Err(&failed)), "it did not end");
    op.phase = Phase::Running;
    op.operation_id = Some("operation-1".into());
    assert!(op.terminal("operation-1", "completed", None));
    assert!(!op.verified(op.request + 1, Err(&failed)), "another one");
    assert!(op.verified(op.request, Err(&failed)));
    assert_eq!(op.finding, Some(Finding::Unread));
    assert!(!op.verified(op.request, Err(&failed)), "nobody asked again");
    for (finding, title, button) in [
        (
            Finding::Repaired("0.46.0".into()),
            "Repaired Subyard 0.46.0 on atlas",
            Button::Update,
        ),
        (
            Finding::Denied,
            "Not confirmed: Update Subyard on atlas",
            Button::Refresh,
        ),
        (
            Finding::Unread,
            "Not confirmed: Update Subyard on atlas",
            Button::Refresh,
        ),
    ] {
        op.finding = Some(finding);
        let bar = op.bar(false).unwrap();
        assert_eq!(bar.title, title);
        assert_ne!(bar.icon, Icon::Ok);
        assert_eq!(buttons(&op), [button, Button::Dismiss]);
    }
    op.finding = Some(Finding::Repaired("0.46.0".into()));
    let bar = op.bar(false).unwrap();
    assert_eq!(bar.detail, "The update can be started now.");
    let mut op = planned("migrate", &[]);
    op.phase = Phase::Finished;
    op.outcome = Some(Outcome::Completed);
    op.finding = Some(Finding::Confirmed);
    op.settled = true;
    let bar = op.bar(false).unwrap();
    assert_eq!(bar.title, "Finished the update of Subyard on atlas");
    assert!(bar
        .detail
        .contains("settles the update that was interrupted"));
}

#[test]
fn each_cause_has_its_own_way_out_and_none_that_the_host_only_writes() {
    let refusal: Value = serde_json::from_str(include_str!(
        "../../contract/yard-rpc/v1/fixtures/error-gate-refusal.json"
    ))
    .unwrap();
    let mut data = refusal["error"]["data"].clone();
    let list = data["refusals"].as_array_mut().unwrap();
    let mut later = list[0].clone();
    later["code"] = "a-later-code".into();
    later["next"] = "Run yard later".into();
    list.extend([later.clone(), later]);
    let refusals = veranda_lib::refusals::parse(&data).ok().unwrap();
    let count = refusals.items.len();
    let mut error = NativeError::new("precondition-blocked", "Subyard refused it.");
    error.refusals = Some(Box::new(refusals));
    let mut op = planned("start", &[]);
    op.not_planned(error);
    let causes = op.causes(|_| None);
    assert!(causes.rows.len() < count, "the same cause is said once");
    // Only what Subyard has no known words for is a quotation.
    let (later, known) = causes.rows.split_last().unwrap();
    assert!(later.text.starts_with("Subyard says: “"));
    let step = "What helps, as Subyard says: “Run yard later”";
    assert_eq!(later.next.as_deref(), Some(step));
    assert_eq!(causes.missing, Some(NOT_OFFERED));
    assert!(
        !format!("{known:?}").contains("Subyard says") && !format!("{known:?}").contains("yard -Y")
    );
}

#[test]
fn a_reading_of_the_shared_settings_confirms_only_what_ended_well() {
    let words = ["set", "A", "x", "--scope", "shared", "--git", "--pull"];
    for (state, before, title) in [
        ("completed", None, "Saved a setting for all hosts"),
        (
            "completed",
            Some(Finding::Silent),
            "Saved a setting for all hosts",
        ),
        ("cancelled", None, "Cancelled: Save a setting for all hosts"),
        (
            "failed",
            Some(Finding::Silent),
            "Failed: Save a setting for all hosts",
        ),
    ] {
        let mut op = planned("config", &words);
        op.phase = Phase::Running;
        op.operation_id = Some("operation-1".into());
        op.confirmed_by_reading();
        assert_eq!(op.finding, None, "it has not ended");
        assert!(op.terminal("operation-1", state, None));
        op.finding = before;
        op.confirmed_by_reading();
        let bar = op.bar(false).unwrap();
        assert!(bar.title.starts_with(title), "{}", bar.title);
        assert_eq!(
            bar.detail == "The host shows the result.",
            state == "completed"
        );
    }
}

#[test]
fn renewed_creation_and_password_plans_keep_the_choices_only_for_the_same_request() {
    let mut previous = operation::<()>();
    previous.command = "init".into();
    previous.arguments = vec!["--profile".into(), "small".into()];
    previous.next_apps = vec!["orca".into()];
    for enter in [false, true] {
        let fresh = || {
            let mut next = operation::<()>();
            next.enter = enter;
            next.command = "init".into();
            next.arguments = vec!["--profile".into(), "small".into()];
            next
        };
        let mut next = fresh();
        next.renew_apps(&previous);
        assert_eq!(next.next_apps, ["orca"]);
        let mut other = fresh();
        other.key.host = "elsewhere".into();
        other.renew_apps(&previous);
        assert!(other.next_apps.is_empty());
        other = fresh();
        other.arguments.pop();
        other.renew_apps(&previous);
        assert!(other.next_apps.is_empty());
    }
    let mut next = operation::<()>();
    previous.discard_requested = true;
    next.command.clone_from(&previous.command);
    next.arguments.clone_from(&previous.arguments);
    next.renew_apps(&previous);
    assert!(next.next_apps.is_empty());
}

#[test]
fn only_a_new_read_of_the_same_service_or_tool_settles_a_completed_change() {
    use veranda_lib::client::{Part, YardApps};
    let mut op = operation::<()>();
    op.app_change = true;
    op.outcome = Some(Outcome::Completed);
    op.command = "herdr".into();
    op.arguments = vec!["down".into()];
    let ended = Instant::now();
    while Instant::now() == ended {}
    let mut apps = service_read();
    let seen = |op: &mut Operation<()>, apps: &YardApps, end| {
        op.app_latest = None;
        op.finding = Some(Finding::Silent);
        op.apps_read(end, apps);
        op.finding.clone().unwrap()
    };
    assert_eq!(seen(&mut op, &apps, Instant::now()), Finding::Silent);
    apps.host = "foreign".into();
    assert_eq!(seen(&mut op, &apps, ended), Finding::Silent);
    apps.host = key().host;
    apps.yard = None;
    assert_eq!(seen(&mut op, &apps, ended), Finding::Silent);
    apps.yard = key().yard;
    apps.connection = Some("remote".into());
    assert_eq!(seen(&mut op, &apps, ended), Finding::Silent);
    apps.connection = None;
    assert_eq!(seen(&mut op, &apps, ended), Finding::Confirmed);
    op.arguments = vec!["up".into()];
    assert_eq!(seen(&mut op, &apps, ended), Finding::Denied);
    if let Part::Read(list) = &mut apps.resources {
        list.resources[0].state = None;
    }
    assert_eq!(seen(&mut op, &apps, ended), Finding::Silent);
    op.command = "integration".into();
    op.arguments = vec!["enable".into(), "lathe".into()];
    assert_eq!(seen(&mut op, &apps, ended), Finding::Confirmed);
    op.arguments[0] = "disable".into();
    assert_eq!(seen(&mut op, &apps, ended), Finding::Denied);
}

fn service_read() -> veranda_lib::client::YardApps {
    use veranda_lib::client::{Part, YardApps};
    use veranda_lib::read_start::ReadStart;
    YardApps {
        host:key().host,connection:None,yard:key().yard,
        subyard:Subyard::new("0.43.0",7,vec![]),
        read:ReadStart::before(||()).0,
        resources:Part::Read(serde_json::from_value(json!({"schemaVersion":1,"yardName":"web","running":true,"resources":[{"profile":"herdr","name":"herdr","command":"herdr","title":"Herdr","selected":true,"state":"down","bringUp":"up","shutdown":"down","plannable":["up","down"]}]})).unwrap()),
        tools:Part::Read(serde_json::from_value(json!({"yard":"web","selection":{"requested":["lathe"],"effective":["lathe"],"allows_coding_tools":true,"suppressed":false}})).unwrap()),
        access:Part::Failed(NativeError::new("missing","No answer.")),
    }
}

#[test]
fn the_latest_read_can_revise_a_switch_both_ways_but_never_an_older_answer() {
    use veranda_lib::client::Part;
    use veranda_lib::protocol::ResourceState;
    let mut op = operation::<()>();
    op.command = "herdr".into();
    op.arguments = vec!["up".into()];
    op.outcome = Some(Outcome::Completed);
    op.app_change = true;
    let ended = Instant::now();
    let down = service_read();
    assert!(op.apps_read(ended, &down));
    assert!(op.result().title.starts_with("Checking the result"));
    let mut up = service_read();
    if let Part::Read(list) = &mut up.resources {
        list.resources[0].state = Some(ResourceState::Up);
    }
    assert!(op.apps_read(ended, &up));
    assert_eq!(op.finding, Some(Finding::Confirmed));
    assert!(!op.apps_read(ended, &down));
    assert_eq!(op.finding, Some(Finding::Confirmed));
    assert!(op.apps_read(ended, &service_read()));
    assert_eq!(op.finding, Some(Finding::Denied));
    for seconds in [0, 5, 15, 30, 60] {
        assert!(op.result().title.starts_with("Checking the result"));
        let retry = op.app_retry.unwrap();
        assert_eq!(retry.pause, Duration::from_secs(seconds));
        op.retry_apps(retry);
        assert!(op.result().title.starts_with("Checking the result"));
        assert!(op.apps_read(ended, &service_read()));
    }
    assert!(op.result().title.starts_with("Not confirmed"));
    let stored = service_read();
    op.check_apps(Instant::now());
    assert!(!op.apps_read(ended, &stored));
    assert!(op.finding.is_none());
    up.read = service_read().read;
    assert!(op.apps_read(ended, &up));
    assert_eq!(op.finding, Some(Finding::Confirmed));
    op.next_apps.push("orca".into());
    op.ends = Some("sessions".into());
    let mut fresh = operation::<()>();
    fresh.command.clone_from(&op.command);
    fresh.arguments.clone_from(&op.arguments);
    fresh.renew_apps(&op);
    assert!(!fresh.app_change && fresh.next_apps.is_empty() && fresh.ends.is_none());
}
