//! An exact owner plan is transient and consumed once. Outcomes survive navigation.
use crate::state::{Scope, StateKey};
use crate::status::Icon;
use crate::task::Task;
use crate::wording::plural;
use std::time::Instant;
use veranda_lib::client::{retryable_not_submitted, OperationPlan};
use veranda_lib::local_fleet::NativeError;
use veranda_lib::plan_facts::{ConfirmationRequest, PlanAssessment, Privilege};
use veranda_lib::protocol::{RootAuthorization, RootUse};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Planning,
    Review,
    /// The time of the plan is over. It is shown until the user goes on.
    Expired,
    Starting,
    Running,
    Cancelling,
    Discarding,
    Finished,
}

/// How an operation ended. A discarded plan leaves nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    NotPlanned(NativeError),
    NotSubmitted(NativeError),
    /// The session that made the plan was lost or renewed during the review.
    ReviewEnded,
    Completed,
    Cancelled,
    Failed(NativeError),
    /// Kept in the saved notes, which show it.
    Unknown,
}

/// Shown when the single owner-command slot refuses a request.
pub const BUSY_EXECUTE: &str =
    "Veranda is still waiting for another answer. Nothing was started: try again in a moment.";
pub const BUSY_DISCARD: &str =
    "Veranda is still waiting for another answer. The plan was not discarded: try again in a moment.";
pub const BUSY_CANCEL: &str =
    "Veranda is still waiting for another answer. Nothing was cancelled: try again in a moment.";

/// The object that was open when a plan was requested: the generation of the selection, and what
/// it showed.
pub type Opened = (u64, Option<StateKey>);

/// What the user asked for.
pub struct Ask {
    pub request: u64,
    /// How the object of the plan was addressed.
    pub scope: Scope,
    /// Whose plan it is; the name of a yard may pass to another one.
    pub key: StateKey,
    pub from: Opened,
    pub command: String,
    pub arguments: Vec<String>,
}

/// The plan type is generic only so the state transitions can be unit tested
/// without an owner; the desktop always uses the default.
pub struct Operation<P = OperationPlan> {
    pub request: u64,
    pub scope: Scope,
    pub key: StateKey,
    pub from: Opened,
    pub command: String,
    pub arguments: Vec<String>,
    pub task: Task,
    pub phase: Phase,
    pub plan: Option<P>,
    pub operation_id: Option<String>,
    pub discard_requested: bool,
    /// The host prepares the plan for some time already.
    pub long: bool,
    /// Why the session that reviewed and runs it cannot cancel it.
    pub cancellation: Option<String>,
    /// The plan can be confirmed before this moment, in whatever phase it passes.
    pub deadline: Option<Instant>,
    /// What was refused last, while the operation stays where it is.
    pub note: Option<String>,
    pub outcome: Option<Outcome>,
    /// The deadline, and when the user confirmed, on the clock of this computer.
    pub valid_until: String,
    pub confirmed: String,
    /// The steps of the plan, which is gone once it runs.
    pub steps: Vec<Step>,
}

/// One step of a plan, for the details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub title: String,
    pub text: String,
}

impl<P> Operation<P> {
    pub fn planning(ask: Ask, task: Task) -> Self {
        Self {
            request: ask.request,
            scope: ask.scope,
            key: ask.key,
            from: ask.from,
            command: ask.command,
            arguments: ask.arguments,
            task,
            phase: Phase::Planning,
            plan: None,
            operation_id: None,
            discard_requested: false,
            long: false,
            cancellation: None,
            deadline: None,
            note: None,
            outcome: None,
            valid_until: String::new(),
            confirmed: String::new(),
            steps: vec![],
        }
    }
    fn finish(&mut self, outcome: Outcome) {
        self.plan = None;
        self.note = None;
        self.discard_requested = false;
        self.phase = Phase::Finished;
        self.outcome = Some(outcome);
    }
    pub fn not_planned(&mut self, error: NativeError) {
        self.finish(Outcome::NotPlanned(error));
    }
    /// Whether a reply or a click is about this operation in this phase.
    pub fn awaits(&self, request: u64, phase: Phase) -> bool {
        self.request == request && self.phase == phase
    }
    /// The plan is on the screen, or can be.
    pub fn reviewing(&self) -> bool {
        matches!(self.phase, Phase::Review | Phase::Expired)
    }
    /// The dialog of this request shows its plan.
    pub fn reviews(&self, request: u64) -> bool {
        self.request == request && self.reviewing()
    }
    /// The only place where time ends a review; the loss of its session does as well. Returns
    /// whether it ended now. Nothing else depends on the clock.
    pub fn settle(&mut self, now: Instant, ended: impl FnOnce(&P) -> bool) -> bool {
        if self.phase != Phase::Review {
            return false;
        }
        if self.plan.as_ref().is_some_and(ended) {
            self.finish(Outcome::ReviewEnded);
        } else if self.deadline.is_some_and(|end| now >= end) {
            self.phase = Phase::Expired;
            self.note = None;
        } else {
            return false;
        }
        true
    }
    /// The reviewed plan that can be submitted now.
    pub fn executable(&mut self, now: Instant) -> Option<&P> {
        self.settle(now, |_| false);
        let open = self.phase == Phase::Review && !self.discard_requested;
        self.plan.as_ref().filter(|_| open)
    }
    /// The worker took the plan that was executable. From here only the reply to it, or the final
    /// word of the owner, moves the operation.
    pub fn admitted(&mut self, confirmed: String) {
        self.confirmed = confirmed;
        self.note = None;
        self.phase = Phase::Starting;
    }
    pub fn execution_started(&mut self, id: String) {
        self.plan = None;
        self.operation_id = Some(id);
        self.phase = Phase::Running;
    }
    pub fn execution_not_submitted(&mut self, error: &NativeError) {
        if retryable_not_submitted(error) && self.plan.is_some() {
            self.phase = Phase::Review;
            self.note = Some(format!(
                "Nothing was started: Veranda could not save on this computer. Try again. ({})",
                error.code
            ));
        } else {
            self.finish(Outcome::NotSubmitted(error.clone()));
        }
    }
    /// The user wants no plan any more. Returns whether one was being made. If it arrives all the
    /// same, it is discarded.
    pub fn cancel_planning(&mut self) -> bool {
        let planning = self.phase == Phase::Planning;
        self.discard_requested |= planning;
        planning
    }
    /// Returns whether the plan of this request is still being made.
    pub fn takes_long(&mut self, request: u64) -> bool {
        self.long |= self.awaits(request, Phase::Planning);
        self.long
    }
    /// The plan that a Discard request must name now.
    pub fn request_discard(&mut self) -> Option<&P> {
        self.plan.as_ref().filter(|_| self.phase == Phase::Review)
    }
    /// A deferred discard that must be sent now that the plan is under review.
    pub fn pending_discard(&self) -> bool {
        self.discard_requested && self.phase == Phase::Review
    }
    pub fn discard_admitted(&mut self) {
        self.plan = None;
        self.note = None;
        self.phase = Phase::Discarding;
        self.discard_requested = false;
    }
    /// A refused discard leaves an ordinary review the user can act on again.
    pub fn discard_refused(&mut self) {
        self.discard_requested = false;
        self.note = Some(BUSY_DISCARD.into());
    }
    pub fn cancel_target(&self) -> Option<&str> {
        if self.phase != Phase::Running {
            return None;
        }
        self.operation_id.as_deref()
    }
    pub fn cancel_admitted(&mut self) {
        self.phase = Phase::Cancelling;
        self.note = None;
    }
    /// The answer to an admitted cancellation. If it was not sent, the operation just runs on.
    pub fn cancel_answered(&mut self, result: Result<(), NativeError>) {
        if let Err(error) = result {
            self.phase = Phase::Running;
            self.note = Some(format!(
                "It was not cancelled and runs on. ({})",
                error.code
            ));
        }
    }
    pub fn cancel_refused(&mut self) {
        self.note = Some(BUSY_CANCEL.into());
    }
    /// Handed to the owner without a known outcome yet.
    pub fn submitted(&self) -> bool {
        matches!(
            self.phase,
            Phase::Starting | Phase::Running | Phase::Cancelling
        )
    }
    /// Another one has to wait for it.
    pub fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Expired | Phase::Finished)
    }
    /// Takes the final word of the owner. Returns whether it was one for this operation.
    pub fn terminal(&mut self, id: &str, outcome: &str, error: Option<&NativeError>) -> bool {
        if self.operation_id.as_deref() != Some(id) || !self.submitted() {
            return false;
        }
        let outcome = match outcome {
            "completed" => Outcome::Completed,
            "cancelled" => Outcome::Cancelled,
            "failed" => Outcome::Failed(
                error
                    .cloned()
                    .unwrap_or_else(|| NativeError::new("failed", "The host did not say why.")),
            ),
            "unknown" => Outcome::Unknown,
            _ => return false,
        };
        self.finish(outcome);
        true
    }
}

impl Operation<OperationPlan> {
    pub fn reviewed(&mut self, request: u64, plan: OperationPlan, valid_until: String) -> bool {
        if self.request != request || self.phase != Phase::Planning {
            return false;
        }
        self.operation_id = Some(plan.operation_id.clone());
        self.cancellation = plan.cancellation().map(|answer| answer.text.clone());
        self.valid_until = valid_until;
        self.deadline = Some(plan.deadline());
        self.steps = plan
            .steps()
            .iter()
            .map(|step| {
                let mut text = vec![format!("{} → {}", step.observed(), step.desired())];
                if step.decision() == "skip" {
                    // Its other fields promise nothing.
                    text.insert(0, "Skipped: this step changes nothing.".into());
                } else {
                    text.extend(consequence(step));
                }
                for (label, values) in [
                    ("Before", step.preconditions()),
                    ("After", step.depends_on()),
                ] {
                    if !values.is_empty() {
                        text.push(format!("{label}: {}", values.join("; ")));
                    }
                }
                text.push(format!("Verify: {}", step.verify()));
                Step {
                    title: format!("{} · {} · {}", step.id(), step.decision(), step.target()),
                    text: text.join("\n"),
                }
            })
            .collect();
        self.phase = Phase::Review;
        self.plan = Some(plan);
        true
    }

    /// The content of the plan dialog. `obstacle` is what the window knows against confirming now.
    pub fn review(&self, obstacle: Option<&str>) -> Option<Review> {
        let plan = self.plan.as_ref().filter(|_| self.reviewing())?;
        let expired = self.phase == Phase::Expired;
        let judgement = judge(
            &self.task,
            &Told {
                target: plan.target(),
                confirmation: plan.confirmation(),
                consequences: plan.consequences(),
                assessment: plan.assessment(),
                request: plan.confirmation_request(),
                steps: plan.steps(),
                digest: &plan.digest,
            },
        );
        Some(Review {
            heading: format!("{}?", self.task.title),
            origin: format!(
                "Checked by {} · valid until {}",
                self.task.host, self.valid_until
            ),
            facts: [
                // Told from the request: the plan of the host may not name it.
                ("Starts from", self.task.preset.clone()),
                ("Can be undone", judgement.undo),
                ("Changes", Some(judgement.changes)),
                (
                    "Administrator password",
                    Some(password(plan.privilege(), &self.task.host)),
                ),
            ],
            warnings: judgement.warnings,
            consequences: judgement.consequences,
            said: judgement.said,
            confirm: self.task.confirm,
            guarded: judgement.guarded,
            obstacle: if expired {
                let over = "This plan is no longer valid. Review a new one.";
                Some(self.note.clone().unwrap_or_else(|| over.into()))
            } else {
                obstacle.map(str::to_owned).or_else(|| self.note.clone())
            },
            executable: !expired && obstacle.is_none() && !self.discard_requested,
            again: expired,
        })
    }
}

/// What the host says about a plan.
struct Told<'a> {
    target: &'a str,
    confirmation: &'a str,
    consequences: &'a [String],
    assessment: Option<&'a PlanAssessment>,
    request: Option<&'a ConfirmationRequest>,
    steps: &'a [veranda_lib::client::Step],
    digest: &'a str,
}
/// The same for the user.
struct Judgement {
    /// None where the host has nothing to say about it.
    undo: Option<String>,
    changes: String,
    warnings: Vec<&'static str>,
    consequences: Vec<String>,
    said: Vec<(String, String)>,
    guarded: bool,
}

fn judge(task: &Task, told: &Told) -> Judgement {
    // The host assesses what a user has to weigh. It asks for no confirmation of the rest, such
    // as the start of a yard, and says nothing about it.
    let harmless = told.assessment.is_none() && told.confirmation == "never";
    let (undo, lasting) = if harmless {
        (None, None)
    } else {
        let (undo, lasting) = task.undo(told.assessment.map(|said| &said.recovery));
        (Some(undo), lasting)
    };
    let deliberate = told.confirmation == "prompt-default-no"
        || told.request.is_some_and(|request| request.default == "no");
    let destroys = told
        .assessment
        .is_some_and(|assessment| assessment.effect == "destruction");
    let nothing = changes_nothing(told);
    let mut consequences: Vec<String> = vec![];
    let places = [
        Some(told.consequences),
        told.assessment
            .and_then(|said| said.consequences.as_deref()),
        told.request.and_then(|said| said.consequences.as_deref()),
    ];
    // The host may say the same thing in each of these places.
    for text in places.into_iter().flatten().flatten() {
        if !text.trim().is_empty() && !consequences.contains(text) {
            consequences.push(text.clone());
        }
    }
    if consequences.is_empty() {
        let steps = told.steps.iter().filter(|step| step.decision() != "skip");
        consequences = steps.filter_map(consequence).collect();
    }
    if nothing {
        let same = "Nothing changes: everything is already as this plan wants it.";
        consequences.insert(0, same.into());
    }
    let mut said = vec![
        (
            "Target".to_owned(),
            format!("{} ({})", task.host, told.target),
        ),
        ("Confirmation".into(), policy(told.confirmation).into()),
    ];
    let question = told.request.map(|request| request.summary.trim());
    if let Some(question) = question.filter(|question| !question.is_empty()) {
        said.push(("Question of the host".into(), question.into()));
    }
    if let Some(assessment) = told.assessment {
        said.push(("Classes given by the host".into(), assessment.classes()));
    }
    said.push(("Plan digest".into(), told.digest.into()));
    let warnings = [
        lasting,
        deliberate.then_some("The host asks to decide this deliberately."),
    ];
    Judgement {
        undo,
        changes: if nothing {
            "nothing".into()
        } else {
            task.changes.clone()
        },
        warnings: warnings.into_iter().flatten().collect(),
        consequences,
        said,
        guarded: deliberate || destroys || lasting.is_some(),
    }
}

/// What a step does that is not skipped.
fn consequence(step: &veranda_lib::client::Step) -> Option<String> {
    let text = step.consequence()?;
    Some(match step.decision() {
        "conditional" => format!("Only if it is needed: {text}"),
        _ => text.into(),
    })
}

/// Whether the plan leaves everything as it is. A step that is carried out goes before a word.
fn changes_nothing(told: &Told) -> bool {
    let decided = |decision: &str| told.steps.iter().any(|step| step.decision() == decision);
    match told.assessment.map(|assessment| assessment.changed) {
        Some(changed) => !changed && !decided("apply"),
        None => !decided("apply") && !decided("conditional"),
    }
}

fn policy(confirmation: &str) -> &'static str {
    match confirmation {
        "never" => "The host does not ask for one.",
        "prompt-default-no" => "The host asks for one and suggests: no.",
        _ => "The host asks for one and suggests: yes.",
    }
}

fn password(privilege: Option<&Privilege>, host: &str) -> String {
    let Some(privilege) = privilege else {
        return "may be asked".into();
    };
    match (&privilege.root, &privilege.authorization) {
        (RootUse::None, _) => "not needed".into(),
        (_, Some(RootAuthorization::Ready)) => {
            format!("not asked: {host} gives administrator rights without one")
        }
        (_, Some(RootAuthorization::Unavailable)) => {
            format!("needed, but {host} has no way to ask for it")
        }
        (RootUse::Required, _) => "needed".into(),
        _ => "may be asked".into(),
    }
}

/// What the plan dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub heading: String,
    pub origin: String,
    /// A fact without a text is not shown.
    pub facts: [(&'static str, Option<String>); 4],
    pub warnings: Vec<&'static str>,
    /// In the words of the host.
    pub consequences: Vec<String>,
    /// What else the host says about the plan, for the details.
    pub said: Vec<(String, String)>,
    pub confirm: &'static str,
    /// It may be final, or the host asks to decide deliberately: the button looks like that, and
    /// the first focus is on the safe one.
    pub guarded: bool,
    /// What the user has to know before confirming, or why that is not possible.
    pub obstacle: Option<String>,
    pub executable: bool,
    /// Only a new plan helps.
    pub again: bool,
}

/// Which request the plan dialog shows, and who closes it. Closing tells of itself at once or
/// after it left the screen, so the answer must not depend on what the operation is by then.
#[derive(Debug, Default)]
pub struct Showing {
    request: Option<u64>,
    /// The program closes it and was not told yet.
    leaving: bool,
    /// It is to be shown again after that.
    next: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Closed {
    /// The user closed the plan of this request.
    ByUser(u64),
    ByProgram,
    /// The program did, and has another plan to show by now.
    Again,
}
impl Showing {
    pub fn open(&self) -> bool {
        self.request.is_some()
    }
    /// Returns whether the dialog can be presented now.
    pub fn show(&mut self, request: u64) -> bool {
        self.next = self.leaving;
        if !self.leaving {
            self.request = Some(request);
        }
        !self.leaving
    }
    /// Returns whether the dialog has to be closed.
    pub fn leave(&mut self) -> bool {
        self.next = false;
        self.leaving |= self.request.take().is_some();
        self.leaving
    }
    pub fn closed(&mut self) -> Closed {
        let request = self.request.take();
        match (std::mem::take(&mut self.leaving), request) {
            (false, Some(request)) => Closed::ByUser(request),
            _ if std::mem::take(&mut self.next) => Closed::Again,
            _ => Closed::ByProgram,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Review,
    ReviewAgain,
    Discard,
    Details,
    Cancel,
    Refresh,
    Dismiss,
}
impl Button {
    pub const ALL: [Self; 7] = [
        Self::Review,
        Self::ReviewAgain,
        Self::Discard,
        Self::Details,
        Self::Cancel,
        Self::Refresh,
        Self::Dismiss,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Review => "Review",
            Self::ReviewAgain => "Review again",
            Self::Discard => "Discard",
            Self::Details => "Details",
            Self::Cancel => "Cancel",
            Self::Refresh => "Refresh state",
            Self::Dismiss => "Dismiss",
        }
    }
}

/// One line of the bar at the bottom of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub icon: Icon,
    pub title: String,
    pub detail: String,
    /// Each with the reason if it cannot be used now; an empty one needs no words.
    pub buttons: Vec<(Button, Option<String>)>,
}

impl<P> Operation<P> {
    /// None where nothing is left to say, and for an unknown outcome, which has its own line.
    pub fn bar(&self) -> Option<Bar> {
        let task = &self.task;
        let free = |buttons: &[Button]| buttons.iter().map(|button| (*button, None)).collect();
        let bar = |icon, title: String, detail: &str, buttons| {
            let detail = self.note.as_deref().unwrap_or(detail).to_owned();
            Some(Bar {
                icon,
                title,
                detail,
                buttons,
            })
        };
        let cancel = |reason: Option<&str>| {
            vec![
                (Button::Details, None),
                (Button::Cancel, reason.map(str::to_owned)),
            ]
        };
        let runs = format!(
            "Confirmed {} · the host reports when it finishes",
            self.confirmed
        );
        match self.phase {
            Phase::Planning if self.discard_requested => bar(
                Icon::Busy,
                format!("Cancelling: {}", task.title),
                "Nothing was changed. This can take a few seconds.",
                vec![(Button::Cancel, Some(String::new()))],
            ),
            Phase::Planning => bar(
                Icon::Busy,
                task.title.clone(),
                if self.long {
                    "The host is still preparing the plan, which can take a minute. Nothing is changed yet."
                } else {
                    "The host is preparing the plan. Nothing is changed yet."
                },
                free(&[Button::Cancel]),
            ),
            Phase::Expired => bar(
                Icon::Attention,
                task.title.clone(),
                "The plan is no longer valid. Nothing was changed.",
                free(&[Button::ReviewAgain, Button::Discard]),
            ),
            Phase::Review => bar(
                Icon::Info,
                task.title.clone(),
                &format!("Waits for your review · valid until {}", self.valid_until),
                free(&[Button::Review, Button::Discard]),
            ),
            Phase::Starting => bar(
                Icon::Busy,
                format!("{}…", task.doing),
                &runs,
                cancel(Some(self.cancellation.as_deref().unwrap_or_default())),
            ),
            Phase::Running => bar(
                Icon::Busy,
                format!("{}…", task.doing),
                &runs,
                cancel(self.cancellation.as_deref()),
            ),
            Phase::Cancelling => bar(
                Icon::Busy,
                format!("Cancelling: {}", task.title),
                "Waiting for the answer of the host. The operation may still complete.",
                cancel(Some(self.cancellation.as_deref().unwrap_or_default())),
            ),
            Phase::Discarding => None,
            Phase::Finished => match self.outcome.as_ref()? {
                Outcome::Unknown => None,
                Outcome::Completed => bar(
                    Icon::Ok,
                    task.done.clone(),
                    "The host checked the result.",
                    free(&[Button::Dismiss]),
                ),
                Outcome::Cancelled => bar(
                    Icon::Info,
                    format!("Cancelled: {}", task.title),
                    "What was done before the cancellation stays.",
                    free(&[Button::Dismiss]),
                ),
                Outcome::Failed(_) => bar(
                    Icon::Error,
                    format!("Failed: {}", task.title),
                    "Nothing was repeated.",
                    free(&[Button::Details, Button::Dismiss]),
                ),
                Outcome::NotPlanned(_) => bar(
                    Icon::Error,
                    format!("Not possible now: {}", task.title),
                    "The host gave no plan. Nothing was changed.",
                    free(&[Button::Details, Button::ReviewAgain, Button::Dismiss]),
                ),
                Outcome::NotSubmitted(_) => bar(
                    Icon::Error,
                    format!("Not started: {}", task.title),
                    "Nothing was sent to the host.",
                    free(&[Button::Details, Button::ReviewAgain, Button::Dismiss]),
                ),
                Outcome::ReviewEnded => bar(
                    Icon::Attention,
                    format!("Not started: {}", task.title),
                    "The connection was lost or renewed during the review. Nothing was changed.",
                    free(&[Button::ReviewAgain, Button::Dismiss]),
                ),
            },
        }
    }

    /// Why it did not work, for the details of a failure.
    pub fn failure(&self) -> Option<&NativeError> {
        match self.outcome.as_ref()? {
            Outcome::NotPlanned(error) | Outcome::NotSubmitted(error) | Outcome::Failed(error) => {
                Some(error)
            }
            _ => None,
        }
    }
}

/// The line for outcomes that nobody knows. They stay until the user dismisses them.
/// `lost` is why none of them can be looked at again.
pub fn unknown_bar(titles: &[String], lost: Option<&str>) -> Option<Bar> {
    let title = match titles {
        [] => return None,
        [title] => format!("Outcome unknown: {title}"),
        titles => format!("Outcome unknown of {}", plural(titles.len(), "operation")),
    };
    Some(Bar {
        icon: Icon::Unknown,
        title,
        detail: format!(
            "Nothing was repeated. {}",
            lost.unwrap_or("Refresh to see the current state.")
        ),
        buttons: vec![
            (Button::Details, None),
            (Button::Refresh, lost.map(str::to_owned)),
        ],
    })
}

/// The causes that a user reads. A command of the host is not an answer.
pub fn causes(error: &NativeError) -> Vec<(String, Option<String>)> {
    let Some(refusals) = &error.refusals else {
        return vec![(error.message.clone(), None)];
    };
    let mut causes: Vec<_> = refusals
        .items
        .iter()
        .map(|refusal| {
            let own = refusal.source.as_str() != "host";
            let next = match (&refusal.next, &refusal.command) {
                (Some(next), _) if own => format!("Next: {next}"),
                (None, None) => return (refusal.text.clone(), None),
                _ => "This needs a step that Veranda does not offer yet.".into(),
            };
            (refusal.text.clone(), Some(next))
        })
        .collect();
    if refusals.omitted > 0 || refusals.incomplete {
        causes.push((
            "The host has further causes that it did not send.".into(),
            None,
        ));
    }
    causes
}

#[cfg(test)]
#[path = "operation_tests.rs"]
mod tests;
