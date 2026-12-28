//! Everything the window says about the administrator password: in the review, in the dialog and
//! after a refusal. The widgets only show it.
use std::collections::VecDeque;
use std::fmt;
use std::time::Instant;
use veranda_lib::askpass::{Asks, Problem, Question, Reply, Unfit};
use veranda_lib::client::{OperationPlan, Step};
use veranda_lib::plan_facts::Privilege;
use veranda_lib::protected::{self, Outcome, Secret};
use veranda_lib::protocol::{NoAuthorization, RootAuthorization, RootUse};
use veranda_lib::refusals::RootRefusal;

/// The step of `init` that can stop for a restart of the host. Subyard names it only as text.
const NETWORK_STEP: &str = "init.stage.network";
const PASSWORD_LABEL: &str = "Password";

/// Whose administrator password it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    Here,
    /// By the name that the user knows.
    Server(&'a str),
}
impl fmt::Display for Place<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Here => "this computer",
            Self::Server(name) => name,
        })
    }
}
impl Place<'_> {
    fn first_word(self) -> String {
        match self {
            Self::Here => "This computer".into(),
            Self::Server(name) => name.into(),
        }
    }
}

/// Why this Veranda cannot ask for the password of this computer. Ask the client each time: it can
/// learn it while an operation runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Obstacle {
    pub helper: Option<Problem>,
    /// Subyard never asks then.
    pub started_over_ssh: bool,
}
impl Obstacle {
    /// `helper` is what [`veranda_lib::client::Client`] reports about its helper program.
    pub fn new(helper: Option<Problem>) -> Self {
        Self {
            helper,
            started_over_ssh: std::env::var_os("SSH_CONNECTION").is_some(),
        }
    }
    fn updated(self) -> bool {
        self.helper == Some(Problem::OtherVersion)
    }
    /// The cause and the way out, as far as Veranda or the owner knows them.
    fn text(self, reason: Option<&NoAuthorization>) -> &'static str {
        if self.started_over_ssh {
            "Veranda was started over SSH, where it cannot ask for the administrator password. Open Veranda on this computer's own desktop, or add this computer as a server."
        } else if matches!(self.helper, Some(Problem::Missing | Problem::Unsafe))
            || reason == Some(&NoAuthorization::UnsafeHelper)
        {
            "The part of Veranda that asks for the administrator password is missing or could be changed by others. Reinstall Veranda."
        } else if self.updated() {
            "Veranda was updated while it was open, so it cannot ask for the administrator password. Restart Veranda and plan again."
        } else {
            "Veranda cannot ask for the administrator password now. Restart Veranda and plan again."
        }
    }
}

/// What a review says about administrator rights before the confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: Option<String>,
    /// The IDs of the steps to mark.
    pub steps: Vec<String>,
    /// The operation can stop for a restart of the host.
    pub restart: Option<String>,
    /// False if the operation cannot get the rights that it needs.
    pub confirm: bool,
}

/// How the password would reach the host of a plan.
enum Way {
    Helper(Obstacle),
    /// Over a stream made for it, if its owner asks for the password.
    Stream(protected::Password),
    /// The host does not take one, for this reason.
    Closed(String),
}

impl Notice {
    /// For a plan of an ordinary session.
    pub fn of_session(plan: &OperationPlan, place: Place, obstacle: Obstacle) -> Self {
        let way = match (place, plan.no_password()) {
            (_, Some(answer)) => Way::Closed(answer.text.clone()),
            (Place::Here, None) => Way::Helper(obstacle),
            // Such a plan is made again on a stream before its review.
            (Place::Server(_), None) => Way::Stream(protected::Password::NotNeeded),
        };
        Self::new(plan.privilege(), plan.steps(), place, &way)
    }
    /// For a plan of a `RootPassword` stream.
    pub fn of_stream(plan: &protected::Plan, place: Place) -> Self {
        let review = plan.review();
        let way = Way::Stream(plan.password());
        Self::new(review.privilege(), review.steps(), place, &way)
    }

    fn new(privilege: Option<&Privilege>, steps: &[Step], place: Place, way: &Way) -> Self {
        let mut notice = Self::rights(privilege, steps, place, way);
        let asked = match way {
            Way::Stream(asked) => *asked != protected::Password::NotNeeded,
            Way::Helper(_) => privilege.is_some_and(|privilege| {
                privilege.root != RootUse::None
                    && privilege.authorization == Some(RootAuthorization::Prompt)
            }),
            Way::Closed(_) => false,
        };
        notice.restart = restart(steps, place, asked);
        notice
    }
    fn rights(privilege: Option<&Privilege>, steps: &[Step], place: Place, way: &Way) -> Self {
        let mut notice = Self {
            text: None,
            steps: vec![],
            restart: None,
            confirm: true,
        };
        if let Way::Stream(asked @ (protected::Password::Needed | protected::Password::Optional)) =
            way
        {
            let mut text = format!("After you confirm, Veranda asks for the administrator password of {place} and sends it once.");
            if *asked == protected::Password::Optional {
                text.push_str(" The operation may turn out not to need it.");
            }
            notice.text = Some(text);
        }
        let Some(privilege) = privilege.filter(|privilege| privilege.root != RootUse::None) else {
            return notice;
        };
        notice.steps = steps
            .iter()
            .map(Step::id)
            .filter(|id| privilege.steps.iter().any(|step| step == id))
            .map(str::to_owned)
            .collect();
        if notice.text.is_some() {
            return notice;
        }
        // What a newer Subyard says is no promise that the rights are needed.
        let required = privilege.root == RootUse::Required;
        let marked = if notice.steps.is_empty() {
            "some steps"
        } else {
            "the marked steps"
        };
        notice.text = Some(match (&privilege.authorization, way) {
            (Some(RootAuthorization::Ready), _) => {
                let uses = if required { "Uses" } else { "May use" };
                format!("{uses} administrator rights for {marked}. No password is asked.")
            }
            (Some(RootAuthorization::Unavailable), _)
                if privilege.reason.as_ref() == Some(&NoAuthorization::NoSudo) =>
            {
                notice.confirm = !required;
                let place = place.first_word();
                format!("{place} has no sudo, so Subyard cannot do {marked}.")
            }
            (_, Way::Closed(answer)) => {
                format!("Subyard needs administrator rights for {marked}, but Veranda cannot send a password to {place}. {answer}")
            }
            (_, Way::Helper(obstacle)) if obstacle.updated() => {
                notice.confirm = !required;
                obstacle.text(None).into()
            }
            (Some(RootAuthorization::Unavailable), Way::Helper(obstacle))
                if *obstacle != Obstacle::default()
                    || matches!(
                        privilege.reason.as_ref(),
                        Some(NoAuthorization::NoHelper | NoAuthorization::UnsafeHelper)
                    ) =>
            {
                notice.confirm = !required;
                obstacle.text(privilege.reason.as_ref()).into()
            }
            (Some(RootAuthorization::Prompt), Way::Helper(_)) => {
                let asks = if required { "Asks" } else { "May ask" };
                format!("{asks} for the administrator password of {place}, for {marked}.")
            }
            _ => format!("Subyard may need administrator rights on {place} for {marked}."),
        });
        notice
    }
}

/// Taken from the plan, because the refusal that follows has no code.
fn restart(steps: &[Step], place: Place, asked: bool) -> Option<String> {
    let stops = steps.iter().any(|step| {
        step.id() == NETWORK_STEP && step.decision() != "skip" && step.desired().contains("reboot")
    });
    stops.then(|| {
        let first = place.first_word();
        let password = if asked {
            "is asked once more"
        } else {
            "can be needed after the restart"
        };
        format!("{first} may have to be restarted during this operation. The operation then stops. Restart {place} and plan again; the administrator password {password}.")
    })
}

/// An operation as its password dialog names it. Kept from the confirmation of its plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub operation: String,
    /// What it does, to follow "To": "create your first yard".
    pub purpose: String,
    /// What its administrator steps do.
    pub steps: Vec<String>,
}
impl Work {
    pub fn new(plan: &OperationPlan, purpose: &str) -> Self {
        Self {
            operation: plan.operation_id.clone(),
            purpose: purpose.into(),
            steps: administrator_steps(plan.privilege(), plan.steps()),
        }
    }
}
fn administrator_steps(privilege: Option<&Privilege>, steps: &[Step]) -> Vec<String> {
    let named = privilege.map_or(&[][..], |privilege| &privilege.steps);
    steps
        .iter()
        .filter(|step| step.decision() != "skip" && named.iter().any(|id| id == step.id()))
        .map(|step| step.consequence().unwrap_or(step.desired()).to_owned())
        .collect()
}

/// The content of the one password dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub title: &'static str,
    pub intro: String,
    pub steps: Vec<String>,
    /// Of the one hidden field.
    pub label: String,
    /// Why it is shown again.
    pub error: Option<&'static str>,
    pub note: String,
    /// The operations that wait for it.
    pub operations: Vec<String>,
    /// When the plan behind it can no longer be confirmed.
    pub expires: Option<Instant>,
}
impl Dialog {
    /// For a question of this computer. `works` may have other operations too.
    pub fn local(question: &Question, works: &[Work]) -> Self {
        let waiting: Vec<_> = works
            .iter()
            .filter(|work| question.operations.contains(&work.operation))
            .collect();
        Self {
            label: match &question.asks {
                Asks::Password => PASSWORD_LABEL.into(),
                Asks::Other(text) if text.is_empty() => "Answer".into(),
                Asks::Other(text) => text.clone(),
            },
            error: question
                .repeated
                .then_some("The answers were not accepted. Try again."),
            operations: question.operations.clone(),
            ..Self::new(
                Place::Here,
                &waiting,
                "Veranda hands it to the system and does not keep it.".into(),
            )
        }
    }
    /// For a confirmed plan of a server, which [`protected::Plan::expires`] at this time.
    pub fn server(name: &str, work: &Work, expires: Instant) -> Self {
        let note = format!("The password goes to {name} over the connection that Veranda has checked, once and for this operation only. Neither side keeps it.");
        Self {
            expires: Some(expires),
            ..Self::new(Place::Server(name), &[work], note)
        }
    }
    fn new(place: Place, works: &[&Work], note: String) -> Self {
        let mut steps: Vec<String> = vec![];
        for step in works.iter().flat_map(|work| &work.steps) {
            if !steps.contains(step) {
                steps.push(step.clone());
            }
        }
        let purposes: Vec<_> = works.iter().map(|work| work.purpose.as_str()).collect();
        let intro = match (purposes.is_empty(), steps.is_empty()) {
            (true, _) => format!("Subyard needs administrator rights on {place}."),
            (_, true) => format!(
                "To {} on {place}, Subyard needs administrator rights.",
                purposes.join(" and to ")
            ),
            _ => format!("To {} on {place}, Subyard will:", purposes.join(" and to ")),
        };
        Self {
            title: "Administrator password needed",
            intro,
            steps,
            label: PASSWORD_LABEL.into(),
            error: None,
            note,
            operations: works.iter().map(|work| work.operation.clone()).collect(),
            expires: None,
        }
    }
}

/// Beside the field while its content cannot be sent.
pub fn unfit(unfit: Unfit) -> &'static str {
    match unfit {
        Unfit::Empty => "Type the answer to continue.",
        Unfit::TooLong => "This is longer than the computer accepts.",
        Unfit::LineEnd => "An answer cannot contain a line break.",
    }
}

/// Which dialog of the queue it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// The number of a question of this computer.
    Question(u64),
    /// The operation of a plan on a stream.
    Stream(String),
}
struct Entry {
    key: Key,
    dialog: Dialog,
    reply: Reply,
}
/// The password dialogs of one window. Only the first is shown; the others wait in order.
#[derive(Default)]
pub struct Queue {
    entries: VecDeque<Entry>,
}
impl Queue {
    pub fn add(&mut self, key: Key, dialog: Dialog, reply: Reply) {
        self.entries.push_back(Entry { key, dialog, reply });
    }
    /// What the window shows now.
    pub fn front(&self) -> Option<(&Key, &Dialog)> {
        self.entries
            .front()
            .map(|entry| (&entry.key, &entry.dialog))
    }
    /// Sends the answer and ends the dialog. An unfit value leaves it open. A dialog that is
    /// gone meanwhile takes nothing.
    pub fn answer(&mut self, key: &Key, value: Secret) -> Result<(), Unfit> {
        let Some(entry) = self.entries.iter().find(|entry| &entry.key == key) else {
            return Ok(());
        };
        entry.reply.check(&value)?;
        self.take(key).map_or(Ok(()), |entry| {
            entry.reply.send(value).map_err(|(_, unfit)| unfit)
        })
    }
    /// The user closed the dialog. Returns the operations that end with it, for
    /// [`dialog_cancelled`].
    pub fn cancel(&mut self, key: &Key) -> Vec<String> {
        self.take(key)
            .map_or_else(Vec::new, |entry| entry.dialog.operations)
    }
    /// Nobody waits for the answer any more. Returns whether there was such a dialog.
    pub fn remove(&mut self, key: &Key) -> bool {
        self.take(key).is_some()
    }
    /// When to call [`Self::expire`] next. `None` needs no timer.
    pub fn expiry(&self) -> Option<Instant> {
        self.entries
            .iter()
            .filter_map(|entry| entry.dialog.expires)
            .min()
    }
    /// Ends the dialogs whose plan expired. Returns their operations, for [`plan_expired`].
    pub fn expire(&mut self, now: Instant) -> Vec<String> {
        let mut expired = vec![];
        self.entries.retain(|entry| {
            let ends = entry.dialog.expires.is_some_and(|expires| expires <= now);
            if ends {
                expired.extend(entry.dialog.operations.iter().cloned());
            }
            !ends
        });
        expired
    }
    /// The stream of this dialog ended, as [`veranda_lib::askpass::for_stream`] tells. `None` if
    /// the dialog has ended before.
    pub fn lose(&mut self, key: &Key, now: Instant) -> Option<Told> {
        let expires = self.take(key)?.dialog.expires;
        // The end of its time ends the stream too.
        Some(match expires {
            Some(expires) if expires <= now => plan_expired(),
            _ => stream_lost(),
        })
    }
    /// The window closes.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    fn take(&mut self, key: &Key) -> Option<Entry> {
        let place = self.entries.iter().position(|entry| &entry.key == key)?;
        self.entries.remove(place)
    }
}

/// The one button beside the end of an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    PlanAgain,
    /// Plans on a stream that takes the password.
    EnterPassword,
    /// Reads the current state of the host.
    Refresh,
}
impl Next {
    pub fn label(self) -> &'static str {
        match self {
            Self::PlanAgain => "Plan again",
            Self::EnterPassword => "Enter the password and plan again",
            Self::Refresh => "Refresh",
        }
    }
}
/// How an operation without the needed rights ended, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub text: String,
    pub next: Next,
}
impl Told {
    fn new(cause: &str, rest: &str, next: Next) -> Self {
        Self {
            text: format!("{cause} {rest}"),
            next,
        }
    }
}
const STAY_DONE: &str = "Steps that were completed stay done.";
const UNCHANGED: &str = "Nothing was changed.";
/// While an operation runs on a stream: there is no progress to show between start and end.
pub const SERVER_RUNS: &str =
    "The server checks the password and runs the operation. It reports nothing before the end.";

/// What was known about the password when the plan was made. Kept to explain a refusal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub reason: Option<NoAuthorization>,
    /// Why the host takes no password.
    pub closed: Option<String>,
}
impl Known {
    pub fn new(plan: &OperationPlan) -> Self {
        Self {
            reason: plan
                .privilege()
                .and_then(|privilege| privilege.reason.clone()),
            closed: plan.no_password().map(|answer| answer.text.clone()),
        }
    }
}

/// The owner's own next step is a command for a terminal, so it is not part of the text. The
/// obstacle is the one of now, not of the plan.
pub fn refused(refusal: RootRefusal, place: Place, known: &Known, obstacle: Obstacle) -> Told {
    let (cause, next) = cause(refusal, place, known, obstacle);
    Told::new(&cause, STAY_DONE, next)
}
/// The user closed the dialog, which cancelled the operation.
pub fn dialog_cancelled() -> Told {
    Told::new(
        "You cancelled the password dialog.",
        STAY_DONE,
        Next::PlanAgain,
    )
}
/// The plan of a server expired while its dialog waited.
pub fn plan_expired() -> Told {
    Told::new("The plan expired.", UNCHANGED, Next::PlanAgain)
}
/// The stream of a server ended while its dialog waited.
fn stream_lost() -> Told {
    Told::new(
        "The connection to the server was lost.",
        UNCHANGED,
        Next::PlanAgain,
    )
}
/// How the operation of a server's stream ended. `None` if it is done. `given` tells whether the
/// user gave a password for it.
pub fn ended(outcome: &Outcome, server: &str, known: &Known, given: bool) -> Option<Told> {
    let place = Place::Server(server);
    let (error, rest) = match outcome {
        Outcome::Done(_) => return None,
        Outcome::Unchanged(error) => (error, UNCHANGED),
        Outcome::Unknown(error) => (error, STAY_DONE),
    };
    if let Some(refusal) = error.refusals.as_ref().and_then(|refusals| refusals.root()) {
        if given && refusal == RootRefusal::Unavailable && matches!(outcome, Outcome::Unknown(_)) {
            let text = format!("The password was used, but a step on {place} still got no administrator rights. The result is unknown: read the current state before you plan again.");
            return Some(Told::new(&text, rest, Next::Refresh));
        }
        let (cause, next) = cause(refusal, place, known, Obstacle::default());
        return Some(Told::new(&cause, rest, next));
    }
    let cause = match (outcome, error.code.as_str()) {
        (Outcome::Unchanged(_), "cancelled") => "The operation was cancelled.".into(),
        // Its time passed or its session ended.
        (Outcome::Unchanged(_), "plan_stale") => "The plan is no longer valid.".into(),
        (Outcome::Unchanged(_), "protected_value_refused" | "protected_value_invalid") => {
            format!("{} did not take the password.", place.first_word())
        }
        _ => error.detail(),
    };
    Some(Told::new(&cause, rest, Next::PlanAgain))
}
fn cause(refusal: RootRefusal, place: Place, known: &Known, obstacle: Obstacle) -> (String, Next) {
    let text: String = match (refusal, place) {
        // Its helper got no answer from this window, which counts as a failed try.
        (RootRefusal::Unavailable | RootRefusal::Failed, Place::Here) if obstacle.updated() => {
            obstacle.text(None).into()
        }
        (RootRefusal::Unavailable, _) if known.closed.is_some() => {
            let answer = known.closed.as_deref().unwrap_or_default();
            format!("Veranda cannot send the administrator password to {place}. {answer}")
        }
        (RootRefusal::Unavailable, _) if known.reason == Some(NoAuthorization::NoSudo) => {
            format!("{} has no sudo.", place.first_word())
        }
        (RootRefusal::Unavailable, Place::Here) => {
            obstacle.text(known.reason.as_ref()).into()
        }
        (RootRefusal::Unavailable, Place::Server(_)) => {
            let text = "This server needs the administrator password.";
            return (text.into(), Next::EnterPassword);
        }
        (RootRefusal::Failed, Place::Here) => {
            "The password was not accepted, or this account may not use administrator rights.".into()
        }
        (RootRefusal::Failed, Place::Server(_)) => {
            "The password is wrong, or the server asks for more than a password, which Veranda cannot answer. Check it before the next try: a wrong password can count twice towards locking the account.".into()
        }
        (RootRefusal::TimedOut, Place::Here) => {
            "Nobody answered the password dialog within two minutes.".into()
        }
        (RootRefusal::TimedOut, Place::Server(_)) => {
            "The server got no answer in time.".into()
        }
        (RootRefusal::NotSessionWide, _) => {
            let place = match place {
                Place::Here => "this computer",
                Place::Server(_) => "this server",
            };
            format!("The sudo policy of {place} does not keep the permission for the whole operation, so Veranda cannot run it here.")
        }
    };
    (text, Next::PlanAgain)
}

#[cfg(test)]
#[path = "password_tests.rs"]
mod tests;
