//! Everything the window says about the administrator password: in the review, in the dialog and
//! after a refusal. The widgets only show it.
use crate::operation::{whether, Consequence};
use std::collections::VecDeque;
use std::ops::Range;
use std::time::Instant;
use veranda_lib::actions::Place;
use veranda_lib::askpass::{Asks, Problem, Question, Reply, Unfit};
use veranda_lib::client::{OperationPlan, Step};
use veranda_lib::local_fleet::NativeError;
use veranda_lib::plan_facts::Privilege;
use veranda_lib::protected::{self, Secret};
use veranda_lib::protocol::{NoAuthorization, RootAuthorization, RootUse};
use veranda_lib::refusals::RootRefusal;
use veranda_lib::words::asked;

/// The step of `init` that can stop for a restart of the host. Subyard names it only as text.
const NETWORK_STEP: &str = "init.stage.network";

/// The host at the start of a sentence.
fn first_word(place: Place) -> String {
    match place {
        Place::Here => "This computer".into(),
        Place::Server(name) => name.into(),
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

/// What a review says about the administrator password before the confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    /// What the password is asked for, in words for the user.
    pub asked_for: Vec<Carried>,
    /// The IDs of the steps to mark.
    pub steps: Vec<String>,
    /// The operation can stop for a restart of the host.
    pub restart: Option<String>,
    /// Why the plan cannot be confirmed: it needs rights that it cannot get.
    pub obstacle: Option<String>,
}

/// A sentence and the IDs of the administrator steps that it stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    pub text: String,
    pub ids: Vec<String>,
}

/// How the password would reach the host of a plan.
enum Way {
    Helper(Obstacle),
    /// Over a stream made for it, if its owner asks for the password.
    Stream(protected::Password),
    /// The session of a server cannot ask. A refusal leads to a plan on a stream.
    Refusal,
    /// The host does not take one, for this reason.
    Closed(String),
}

/// How many steps are named at once. A longer list would push the rest off a small screen.
const FIRST: usize = 3;
/// The first steps, and those that are folded. One alone would take the place of its fold.
pub fn folded(steps: &[String]) -> (&[String], &[String]) {
    let first = if steps.len() > FIRST + 1 {
        FIRST
    } else {
        steps.len()
    };
    steps.split_at(first)
}

impl Notice {
    /// For a plan of an ordinary session.
    pub fn of_session(plan: &OperationPlan, place: Place, obstacle: Obstacle) -> Self {
        let way = match (place, plan.no_password()) {
            (_, Some(answer)) => Way::Closed(answer.text.clone()),
            (Place::Here, None) => Way::Helper(obstacle),
            (Place::Server(_), None) => Way::Refusal,
        };
        Self::new(plan.privilege(), plan.steps(), place, &way)
    }
    /// For a plan of a `RootPassword` stream.
    pub fn of_stream(plan: &protected::Plan, place: Place) -> Self {
        let review = plan.review();
        let way = Way::Stream(plan.password());
        Self::new(review.privilege(), review.steps(), place, &way)
    }

    /// The line of the review. A sentence that the plan has already is marked there and not
    /// repeated.
    pub fn fact(&self, consequences: &[Consequence]) -> String {
        let mut text = self.text.clone();
        let marked: Vec<_> = consequences
            .iter()
            .filter(|told| !self.mark(told).is_empty())
            .flat_map(|told| &told.steps)
            .collect();
        let new = |step: &&Carried| !step.ids.iter().all(|id| marked.contains(&id));
        let rest = self.asked_for.iter().filter(new);
        let rest: Vec<_> = rest.map(|step| step.text.clone()).collect();
        if !marked.is_empty() {
            text.push_str(" What needs it is marked below.");
        }
        if !rest.is_empty() {
            text.push_str(match marked.is_empty() {
                true => " It is for:",
                false => " It is also for:",
            });
        }
        let (first, more) = folded(&rest);
        for step in first {
            text.push_str(&format!("\n• {step}"));
        }
        if !more.is_empty() {
            text.push_str(&format!("\n• {} more, marked in the details", more.len()));
        }
        text
    }
    /// Whether a sentence of the plan needs the rights that the password gives, or nothing. One
    /// that is not told for its steps alone gets no mark that is wrong for some of them: the line
    /// above names the others.
    pub fn mark(&self, told: &Consequence) -> &'static str {
        let needs = |id: &&String| self.asked_for.iter().any(|step| step.ids.contains(id));
        let count = told.steps.iter().filter(needs).count();
        match count {
            0 => "",
            _ if count == told.steps.len() => "Needs administrator rights.",
            _ if !told.of_steps => "",
            1 => "One of these steps needs administrator rights.",
            _ => "Some of these steps need administrator rights.",
        }
    }

    fn new(privilege: Option<&Privilege>, steps: &[Step], place: Place, way: &Way) -> Self {
        let asked = match way {
            Way::Stream(asked) => *asked != protected::Password::NotNeeded,
            Way::Helper(_) => privilege.is_some_and(|privilege| {
                privilege.root != RootUse::None
                    && privilege.authorization == Some(RootAuthorization::Prompt)
            }),
            Way::Refusal | Way::Closed(_) => false,
        };
        let (text, obstacle, asks) = rights(privilege, place, way);
        let named = privilege.filter(|privilege| privilege.root != RootUse::None);
        let named = named.map_or(&[][..], |privilege| &privilege.steps);
        let ids = steps.iter().map(Step::id);
        Self {
            text,
            asked_for: match asks {
                true => administrator_steps(privilege, steps),
                false => vec![],
            },
            steps: ids
                .filter(|id| named.iter().any(|step| step == id))
                .map(str::to_owned)
                .collect(),
            restart: restart(steps, place, asked),
            obstacle,
        }
    }
}

/// The line of the review, why the plan cannot be confirmed, and whether the user is asked. What a
/// newer Subyard says is no promise that the rights are needed, and a plan that says nothing may
/// need them too.
fn rights(
    privilege: Option<&Privilege>,
    place: Place,
    way: &Way,
) -> (String, Option<String>, bool) {
    use protected::Password;
    let root = privilege.map(|privilege| &privilege.root);
    let authorization = privilege.and_then(|privilege| privilege.authorization.as_ref());
    let reason = privilege.and_then(|privilege| privilege.reason.as_ref());
    let required = root == Some(&RootUse::Required);
    let word = if required { "Needed" } else { "May be needed" };
    let asks = |text: String| (format!("{word}. {text}."), None, true);
    // Without the rights a required step fails for certain.
    let blocked = |text: &str, cause: String| {
        let line = format!("{word}, but {text}.");
        if required {
            (line, Some(cause), false)
        } else {
            (format!("{line} {cause}"), None, false)
        }
    };
    let unavailable = authorization == Some(&RootAuthorization::Unavailable);
    match way {
        _ if root == Some(&RootUse::None) => ("Not needed.".into(), None, false),
        Way::Stream(Password::Needed | Password::Optional) => asks(format!(
            "Veranda asks for it after you confirm and sends it to {place} once"
        )),
        _ if authorization == Some(&RootAuthorization::Ready) => (
            format!("Not asked: {place} gives administrator rights without it."),
            None,
            false,
        ),
        _ if unavailable && reason == Some(&NoAuthorization::NoSudo) => blocked(
            "nobody can be asked for it",
            format!(
                "{} has no sudo, so Subyard cannot do the steps that need administrator rights.",
                first_word(place)
            ),
        ),
        Way::Stream(Password::NotNeeded) => {
            (format!("Not asked: {place} wants none now."), None, false)
        }
        Way::Closed(answer) if unavailable => blocked("Veranda cannot send it", answer.clone()),
        Way::Closed(answer) => (
            format!("{word}, but Veranda cannot send it. {answer}"),
            None,
            false,
        ),
        Way::Helper(obstacle) => {
            let refused = matches!(
                reason,
                Some(NoAuthorization::NoHelper | NoAuthorization::UnsafeHelper)
            );
            let known = *obstacle != Obstacle::default();
            if obstacle.updated() || (unavailable && (known || refused)) {
                blocked("Veranda cannot ask for it", obstacle.text(reason).into())
            } else if known {
                // The plan says nothing of it, so the rights may still be there.
                let cause = obstacle.text(None);
                let line = format!("{word}, but Veranda cannot ask for it. {cause}");
                (line, None, false)
            } else {
                asks("Veranda asks for it while the operation runs".into())
            }
        }
        Way::Refusal => {
            asks("The operation then stops, and you can enter it for a new plan".into())
        }
    }
}
/// Taken from the plan, because the refusal that follows has no code.
fn restart(steps: &[Step], place: Place, asked: bool) -> Option<String> {
    let stops = steps.iter().any(|step| {
        step.id() == NETWORK_STEP && step.decision() != "skip" && step.desired().contains("reboot")
    });
    stops.then(|| {
        let first = first_word(place);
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
    /// What it does and where, to follow "To": "create yard web on atlas".
    pub purpose: String,
    /// What its administrator steps do, in words for the user.
    pub steps: Vec<String>,
}
impl Work {
    pub fn new(plan: &OperationPlan, purpose: &str) -> Self {
        Self {
            operation: plan.operation_id.clone(),
            purpose: purpose.into(),
            steps: administrator_steps(plan.privilege(), plan.steps())
                .into_iter()
                .map(|step| step.text)
                .collect(),
        }
    }
}
fn administrator_steps(privilege: Option<&Privilege>, steps: &[Step]) -> Vec<Carried> {
    let named = privilege.map_or(&[][..], |privilege| &privilege.steps);
    let carried = steps
        .iter()
        .filter(|step| step.decision() != "skip" && named.iter().any(|id| id == step.id()));
    let mut told: Vec<Carried> = vec![];
    for step in carried {
        let (text, id) = (whether(step), step.id().to_owned());
        match told.iter_mut().find(|one| one.text == text) {
            Some(one) => one.ids.push(id),
            None => told.push(Carried {
                text,
                ids: vec![id],
            }),
        }
    }
    told
}

/// The content of the one password dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub title: &'static str,
    pub intro: String,
    pub steps: Vec<String>,
    /// What the plan warned about.
    pub warning: String,
    /// Another question of this computer than the one for the password, marked as its words.
    pub question: Option<String>,
    /// Of the one hidden field.
    pub label: String,
    /// Why it is shown again.
    pub error: Option<&'static str>,
    pub note: String,
    /// The operations that wait for it.
    pub operations: Vec<String>,
    /// When the plan behind it can no longer be confirmed.
    pub expires: Option<Instant>,
    /// It asks for a value that the host stores, which can come from a file too.
    pub stored: bool,
}
impl Dialog {
    /// The steps that are shown at once, and those that are folded. Who can read a value is never
    /// folded: the list scrolls, and the field stays below it.
    pub fn lines(&self) -> (&[String], &[String]) {
        if self.stored {
            (&self.steps, &[])
        } else {
            folded(&self.steps)
        }
    }
    /// For a question of this computer. `works` may have other operations too.
    pub fn local<'a>(question: &Question, works: impl IntoIterator<Item = &'a Work>) -> Self {
        let waiting: Vec<_> = works
            .into_iter()
            .filter(|work| question.operations.contains(&work.operation))
            .collect();
        let other = match &question.asks {
            Asks::Password => None,
            Asks::Other(text) => Some(text.clone()),
        };
        let dialog = Self::new(
            Place::Here,
            &waiting,
            "Veranda hands it to the system and does not keep it.".into(),
        );
        Self {
            title: other.as_deref().map_or(dialog.title, title),
            label: match other {
                None => dialog.label,
                Some(_) => "Answer for this computer".into(),
            },
            question: other
                .filter(|text| !text.is_empty())
                .map(|text| asked(&text)),
            error: question
                .repeated
                .then_some("The answers were not accepted. Try again."),
            operations: question.operations.clone(),
            ..dialog
        }
    }
    /// For a confirmed plan of a server, which [`protected::Plan::expires`] at this time.
    pub fn server(name: &str, work: &Work, expires: Instant) -> Self {
        let note = format!("It goes to {name} over the connection that Veranda has checked, once and for this operation only. Neither side keeps it.");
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
        let purposes = purposes.join(" and to ");
        let intro = match (purposes.is_empty(), steps.is_empty()) {
            (true, _) => format!("Subyard needs administrator rights on {place}."),
            (_, true) => format!("To {purposes}, Subyard needs administrator rights on {place}."),
            _ => format!(
                "To {purposes}, Subyard needs administrator rights. With them it does this:"
            ),
        };
        Self {
            title: "Administrator password needed",
            intro,
            steps,
            warning: String::new(),
            question: None,
            label: format!("Administrator password of {place}"),
            error: None,
            note,
            operations: works.iter().map(|work| work.operation.clone()).collect(),
            expires: None,
            stored: false,
        }
    }
}

/// Of another question than the one for the password, which comes in the words of the computer.
fn title(question: &str) -> &'static str {
    let question = question.to_lowercase();
    let code = ["code", "one-time", "otp", "token", "passcode"];
    if code.iter().any(|word| question.contains(word)) {
        "Code needed"
    } else {
        "Answer needed"
    }
}

/// What is typed into the hidden field. The field itself holds only dots: GTK gives its text, and
/// each change of it, to every program that asks for accessible objects.
pub struct Typed {
    bytes: Secret,
    limit: usize,
    /// What the edit that is under way has removed, and from where: a selection is removed before
    /// its replacement comes.
    removed: Option<(usize, Secret)>,
}
impl Typed {
    /// For an answer of at most `limit` bytes.
    pub fn new(limit: usize) -> Self {
        Self {
            bytes: Secret::new(vec![]),
            limit,
            removed: None,
        }
    }
    /// Positions count characters, as those of the field do. An edit that is too long changes
    /// nothing: the error is the range that the field gets back, which it has removed already.
    pub fn insert(&mut self, at: usize, new: &str) -> Result<(), Range<usize>> {
        if self.bytes.len() + new.len() <= self.limit {
            self.replace(at, at, new);
            return Ok(());
        }
        let Some((start, old)) = self.removed.take() else {
            return Err(at..at);
        };
        let old = readable(&old);
        self.replace(start, start, old);
        Err(start..start + old.chars().count())
    }
    pub fn remove(&mut self, start: usize, end: usize) {
        let text = readable(&self.bytes);
        let part = &text[byte(text, start)..byte(text, end.max(start))];
        self.removed = Some((start, Secret::new(part.into())));
        self.replace(start, end, "");
    }
    /// The edit is complete.
    pub fn edited(&mut self) {
        self.removed = None;
    }
    pub fn clear(&mut self) {
        self.bytes = Secret::new(vec![]);
        self.removed = None;
    }
    /// How many characters the field must have.
    pub fn count(&self) -> usize {
        readable(&self.bytes).chars().count()
    }
    /// What the field shows of this range, with a zero byte behind it. It is overwritten when it
    /// is dropped, as the text itself is.
    pub fn shown(&self, range: Range<usize>, plain: bool) -> Secret {
        let text = readable(&self.bytes);
        let part = &text[byte(text, range.start)..byte(text, range.end)];
        let dots = if plain { String::new() } else { dots(part) };
        let part = if plain { part } else { &dots };
        let mut bytes = Vec::with_capacity(part.len() + 1);
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
        Secret::new(bytes)
    }
    /// A copy to send. The field keeps its content until its dialog ends.
    pub fn secret(&self) -> Secret {
        Secret::new(self.bytes.expose().to_vec())
    }
    fn replace(&mut self, start: usize, end: usize, new: &str) {
        let old = readable(&self.bytes);
        let (before, after) = (&old[..byte(old, start)], &old[byte(old, end.max(start))..]);
        // One allocation, so that nothing of it is left behind.
        let mut bytes = Vec::with_capacity(before.len() + new.len() + after.len());
        for part in [before, new, after] {
            bytes.extend_from_slice(part.as_bytes());
        }
        self.bytes = Secret::new(bytes);
    }
}
fn readable(bytes: &Secret) -> &str {
    std::str::from_utf8(bytes.expose()).unwrap_or_default()
}
/// Where the character with this number starts.
fn byte(text: &str, at: usize) -> usize {
    let mut characters = text.char_indices();
    characters.nth(at).map_or(text.len(), |(byte, _)| byte)
}
pub fn dots(text: &str) -> String {
    "●".repeat(text.chars().count())
}

/// An edit that would be longer than an answer may be.
pub const TOO_LONG: &str = "That is too long for this field. Nothing was changed.";
/// The field did not show what would be sent.
pub const EMPTIED: &str = "The field was emptied because of an error. Enter the answer again.";

/// Beside the field while its content cannot be sent.
pub fn unfit(unfit: Unfit) -> &'static str {
    match unfit {
        Unfit::Empty => "The field is empty.",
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
    /// How many bytes the answer to that can have.
    pub fn limit(&self) -> usize {
        self.entries.front().map_or(0, |entry| entry.reply.limit())
    }
    /// Whether this operation waits for an answer.
    pub fn asks_for(&self, operation: &str) -> bool {
        let mut waiting = self.entries.iter().flat_map(|one| &one.dialog.operations);
        waiting.any(|waiting| waiting == operation)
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
/// How an operation without the needed rights ended, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub text: String,
    pub next: Next,
}
impl Told {
    pub(crate) fn new(cause: &str, rest: &str, next: Next) -> Self {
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
/// The user closed the dialog, which cancelled the operation. That of a server had not started.
pub fn dialog_cancelled(started: bool) -> Told {
    let rest = if started { STAY_DONE } else { UNCHANGED };
    Told::new("You cancelled the password dialog.", rest, Next::PlanAgain)
}
/// The plan of a server expired while its dialog waited.
fn plan_expired() -> Told {
    Told::new("The plan expired.", UNCHANGED, Next::PlanAgain)
}
/// The stream of a server ended while its dialog waited.
fn stream_lost() -> Told {
    Told::new(
        "The connection to Subyard was lost.",
        UNCHANGED,
        Next::PlanAgain,
    )
}
/// How the operation of a server's stream failed, with the error of its [`protected::Outcome`].
/// `unchanged` tells that it is no unknown outcome, `given` that the user gave a password for it.
pub fn ended(
    error: &NativeError,
    unchanged: bool,
    server: &str,
    known: &Known,
    given: bool,
) -> Told {
    let place = Place::Server(server);
    let rest = if unchanged { UNCHANGED } else { STAY_DONE };
    if let Some(refusal) = error.refusals.as_ref().and_then(|refusals| refusals.root()) {
        if given && refusal == RootRefusal::Unavailable && !unchanged {
            let text = format!("The password was used, but a step on {place} still got no administrator rights. The result is unknown: read the current state before you plan again.");
            return Told::new(&text, rest, Next::Refresh);
        }
        let (cause, next) = cause(refusal, place, known, Obstacle::default());
        return Told::new(&cause, rest, next);
    }
    let cause = match (unchanged, error.code.as_str()) {
        (true, "cancelled") => "The operation was cancelled.".into(),
        // Its time passed or its session ended.
        (true, "plan_stale") => "The plan is no longer valid.".into(),
        (true, "protected_value_refused" | "protected_value_invalid") => {
            format!("{} did not take the password.", first_word(place))
        }
        _ => error.plain(),
    };
    // After a lost or unexplained end the state of the host comes before another try.
    let next = if unchanged {
        Next::PlanAgain
    } else {
        Next::Refresh
    };
    Told::new(&cause, rest, next)
}
/// The plan said that the host may have to be restarted, and the operation stopped. Subyard gives no
/// reason that Veranda could recognise.
pub fn restart_due(place: Place) -> Told {
    let cause = format!("Subyard gives no reason. If {place} was not restarted since the setup began, restart it and plan again. If it was, plan again.");
    Told::new(&cause, STAY_DONE, Next::PlanAgain)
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
            format!("{} has no sudo.", first_word(place))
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
