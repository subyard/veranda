//! An exact owner plan is transient and consumed once. Outcomes survive navigation.
use crate::follow_ups::Left;
use crate::password::{self, Known, Next, Notice, Obstacle, Work};
use crate::result::{self, Finding, Target};
use crate::secret::{self, Look, Purpose, Sheet, Source};
use crate::shared::Unsent;
use crate::state::{Scope, StateKey};
use crate::status::Icon;
use crate::task::{in_use, Task, LASTING};
use crate::wording::{self, plural};
use std::sync::Arc;
use std::time::Instant;
use veranda_lib::actions::{Action, Notes, Place};
use veranda_lib::client::{
    retryable_not_submitted, OperationPlan, Planned, Step as PlanStep, Verified,
};
use veranda_lib::follow_ups::FollowUp;
use veranda_lib::local_fleet::{LocalProject, LocalYard, NativeError};
use veranda_lib::plan_facts::{ConfirmationRequest, PlanAssessment};
use veranda_lib::protected;
use veranda_lib::protocol::PlanRecovery;
use veranda_lib::refusals::{Refusal, NEEDS_ROOT};
use veranda_lib::repair::Offer;
use veranda_lib::shared::state::HostRead;
use veranda_lib::words::trim;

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
    /// The yard has nothing that could be cleaned up.
    NothingToCleanUp,
    NotSubmitted(NativeError),
    /// The session that made the plan was lost or renewed during the review.
    ReviewEnded,
    Completed,
    Cancelled,
    Failed(NativeError),
    /// Kept in the saved notes, which show it.
    Unknown,
}
impl Outcome {
    /// The host may have done something of it.
    pub fn ran(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Cancelled | Self::Failed(_) | Self::Unknown
        )
    }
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
    /// The project that is removed: the request has only its name.
    pub project: Option<LocalProject>,
    /// The user wants to enter the administrator password of the server for it.
    pub enter: bool,
    pub place: Asked,
    /// A refusal of the host may lead on to its shared version.
    pub take: bool,
    /// What the dialog of a save for all showed. A new review is compared with it.
    pub basis: Option<Box<HostRead>>,
}
/// The page where an operation was asked for, and where its review belongs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asked {
    /// That of the object.
    #[default]
    Object,
    /// "Shared settings", which is about several hosts.
    Shared,
}

/// What an operation has to do with the administrator password.
#[derive(Default)]
pub struct Root {
    pub notice: Option<Notice>,
    known: Known,
    /// How the dialog names it.
    pub work: Option<Work>,
    /// The plan on a stream of its own, until it is sent. Dropping it leaves the server as it is.
    pub stream: Option<Box<protected::Plan>>,
    /// It has no session and runs on that stream.
    pub streamed: bool,
    /// Its dialog waits for the user.
    pub asking: bool,
    /// The user gave a password.
    pub given: bool,
    /// The user closed the dialog.
    declined: bool,
    /// It was confirmed, and the host never got it or says that it started nothing.
    kept: bool,
    /// How it ended, if that has to do with the password or the value.
    pub told: Option<password::Told>,
    /// The stream takes a value that the host stores.
    pub secret: Option<Value>,
}
/// A command with its arguments.
pub type Request = (String, Vec<String>);
/// The value that an operation stores.
pub struct Value {
    pub sheet: Sheet,
    /// Looks at the host afterwards. Only a test has none.
    pub purpose: Option<Arc<Purpose>>,
    /// The file that it was read from.
    pub source: Option<Source>,
    /// How often the host was asked about it.
    pub looks: u64,
    /// The operation that makes the host use it, if storing it does not.
    pub next: Option<Request>,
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
    pub project: Option<LocalProject>,
    pub enter: bool,
    pub root: Root,
    pub place: Asked,
    pub take: bool,
    pub basis: Option<Box<HostRead>>,
    pub app_change: bool,
    app_after: Option<Instant>,
    app_latest: Option<veranda_lib::read_start::ReadStart>,
    app_tries: crate::apps::Tries,
    pub app_retry: Option<crate::apps::Again>,
    /// Apps chosen for init, until the new yard has a verified identity.
    pub next_apps: Vec<String>,
    pub ends: Option<String>,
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
    pub note: Option<Refused>,
    pub outcome: Option<Outcome>,
    /// Its host has something that is not on the Git server.
    pub unsent: Option<Unsent>,
    /// The Subyard of the host before and after an update.
    pub target: Target,
    /// What its host showed after it. None while that is being read.
    pub finding: Option<Finding>,
    /// It finished an update that was interrupted before.
    pub settled: bool,
    /// What is still to do after it succeeded.
    pub follow_ups: Vec<FollowUp>,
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
    /// The same as Subyard describes it.
    pub raw: String,
    /// What Subyard says that it does, if it is carried out.
    said: Option<String>,
}
impl Step {
    fn new(step: &PlanStep, rights: bool) -> Self {
        let title = what(step);
        let (title, text) = match step.decision() {
            // Its other fields promise nothing.
            "skip" => ("A step that is skipped".into(), "It changes nothing."),
            "conditional" => (title, "Only if it is needed."),
            _ => (title, ""),
        };
        let rights = rights.then_some("Needs administrator rights.");
        let text: Vec<_> = Some(text)
            .filter(|text| !text.is_empty())
            .into_iter()
            .chain(rights)
            .collect();
        let mut raw = vec![
            format!("{} · {} · {}", step.id(), step.decision(), step.target()),
            format!("{} → {}", step.observed(), step.desired()),
        ];
        raw.extend(step.consequence().map(str::to_owned));
        for (label, values) in [
            ("Before", step.preconditions()),
            ("After", step.depends_on()),
        ] {
            if !values.is_empty() {
                raw.push(format!("{label}: {}", values.join("; ")));
            }
        }
        raw.push(format!("Verify: {}", step.verify()));
        let said = step.consequence().filter(|_| step.decision() != "skip");
        Self {
            title,
            text: text.join(" "),
            raw: raw.join("\n"),
            said: said.map(str::to_owned),
        }
    }
}
/// The steps as rows. Several steps for which Subyard says the same are one for the user.
pub fn steps(steps: &[Step], advanced: bool) -> Vec<(String, String)> {
    let mut rows = vec![];
    let mut seen = vec![];
    for step in steps {
        let text = match (advanced, step.text.is_empty()) {
            (false, _) => step.text.clone(),
            (true, true) => step.raw.clone(),
            (true, false) => format!("{}\n{}", step.text, step.raw),
        };
        let same = (&step.said, &step.title, &step.text);
        if advanced || !seen.contains(&same) {
            rows.push((step.title.clone(), text));
            seen.push(same);
        }
    }
    rows
}

/// What was refused, and the code of the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub text: String,
    pub code: Option<String>,
}
impl Refused {
    pub fn said(text: &str) -> Self {
        Self {
            text: text.into(),
            code: None,
        }
    }
    fn shown(&self, advanced: bool) -> String {
        match &self.code {
            Some(code) if advanced => format!("{} ({code})", self.text),
            _ => self.text.clone(),
        }
    }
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
            project: ask.project,
            enter: ask.enter,
            root: Root::default(),
            place: ask.place,
            take: ask.take,
            basis: ask.basis,
            unsent: None,
            app_change: false,
            app_after: None,
            app_latest: None,
            app_tries: Default::default(),
            app_retry: None,
            next_apps: vec![],
            ends: None,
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
            target: Target::default(),
            finding: None,
            settled: false,
            follow_ups: vec![],
            valid_until: String::new(),
            confirmed: String::new(),
            steps: vec![],
        }
    }
    /// The host refused it and offers another request instead, which is planned at once.
    pub fn leads_on(&mut self, request: u64, arguments: Vec<String>, task: Task) {
        self.request = request;
        self.arguments = arguments;
        self.task = task;
        self.phase = Phase::Planning;
        self.long = false;
    }
    fn finish(&mut self, outcome: Outcome) {
        self.plan = None;
        self.note = None;
        self.discard_requested = false;
        self.root.stream = None;
        self.root.asking = false;
        self.phase = Phase::Finished;
        self.outcome = Some(outcome);
    }
    pub fn not_planned(&mut self, error: NativeError) {
        // Subyard says this of a yard whose environments name no caches, and without a detail.
        let clean = error.code == "operation_steps_unsupported"
            && error.refusals.is_none()
            && Action::of_request(&self.command, &self.arguments) == Some(Action::CLEAN_UP);
        self.finish(if clean {
            Outcome::NothingToCleanUp
        } else {
            Outcome::NotPlanned(error)
        });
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
        // The end of its time ends the stream of a plan too.
        if self.deadline.is_some_and(|end| now >= end) {
            self.phase = Phase::Expired;
            self.note = None;
        } else if self.plan.as_ref().is_some_and(ended) {
            self.finish(Outcome::ReviewEnded);
        } else {
            return false;
        }
        true
    }
    /// The reviewed plan that can be submitted now.
    pub fn executable(&mut self, now: Instant) -> Option<&P> {
        self.settle(now, |_| false);
        let blocked = self.root.notice.as_ref();
        let blocked = blocked.is_some_and(|notice| notice.obstacle.is_some());
        let open = self.phase == Phase::Review && !self.discard_requested && !blocked;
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
            self.note = Some(Refused {
                text: "Nothing was started: Veranda could not save on this computer. Try again."
                    .into(),
                code: Some(error.code.clone()),
            });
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
        self.note = Some(Refused::said(BUSY_DISCARD));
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
            self.note = Some(Refused {
                text: "It was not cancelled and runs on.".into(),
                code: Some(error.code),
            });
        }
    }
    pub fn cancel_refused(&mut self) {
        self.note = Some(Refused::said(BUSY_CANCEL));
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
    /// The user closed the dialog of this submitted operation, which cancels it.
    pub fn declined(&mut self) {
        self.root.declined = true;
        self.root.asking = false;
        self.cancel_admitted();
    }
    /// The plan was confirmed and never sent: the user closed the dialog, or its stream ended.
    pub fn not_sent(&mut self, told: password::Told, by_user: bool) {
        self.finish(if by_user {
            Outcome::Cancelled
        } else {
            Outcome::ReviewEnded
        });
        self.root.told = Some(told);
        self.nothing_started();
    }
    /// The host has not done anything of it, and that is proven.
    pub fn nothing_started(&mut self) {
        self.root.kept = true;
    }
    /// The host may have done something of it.
    pub fn ran(&self) -> bool {
        self.phase == Phase::Finished
            && !self.root.kept
            && self.outcome.as_ref().is_some_and(Outcome::ran)
    }
    /// The window closes. Drops a stream that got no password and returns the confirmed operation
    /// that was never sent on it.
    pub fn leave_unsent(&mut self) -> Option<String> {
        let waits = self.root.streamed && self.root.asking;
        let unsent = self.root.stream.take().is_some() || waits;
        let id = self.operation_id.clone();
        id.filter(|_| unsent && self.submitted())
    }
    /// Says in plain words how the password had to do with the final word of the owner, which
    /// `terminal` took before. `obstacle` is the one of now.
    pub fn explain(&mut self, error: Option<&NativeError>, obstacle: Obstacle) {
        let refusal = error
            .and_then(|error| error.refusals.as_ref())
            .and_then(|refusals| refusals.root());
        let told = match (&self.outcome, error) {
            (None | Some(Outcome::Completed), _) => None,
            (Some(_), Some(error)) if self.root.secret.is_some() => {
                Some(secret::ended(error, self.root.kept))
            }
            (Some(Outcome::Cancelled), _) if self.root.declined => {
                Some(password::dialog_cancelled(true))
            }
            (Some(Outcome::Failed(_)), _) if self.root.declined && refusal.is_some() => {
                self.outcome = Some(Outcome::Cancelled);
                Some(password::dialog_cancelled(true))
            }
            (Some(_), Some(error)) if self.root.streamed => {
                let unchanged = self.root.kept;
                let (host, root) = (&self.task.host, &self.root);
                let given = root.given;
                let mut told = password::ended(error, unchanged, host, &root.known, given);
                if !unchanged && self.restart_due(error) {
                    told.text = password::restart_due(self.place()).text;
                }
                Some(told)
            }
            (Some(Outcome::Failed(_)), Some(error)) if self.restart_due(error) => {
                Some(password::restart_due(self.place()))
            }
            _ => refusal.map(|refusal| {
                password::refused(refusal, self.place(), &self.root.known, obstacle)
            }),
        };
        self.root.told = told;
    }
    /// The plan is one for a value that the host stores.
    pub fn takes_value(&mut self, value: Value) {
        // The password is no matter of it.
        self.root.notice = None;
        self.root.work = None;
        if self.command == "keys" && self.arguments.first().is_some_and(|word| word == "rotate") {
            self.task.name_replaced(value.sheet.name());
        }
        self.root.secret = Some(value);
    }
    /// The host has to be asked about the value of this operation, which has ended: the number of
    /// this look. Only the answer to the newest counts.
    pub fn look(&mut self) -> Option<u64> {
        let open =
            self.verifying() || (self.outcome == Some(Outcome::Unknown) && self.finding.is_none());
        let value = self.root.secret.as_mut().filter(|_| open)?;
        value.looks += 1;
        Some(value.looks)
    }
    /// Takes what the host showed of the value after this request and look.
    pub fn looked(&mut self, request: u64, number: u64, look: Look) -> bool {
        let waits = self.request == request && self.finding.is_none();
        let value = self.root.secret.as_ref();
        if !waits || value.is_none_or(|value| value.looks != number) {
            return false;
        }
        match &self.outcome {
            Some(Outcome::Completed) => {}
            // That the host shows it is no proof, so the outcome stays what it is.
            Some(Outcome::Unknown) => {
                self.root.told = Some(password::Told {
                    text: look.unconfirmed,
                    next: Next::Refresh,
                });
            }
            _ => return false,
        }
        self.finding = Some(look.finding);
        true
    }
    /// The file whose value the host is known to have, if it can be deleted.
    pub fn source(&self) -> Option<&Source> {
        let stored =
            self.finding == Some(Finding::Confirmed) && self.outcome == Some(Outcome::Completed);
        let value = self.root.secret.as_ref().filter(|_| stored)?;
        value.source.as_ref().filter(|source| source.can_go())
    }
    /// What makes the host use the value that it has stored, whatever its list shows now.
    pub fn put_in_use(&self) -> Option<&Request> {
        let stored = self.outcome == Some(Outcome::Completed) && self.finding.is_some();
        self.root.secret.as_ref().filter(|_| stored)?.next.as_ref()
    }
    /// The file is gone, or another one stands in its place.
    pub fn forget_source(&mut self) {
        if let Some(value) = self.root.secret.as_mut() {
            value.source = None;
        }
    }
    /// The owner stopped without a reason that it names, after a plan with such a stop.
    fn restart_due(&self, error: &NativeError) -> bool {
        let notice = self.root.notice.as_ref();
        error.code == "owner_request_failed"
            && error.refusals.is_none()
            && notice.is_some_and(|notice| notice.restart.is_some())
    }
    /// Nobody knows how it ended, and its own line says what is known. A save that was not sent
    /// takes that line, and then the saved note is shown.
    pub fn tells_unknown(&self) -> bool {
        let saved = self.unsent.as_ref().is_some_and(|unsent| unsent.saved);
        self.outcome == Some(Outcome::Unknown) && self.root.told.is_some() && !saved
    }
}

impl<P> Operation<P> {
    /// The host of the operation as sentences name it.
    pub fn place(&self) -> Place<'_> {
        match self.key.connection {
            None => Place::Here,
            Some(_) => Place::Server(&self.task.host),
        }
    }
    /// What the plan of the host leaves out. `yard` is what is known about its yard now. The host
    /// can add a warning to that with its assessment, and never take one away.
    fn known(&self, yard: Option<&LocalYard>, assessment: Option<&PlanAssessment>) -> OwnWords {
        if let Some(ends) = &self.ends {
            return OwnWords {
                notes: Notes {
                    losses: vec![ends.clone()],
                    effects: vec![],
                },
                loses: true,
                deletes: false,
            };
        }
        let Some(action) = Action::of_request(&self.command, &self.arguments) else {
            return OwnWords::default();
        };
        let last = assessment.is_some_and(|said| {
            said.effect == "destruction" || said.recovery == PlanRecovery::Irreversible
        });
        let name = self.scope.yard.as_deref().unwrap_or_default();
        // Where the files of a project are is told of the one that was chosen.
        let chosen = self
            .project
            .as_ref()
            .zip(yard)
            .map(|(project, yard)| LocalYard {
                projects: vec![project.clone()],
                ..yard.clone()
            });
        let yard = chosen.as_ref().or(yard);
        OwnWords {
            notes: action.notes(self.place(), name, yard, last),
            loses: action.loses(),
            deletes: action.deletes(yard, last),
        }
    }
    /// Takes what the host showed after this request was done, or that it did not answer.
    pub fn verified(&mut self, request: u64, now: Result<&Verified, &NativeError>) -> bool {
        let waits = self.request == request && self.verifying();
        if waits {
            let asked = result::Asked {
                command: &self.command,
                arguments: &self.arguments,
                key: &self.key,
                project: self.project.as_ref(),
                target: &self.target,
            };
            self.finding = Some(now.map_or(Finding::Unread, |now| result::find(&asked, now)));
        }
        waits
    }
    /// Both password requests and expired plans renew the same review.
    pub fn renew_apps(&mut self, previous: &Self) {
        if previous.outcome != Some(Outcome::Completed)
            && !previous.discard_requested
            && previous.key == self.key
            && previous.command == self.command
            && previous.arguments == self.arguments
        {
            self.ends.clone_from(&previous.ends);
            self.next_apps.clone_from(&previous.next_apps);
            self.app_change = previous.app_change;
        }
    }

    /// A manual refresh has its own lower bound. An outstanding older read cannot answer it.
    pub fn check_apps(&mut self, after: Instant) {
        self.app_after = Some(after);
        self.app_retry = None;
        self.finding = None;
    }
    pub fn retry_apps(&mut self, again: crate::apps::Again) {
        self.app_tries.begin(&again);
        self.app_retry = None;
        self.finding = None;
    }
    pub fn apps_read(&mut self, ended: Instant, apps: &veranda_lib::client::YardApps) -> bool {
        if !self.app_change
            || self.outcome != Some(Outcome::Completed)
            || apps.host != self.key.host
            || apps.connection != self.key.connection
            || apps.yard != self.key.yard
            || !apps.read.since(ended)
            || self.app_after.is_some_and(|after| !apps.read.since(after))
            || self.app_latest.is_some_and(|latest| apps.read <= latest)
        {
            return false;
        }
        self.app_latest = Some(apps.read);
        self.finding = Some(
            match crate::apps::matches_change(apps, &self.command, &self.arguments) {
                Some(true) => Finding::Confirmed,
                Some(false) => Finding::Denied,
                None => Finding::Silent,
            },
        );
        self.app_retry = if self.finding == Some(Finding::Confirmed) {
            None
        } else {
            self.app_tries.after_change(ended)
        };
        true
    }

    /// Another reading of its host, from after the end, shows the result.
    pub fn confirmed_by_reading(&mut self) {
        if self.outcome == Some(Outcome::Completed) {
            self.finding = Some(Finding::Confirmed);
        }
    }
    /// It is done, and what its host shows now is being read.
    pub fn verifying(&self) -> bool {
        self.outcome == Some(Outcome::Completed) && self.finding.is_none()
    }
    /// The bar after the host reported that it is done.
    fn result(&self) -> Bar {
        let (task, place) = (&self.task, self.place());
        let again = &[Button::Refresh, Button::Dismiss][..];
        let finding = self.finding.as_ref().filter(|_| self.app_retry.is_none());
        let (icon, title, detail, buttons) = match finding {
            None => (
                Icon::Busy,
                format!("Checking the result: {}", task.title),
                "The host reported that it is done. What it shows now is not read yet.".into(),
                &[Button::Dismiss][..],
            ),
            Some(Finding::Confirmed) => (
                Icon::Ok,
                task.done.clone(),
                "The host shows the result.".into(),
                &[Button::Dismiss][..],
            ),
            Some(Finding::Silent) => (
                Icon::Ok,
                format!("Reported as done: {}", task.title),
                "The host says so. Veranda has no way to check it.".into(),
                &[Button::Dismiss][..],
            ),
            Some(Finding::Updated(version)) => (
                Icon::Ok,
                task.done.clone(),
                format!("Its version is {version} now."),
                &[Button::Dismiss][..],
            ),
            Some(Finding::Current(version)) => (
                Icon::Ok,
                format!("Nothing changed: Subyard {version} stays {}", wording::on(&task.host)),
                "The host found no newer version.".into(),
                &[Button::Dismiss][..],
            ),
            Some(Finding::Repaired(version)) => (
                Icon::Attention,
                format!("Repaired Subyard {version} {}", wording::on(&task.host)),
                "The update can be started now.".into(),
                &[Button::Update, Button::Dismiss][..],
            ),
            Some(Finding::Denied) => (
                Icon::Attention,
                format!("Not confirmed: {}", task.title),
                "The host reported that it is done, but it shows something else. Refresh to look again.".into(),
                again,
            ),
            Some(Finding::Unread) => (
                Icon::Unknown,
                format!("Not confirmed: {}", task.title),
                "The host reported that it is done, but its state could not be read. Refresh to look again.".into(),
                again,
            ),
        };
        let mut said = vec![detail];
        if self.settled {
            said.push(
                "This also settles the update that was interrupted: its outcome is known now."
                    .into(),
            );
        }
        said.extend(self.left_to_do());
        said.extend(self.put_in_use().map(|_| secret::EARLIER.to_owned()));
        said.extend(self.source().map(Source::left));
        let left = self.put_in_use().is_some()
            || self.follow_ups.iter().any(|next| next.needs_user(place));
        Bar {
            icon: if left && icon == Icon::Ok {
                Icon::Attention
            } else {
                icon
            },
            title,
            detail: said.join(" "),
            buttons: self
                .source()
                .map(|_| Button::DeleteFile)
                .iter()
                .chain(self.put_in_use().map(|_| &Button::PutInUse))
                .chain(buttons)
                .map(|button| (*button, None))
                .collect(),
        }
    }
    fn left_to_do(&self) -> impl Iterator<Item = String> + '_ {
        let place = self.place();
        self.follow_ups.iter().map(move |next| next.text(place))
    }
    /// Drops what is not left to do on its host any more, so that the bar and the page agree.
    pub fn settle_follow_ups(&mut self, left: &[Left]) {
        let host = &self.key;
        self.follow_ups.retain(|follow_up| {
            left.iter().any(|left| {
                left.is(follow_up)
                    && left.scope.connection == host.connection
                    && left.scope.host == host.host
            })
        });
    }
}

impl Operation<OperationPlan> {
    pub fn reviewed(
        &mut self,
        request: u64,
        planned: Planned,
        valid_until: String,
        obstacle: Obstacle,
    ) -> bool {
        if self.request != request || self.phase != Phase::Planning {
            return false;
        }
        let (plan, notice, stream) = match planned {
            Planned::Session(plan) => {
                let notice = Notice::of_session(&plan, self.place(), obstacle);
                (*plan, notice, None)
            }
            Planned::Stream(stream) => {
                let notice = Notice::of_stream(&stream, self.place());
                (stream.review().clone(), notice, Some(stream))
            }
        };
        self.root = Root {
            known: Known::new(&plan),
            work: Some(Work::new(&plan, &self.task.purpose())),
            streamed: stream.is_some(),
            stream,
            ..Root::default()
        };
        self.operation_id = Some(plan.operation_id.clone());
        self.cancellation = plan.cancellation().map(|answer| answer.text.clone());
        self.valid_until = valid_until;
        self.deadline = Some(plan.deadline());
        self.steps = plan
            .steps()
            .iter()
            .map(|step| {
                let named = notice.steps.iter().any(|id| id == step.id());
                Step::new(step, named && step.decision() != "skip")
            })
            .collect();
        self.root.notice = Some(notice);
        self.target.release = plan.release();
        self.target.nothing = plan.steps().iter().all(|step| step.decision() == "skip");
        self.phase = Phase::Review;
        self.plan = Some(plan);
        true
    }

    /// The plan leaves everything as it is.
    pub fn changes_nothing(&self) -> bool {
        self.plan
            .as_ref()
            .is_some_and(|plan| changes_nothing(plan.assessment(), plan.steps()))
    }
    /// The content of the plan dialog. `obstacle` is what the window knows against confirming now,
    /// and `yard` what it knows about the yard of the plan.
    pub fn review(
        &self,
        obstacle: Option<&str>,
        yard: Option<&LocalYard>,
        advanced: bool,
    ) -> Option<Review> {
        let note = self.note.as_ref().map(|note| note.shown(advanced));
        let plan = self.plan.as_ref().filter(|_| self.reviewing())?;
        let expired = self.phase == Phase::Expired;
        let judgement = judge(
            &self.task,
            &Told {
                target: plan.target(),
                confirmation: plan.confirmation(),
                consequences: plan.consequences(),
                assessment: plan.assessment(),
                recovery: plan.recovery(),
                own: self.known(yard, plan.assessment()),
                request: plan.confirmation_request(),
                steps: plan.steps(),
                digest: &plan.digest,
            },
            advanced,
        );
        let notice = self.root.notice.as_ref();
        let blocked = notice.and_then(|notice| notice.obstacle.as_deref());
        let obstacle = obstacle.or(blocked);
        let restart = notice.and_then(|notice| notice.restart.clone());
        let sheet = self.root.secret.as_ref().map(|value| &value.sheet);
        let own = sheet.map_or(&[][..], |sheet| &sheet.warnings);
        let named = |text: String| {
            let reader = sheet.and_then(|sheet| sheet.reader(&text));
            reader.map(str::to_owned).unwrap_or(text)
        };
        Some(Review {
            heading: format!("{}?", self.task.title),
            origin: format!(
                "Checked by {} · valid until {}",
                wording::within(&self.task.host),
                self.valid_until
            ),
            facts: [
                // Told from the request: the plan of the host may not name it.
                ("Starts from", self.task.preset.clone()),
                ("Can be undone", judgement.undo),
                ("Changes", Some(judgement.changes)),
                match sheet {
                    Some(_) => ("Secret value", Some(Sheet::fact(self.place()))),
                    None => (
                        "Administrator password",
                        notice.map(|notice| notice.fact(&judgement.consequences)),
                    ),
                },
            ],
            warnings: own
                .iter()
                .cloned()
                .chain(judgement.warnings)
                .chain(restart)
                .collect(),
            first: self.task.first,
            consequences: judgement
                .consequences
                .into_iter()
                .map(|told| {
                    let mark = notice.map_or("", |notice| notice.mark(&told));
                    (named(told.text), mark)
                })
                .collect(),
            said: judgement.said,
            confirm: self.task.confirm.clone(),
            guarded: judgement.guarded || sheet.is_some_and(|sheet| sheet.guarded),
            obstacle: if expired {
                let over = "This plan is no longer valid. Review a new one.";
                Some(note.unwrap_or_else(|| over.into()))
            } else {
                obstacle.map(str::to_owned).or(note)
            },
            executable: !expired && obstacle.is_none() && !self.discard_requested,
            again: expired,
        })
    }
}

/// A sentence about what a plan does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consequence {
    pub text: String,
    /// The IDs of the steps that it stands for. A skipped one is not among them.
    pub steps: Vec<String>,
    /// It was made from these steps. Otherwise the host told it for the whole plan, and they only
    /// have the same sentence.
    pub of_steps: bool,
}

/// What Veranda says about a plan, whatever the host says.
#[derive(Default)]
struct OwnWords {
    notes: Notes,
    /// The safe answer has the focus.
    loses: bool,
    /// Something goes that does not come back.
    deletes: bool,
}

/// What the host says about a plan.
struct Told<'a> {
    target: &'a str,
    confirmation: &'a str,
    consequences: &'a [String],
    assessment: Option<&'a PlanAssessment>,
    /// None only where the host assesses nothing.
    recovery: Option<&'a PlanRecovery>,
    own: OwnWords,
    request: Option<&'a ConfirmationRequest>,
    steps: &'a [veranda_lib::client::Step],
    digest: &'a str,
}
/// The same for the user.
struct Judgement {
    /// None where the host has nothing to say about it.
    undo: Option<String>,
    changes: String,
    warnings: Vec<String>,
    consequences: Vec<Consequence>,
    said: Vec<(String, String)>,
    guarded: bool,
}

fn judge(task: &Task, told: &Told, advanced: bool) -> Judgement {
    // The host assesses what a user has to weigh. It asks for no confirmation of the rest, such
    // as the start of a yard, and says nothing about it.
    let harmless = told.recovery.is_none() && told.confirmation == "never" && !told.own.loses;
    let (undo, lasting) = if harmless {
        (None, None)
    } else {
        let (undo, lasting) = task.undo(told.recovery);
        // The way back of the host brings no deleted file back.
        if told.own.deletes && !changes_nothing(told.assessment, told.steps) {
            let undo = "No: what is deleted does not come back.";
            (Some(undo.into()), lasting.and(Some(LASTING)))
        } else {
            (Some(undo), lasting)
        }
    };
    let deliberate = told.confirmation == "prompt-default-no"
        || told.request.is_some_and(|request| request.default == "no");
    let destroys = told
        .assessment
        .is_some_and(|assessment| assessment.effect == "destruction");
    let nothing = changes_nothing(told.assessment, told.steps);
    let carried: Vec<_> = told
        .steps
        .iter()
        .filter(|step| step.decision() != "skip")
        .collect();
    let mut consequences: Vec<Consequence> = vec![];
    let mut words: Vec<&str> = vec![];
    let places = [
        Some(told.consequences),
        told.assessment
            .and_then(|said| said.consequences.as_deref()),
        told.request.and_then(|said| said.consequences.as_deref()),
    ];
    // The host may say the same thing in each of these places.
    for text in places.into_iter().flatten().flatten() {
        if !trim(text).is_empty() && !words.contains(&text.as_str()) {
            words.push(text);
            let text = wording::consequence(text);
            if consequences.iter().any(|told| told.text == text) {
                continue;
            }
            let same = |step: &&&PlanStep| {
                step.consequence().map(wording::consequence).as_ref() == Some(&text)
            };
            let steps = carried.iter().filter(same).map(|step| step.id().into());
            consequences.push(Consequence {
                steps: steps.collect(),
                of_steps: false,
                text,
            });
        }
    }
    if consequences.is_empty() {
        let mut seen = vec![];
        for step in carried.iter().filter(|step| step.consequence().is_some()) {
            let (words, id) = ((step.consequence(), step.decision()), step.id().into());
            if let Some(place) = seen.iter().position(|one| *one == words) {
                consequences[place].steps.push(id);
                continue;
            }
            seen.push(words);
            consequences.push(Consequence {
                text: whether(step),
                steps: vec![id],
                of_steps: true,
            });
        }
    }
    // The words of Veranda come first; those of the host say the rest.
    if !nothing {
        let own = told.own.notes.effects.iter().map(|text| Consequence {
            text: text.clone(),
            steps: vec![],
            of_steps: false,
        });
        consequences.splice(..0, own);
    }
    if nothing {
        let same = "Nothing changes: everything is already as this plan wants it.";
        let same = Consequence {
            text: same.into(),
            steps: vec![],
            of_steps: false,
        };
        consequences.insert(0, same);
    }
    let mut said = vec![(
        "Confirmation".to_owned(),
        policy(told.confirmation).to_owned(),
    )];
    let question = told.request.map(|request| trim(&request.summary));
    if let Some(question) = question.filter(|question| !question.is_empty()) {
        said.push(("Question of the host".into(), wording::said(question)));
    }
    if advanced {
        let target = format!("{} ({})", task.host, told.target);
        said.push(("Target".into(), target));
        if let Some(assessment) = told.assessment {
            said.push(("Classes given by the host".into(), assessment.classes()));
        }
        if !words.is_empty() {
            said.push(("Words of Subyard".into(), words.join("\n")));
        }
        said.push(("Plan digest".into(), told.digest.into()));
    }
    let general = [
        lasting,
        deliberate.then_some("The host asks to decide this deliberately."),
    ];
    let mut warnings = told.own.notes.losses.clone();
    warnings.extend(general.into_iter().flatten().map(str::to_owned));
    Judgement {
        undo,
        changes: if nothing {
            "nothing".into()
        } else {
            task.changes.clone()
        },
        warnings,
        consequences,
        said,
        guarded: deliberate || destroys || lasting.is_some() || told.own.loses,
    }
}

/// What a step does, in words for the user.
fn what(step: &PlanStep) -> String {
    let said = step.consequence().map(wording::consequence);
    said.unwrap_or_else(|| "A step that Subyard does not describe".into())
}
/// The same for a step that is not skipped, where nothing stands beside it.
pub(crate) fn whether(step: &PlanStep) -> String {
    match step.decision() {
        "conditional" => format!("{IF_NEEDED}{}", what(step)),
        _ => what(step),
    }
}
/// Before what may turn out to be unnecessary.
const IF_NEEDED: &str = "Only if it is needed: ";

/// Whether the plan leaves everything as it is. A step that is carried out goes before a word.
fn changes_nothing(assessment: Option<&PlanAssessment>, steps: &[PlanStep]) -> bool {
    let decided = |decision: &str| steps.iter().any(|step| step.decision() == decision);
    match assessment.map(|assessment| assessment.changed) {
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

/// What the plan dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub heading: String,
    pub origin: String,
    /// A fact without a text is not shown.
    pub facts: [(&'static str, Option<String>); 4],
    pub warnings: Vec<String>,
    /// What has to be done before confirming.
    pub first: Option<&'static str>,
    /// In words for the user, or marked as those of Subyard. Beside each stands whether it needs
    /// administrator rights.
    pub consequences: Vec<(String, &'static str)>,
    /// What else the host says about the plan, for the details.
    pub said: Vec<(String, String)>,
    pub confirm: String,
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
    EnterPassword,
    Discard,
    Details,
    Cancel,
    Refresh,
    /// The page Repository of the host.
    Repository,
    /// Asks for the same update again, after Subyard only repaired itself.
    Update,
    /// Deletes the file that had the stored value.
    DeleteFile,
    /// Plans what makes the host use the stored value.
    PutInUse,
    Dismiss,
}
impl Button {
    pub const ALL: [Self; 12] = [
        Self::Review,
        Self::ReviewAgain,
        Self::EnterPassword,
        Self::Discard,
        Self::Details,
        Self::Cancel,
        Self::Refresh,
        Self::Repository,
        Self::Update,
        Self::DeleteFile,
        Self::PutInUse,
        Self::Dismiss,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Review => "Review",
            Self::ReviewAgain => "Review again",
            Self::EnterPassword => "Enter password",
            Self::Discard => "Discard",
            Self::Details => "Details",
            Self::Cancel => "Cancel",
            Self::Refresh => "Refresh state",
            Self::Repository => "Repository",
            Self::Update => "Update Subyard",
            Self::DeleteFile => "Delete file…",
            Self::PutInUse => secret::PUT_IN_USE,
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
    /// None where nothing is left to say. An unknown outcome has its own line.
    pub fn bar(&self, advanced: bool) -> Option<Bar> {
        let note = self.note.as_ref().map(|note| note.shown(advanced));
        let task = &self.task;
        let free = |buttons: &[Button]| buttons.iter().map(|button| (*button, None)).collect();
        let bar = |icon, title: String, detail: &str, buttons| {
            let detail = note.as_deref().unwrap_or(detail).to_owned();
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
        let stores = self.root.secret.is_some();
        let runs = if stores && self.root.asking {
            secret::WAITS.into()
        } else if stores && self.root.given {
            secret::RUNS.into()
        } else if self.root.asking {
            "Waits for the administrator password.".into()
        } else if self.root.given && self.root.streamed {
            password::SERVER_RUNS.into()
        } else {
            format!(
                "Confirmed {} · the host reports when it finishes",
                self.confirmed
            )
        };
        let unsent = self.unsent.as_ref().map(|unsent| unsent.text.as_str());
        // How it ended, and beside that what waits on its host.
        let ended = |last: &[Button]| {
            let mut buttons = last.to_vec();
            if unsent.is_some() {
                buttons.insert(buttons.len() - 1, Button::Repository);
            }
            free(&buttons)
        };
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
                [
                    if self.long {
                        "The host is still preparing the plan, which can take a minute. Nothing is changed yet."
                    } else {
                        "The host is preparing the plan. Nothing is changed yet."
                    },
                    task.first.unwrap_or_default(),
                ]
                .join(" ")
                .trim_end(),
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
            Phase::Finished if self.unsent.as_ref().is_some_and(|unsent| unsent.saved) => {
                let mut buttons = vec![Button::Repository, Button::Dismiss];
                if self.failure().is_some() {
                    buttons.insert(0, Button::Details);
                }
                let mut said = vec![unsent.unwrap_or_default().to_owned()];
                said.extend(self.left_to_do());
                bar(
                    Icon::Attention,
                    format!("Not sent: {}", task.title),
                    &said.join(" "),
                    free(&buttons),
                )
            }
            Phase::Finished if self.root.told.is_some() => self.bar_told(note.as_deref()),
            Phase::Finished => match self.outcome.as_ref()? {
                // Its own line stays, and this one is beside it.
                Outcome::Unknown => bar(
                    Icon::Attention,
                    "Not everything was sent".into(),
                    unsent?,
                    ended(&[Button::Dismiss]),
                ),
                Outcome::Completed => {
                    let shown = self.result();
                    bar(shown.icon, shown.title, &shown.detail, shown.buttons)
                }
                Outcome::NothingToCleanUp => bar(
                    Icon::Info,
                    format!("Nothing to do: {}", task.title),
                    "The environments of this yard keep no files that could be made again. Nothing was changed.",
                    free(&[Button::Dismiss]),
                ),
                Outcome::Cancelled => bar(
                    Icon::Info,
                    format!("Cancelled: {}", task.title),
                    unsent.unwrap_or("What was done before the cancellation stays."),
                    ended(&[Button::Dismiss]),
                ),
                Outcome::Failed(_) => bar(
                    Icon::Error,
                    format!("Failed: {}", task.title),
                    unsent.unwrap_or("Nothing was repeated."),
                    ended(&[Button::Details, Button::Dismiss]),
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

    /// The end of an operation that has to do with the administrator password.
    fn bar_told(&self, note: Option<&str>) -> Option<Bar> {
        let told = self.root.told.as_ref()?;
        let (icon, start) = match self.outcome.as_ref()? {
            Outcome::Cancelled => (Icon::Info, "Cancelled"),
            Outcome::Unknown => (Icon::Unknown, "Outcome unknown"),
            Outcome::ReviewEnded => (Icon::Attention, "Not started"),
            _ => (Icon::Error, "Failed"),
        };
        let next = match told.next {
            Next::PlanAgain => Button::ReviewAgain,
            Next::EnterPassword => Button::EnterPassword,
            Next::Refresh => Button::Refresh,
        };
        // A request for the password is no fault to look into, and three buttons need more than 360 px.
        let fault = self.failure().filter(|_| next != Button::EnterPassword);
        let details = fault.map(|_| Button::Details);
        let unsent = self.unsent.as_ref();
        let repository = unsent.map(|_| Button::Repository);
        let buttons = details.into_iter().chain([next]).chain(repository);
        let buttons = buttons.chain([Button::Dismiss]);
        let detail = note.unwrap_or(&told.text);
        Some(Bar {
            icon,
            title: format!("{start}: {}", self.task.title),
            detail: match unsent {
                Some(unsent) => format!("{detail}\n{}", unsent.text),
                None => detail.into(),
            },
            buttons: buttons.map(|button| (button, None)).collect(),
        })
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

const NOT_OFFERED: &str = "A step on the host is needed that Subyard does not offer to Veranda.";
/// Why something failed, for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Causes {
    pub rows: Vec<Cause>,
    /// Something has to be done that Veranda cannot do. A command is no answer.
    pub missing: Option<&'static str>,
}
/// One cause of a failure, in words of Veranda or marked as those of Subyard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cause {
    pub text: String,
    /// What helps, if the host says it.
    pub next: Option<String>,
    /// The way out that the host offers.
    pub offer: Option<Offer>,
}

impl<P> Operation<P> {
    /// The host names no yard for a connection that keeps it busy.
    fn explained(&self, refusal: &Refusal) -> String {
        let yard = self.scope.yard.as_deref();
        let yard = yard.filter(|_| refusal.code == "yard-ssh-active");
        yard.map_or_else(|| refusal.explained(), |yard| in_use(yard, &self.task.host))
    }
    /// Why it failed. `offer` makes a button of a refusal if Veranda knows the way out.
    pub fn causes(&self, offer: impl Fn(&Refusal) -> Option<Offer>) -> Causes {
        let mut missing = None;
        let mut causes: Vec<Cause> = vec![];
        let Some(error) = self.failure() else {
            return Causes {
                rows: causes,
                missing,
            };
        };
        // What helps against refused administrator rights depends on the plan and this Veranda, so
        // `explain` has the words. Other refusals have their own, and maybe a way out.
        let refusals = error.refusals.as_ref();
        let own = refusals.is_none_or(|refusals| refusals.root().is_some());
        if let Some(told) = self.root.told.as_ref().filter(|_| own) {
            let text = told.text.clone();
            causes.push(Cause {
                text,
                next: None,
                offer: None,
            });
            return Causes {
                rows: causes,
                missing,
            };
        }
        let mut add = |text: String, next: Option<String>, offer| {
            let cause = Cause { text, next, offer };
            // Several refusals can have the same words and the same way out.
            if !causes.contains(&cause) {
                causes.push(cause);
            }
        };
        let Some(refusals) = &error.refusals else {
            add(error.plain(), None, None);
            // Nothing was named, so the usual reason is worth a look.
            if let Some(first) = self.task.first {
                add(first.into(), None, None);
            }
            return Causes {
                rows: causes,
                missing,
            };
        };
        for refusal in &refusals.items {
            let offer = offer(refusal);
            if refusal.needs_root() {
                missing = Some(NEEDS_ROOT);
            } else if refusal.asks() && offer.is_none() {
                missing = missing.or(Some(NOT_OFFERED));
            }
            add(self.explained(refusal), refusal.help(), offer);
        }
        for more in refusals.left_out() {
            add(more, None, None);
        }
        Causes {
            rows: causes,
            missing,
        }
    }
}

#[cfg(test)]
#[path = "operation_tests.rs"]
mod tests;
