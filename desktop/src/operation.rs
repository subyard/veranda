//! An exact owner plan is transient and consumed once. Outcomes survive navigation.
use crate::state::{Scope, StateKey};
use crate::status::Icon;
use crate::task::Task;
use crate::wording::plural;
use veranda_lib::client::{retryable_not_submitted, OperationPlan};
use veranda_lib::local_fleet::NativeError;
use veranda_lib::plan_facts::Privilege;
use veranda_lib::protocol::{PlanRecovery, RootAuthorization, RootUse};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Planning,
    Review,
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

/// The plan type is generic only so the state transitions can be unit tested
/// without an owner; the desktop always uses the default.
pub struct Operation<P = OperationPlan> {
    pub request: u64,
    pub scope: Scope,
    /// Whose yard the plan was requested for; its name may pass to another one.
    pub key: Option<StateKey>,
    pub command: String,
    pub arguments: Vec<String>,
    pub task: Task,
    pub phase: Phase,
    pub plan: Option<P>,
    pub operation_id: Option<String>,
    pub discard_requested: bool,
    /// Why the session that reviewed and runs it cannot cancel it.
    pub cancellation: Option<String>,
    /// The time of the plan is over.
    pub expired: bool,
    /// What was refused last, while the operation stays where it is.
    pub note: Option<String>,
    pub outcome: Option<Outcome>,
    /// Until when the plan can be confirmed and when it was, on the clock of this computer.
    pub valid_until: String,
    pub started: String,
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
    pub fn planning(
        request: u64,
        scope: Scope,
        command: String,
        arguments: Vec<String>,
        task: Task,
    ) -> Self {
        Self {
            request,
            scope,
            key: None,
            command,
            arguments,
            task,
            phase: Phase::Planning,
            plan: None,
            operation_id: None,
            discard_requested: false,
            cancellation: None,
            expired: false,
            note: None,
            outcome: None,
            valid_until: String::new(),
            started: String::new(),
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
    /// The reviewed plan Execute may submit. Decide this before admitting the
    /// execute request, so an admitted request always leaves the Review phase.
    pub fn executable_review(&self) -> Option<&P> {
        if self.phase != Phase::Review || self.discard_requested || self.expired {
            return None;
        }
        self.plan.as_ref()
    }
    pub fn take_review(&mut self) -> Option<P>
    where
        P: Clone,
    {
        let plan = self.executable_review()?.clone();
        self.note = None;
        self.phase = Phase::Starting;
        Some(plan)
    }
    /// The time of the plan is over. Returns whether a review was waiting for it.
    pub fn expire(&mut self) -> bool {
        let waiting = self.phase == Phase::Review && !self.expired;
        self.expired |= waiting;
        waiting
    }
    /// Drops a review whose plan can no longer be executed. Returns whether it did; an
    /// operation in any other phase stays as it is.
    pub fn withdraw_review(&mut self, ended: impl FnOnce(&P) -> bool) -> bool {
        if self.phase != Phase::Review || !self.plan.as_ref().is_some_and(ended) {
            return false;
        }
        self.finish(Outcome::ReviewEnded);
        true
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
    /// Returns the plan a Discard request must name now. While planning, the
    /// discard is deferred until the plan arrives.
    pub fn request_discard(&mut self) -> Option<&P> {
        match self.phase {
            Phase::Planning => {
                self.discard_requested = true;
                None
            }
            Phase::Review => self.plan.as_ref(),
            _ => None,
        }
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
    pub fn busy(&self) -> bool {
        self.phase != Phase::Finished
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
        self.steps = plan
            .steps()
            .iter()
            .map(|step| {
                let mut text = vec![format!("{} → {}", step.observed(), step.desired())];
                text.extend(step.consequence().map(str::to_owned));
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
        let plan = self.plan.as_ref().filter(|_| self.phase == Phase::Review)?;
        let assessment = plan.assessment();
        let recovery = assessment.map(|assessment| &assessment.recovery);
        let deliberate = plan.confirmation() == "prompt-default-no";
        let destructive = match assessment {
            Some(assessment) => {
                assessment.effect == "destruction"
                    || assessment.recovery == PlanRecovery::Irreversible
            }
            None => deliberate,
        };
        let mut consequences = plan.consequences().to_vec();
        if consequences.is_empty() {
            consequences = plan
                .steps()
                .iter()
                .filter_map(|step| step.consequence().map(str::to_owned))
                .collect();
        }
        Some(Review {
            heading: format!("{}?", self.task.title),
            origin: format!(
                "Checked by {} · valid until {}",
                self.task.host, self.valid_until
            ),
            facts: [
                ("Can be undone", self.task.undo(recovery).into()),
                ("Changes", self.task.changes.clone()),
                (
                    "Administrator password",
                    password(plan.privilege(), &self.task.host),
                ),
            ],
            consequences,
            classes: assessment.map(|assessment| assessment.classes()),
            digest: plan.digest.clone(),
            confirm: self.task.confirm,
            destructive,
            deliberate: deliberate || destructive,
            obstacle: if self.expired {
                Some("This plan is no longer valid. Review a new one.".into())
            } else {
                obstacle.map(str::to_owned).or_else(|| self.note.clone())
            },
            executable: obstacle.is_none() && self.executable_review().is_some(),
            again: self.expired,
        })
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
    pub facts: [(&'static str, String); 3],
    /// In the words of the host.
    pub consequences: Vec<String>,
    pub classes: Option<String>,
    pub digest: String,
    pub confirm: &'static str,
    pub destructive: bool,
    /// The host asks to decide deliberately: the first focus is on the safe button.
    pub deliberate: bool,
    /// What the user has to know before confirming, or why that is not possible.
    pub obstacle: Option<String>,
    pub executable: bool,
    /// Only a new plan helps.
    pub again: bool,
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
            "Started {} · the host reports when it finishes",
            self.started
        );
        match self.phase {
            Phase::Planning if self.discard_requested => bar(
                Icon::Busy,
                task.title.clone(),
                "The plan is discarded as soon as it arrives. Nothing is changed.",
                vec![(Button::Discard, Some(String::new()))],
            ),
            Phase::Planning => bar(
                Icon::Busy,
                task.title.clone(),
                "The host is preparing the plan. Nothing is changed yet.",
                free(&[Button::Discard]),
            ),
            Phase::Review if self.expired => bar(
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
pub fn unknown_bar(titles: &[String]) -> Option<Bar> {
    let title = match titles {
        [] => return None,
        [title] => format!("Outcome unknown: {title}"),
        titles => format!("Outcome unknown of {}", plural(titles.len(), "operation")),
    };
    Some(Bar {
        icon: Icon::Unknown,
        title,
        detail: "Nothing was repeated. Refresh to see the current state.".into(),
        buttons: vec![(Button::Details, None), (Button::Refresh, None)],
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
