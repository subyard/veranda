//! Protected streams: one operation whose secret passes as raw bytes beside a session.
//!
//! One engine process carries one plan, its confirmation, the bytes and the final response.
//! The bytes never enter a frame, an argument, a log or an error. A stream never sends again:
//! after an [`Outcome::Unknown`] the caller reads the current state and plans anew.
use super::exchange::{End, Exchange, Progress};
use super::input::Input;
use super::*;
use crate::actions::Chosen;
use crate::client::{validate_execution, OperationPlan, VerandaEvent};
use crate::follow_ups::{self, FollowUp};
use crate::ssh::RpcMode;
use crate::vocabulary::EventName;
use std::sync::atomic::compiler_fence;
use std::sync::PoisonError;

/// The most bytes a stream carries, in either direction: the contract's `inputBytes` maximum.
pub(crate) const MAX_BYTES: usize = 1024 * 1024;

/// Secret bytes on their way to or from an owner. They are overwritten when dropped and have
/// no `Debug`, `Clone` or `Serialize`. The pipe, the kernel and ssh hold copies of their own.
pub struct Secret(Vec<u8>);

impl Secret {
    /// Takes the bytes over without copying them. A password has no line end.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
    /// Reads at most `size` bytes into their final place, so that no copy of them is left behind.
    pub(crate) fn read(mut source: impl Read, size: usize) -> std::io::Result<Self> {
        let mut secret = Self::new(vec![0; size]);
        let mut filled = 0;
        while filled < size {
            match source.read(&mut secret.0[filled..]) {
                Ok(0) => break,
                Ok(count) => filled += count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        secret.0.truncate(filled);
        Ok(secret)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// The bytes themselves, to hand them on once. Do not keep or log them.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
    /// To fill the bytes in place, so that no other buffer holds them.
    #[cfg(target_os = "linux")]
    pub(crate) fn expose_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        // The spare capacity can hold what the caller removed.
        let start = self.0.as_mut_ptr();
        for offset in 0..self.0.capacity() {
            // SAFETY: the offset is within the allocation, and any byte may be written there.
            unsafe { start.add(offset).write_volatile(0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

/// What a protected stream is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `keys add`, `keys rotate` or `keys resolve --rotate` with the value.
    Credential,
    /// `profile setup ID --field NAME=VALUE...` with the profile's credential.
    ProfileSetup,
    /// The verb of a `pairing-link` client, which returns its link.
    PairingLink,
    /// Any operation of an ordinary session, with the password for its root steps.
    RootPassword,
}

impl Kind {
    /// What the owner must offer for it.
    pub fn function(self) -> Function {
        match self {
            Self::Credential => Function::Credentials,
            Self::ProfileSetup => Function::ProfileConnection,
            Self::PairingLink => Function::PairingLinks,
            Self::RootPassword => Function::RootPassword,
        }
    }
    pub(crate) fn mode(self) -> RpcMode {
        match self {
            Self::RootPassword => RpcMode::RootPassword,
            _ => RpcMode::ProtectedInput,
        }
    }
    /// The operation stores the bytes, so without them it changes nothing.
    fn stores_value(self) -> bool {
        matches!(self, Self::Credential | Self::ProfileSetup)
    }
}

pub struct Request {
    pub kind: Kind,
    pub connection: Option<String>,
    pub yard: Option<String>,
    pub command: String,
    /// Shown, logged and stored by the owner: never put a secret here.
    pub arguments: Vec<String>,
    /// What was chosen for it, if the arguments only name that.
    pub chosen: Option<Chosen>,
}

/// Whether to ask the user for the administrator password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Password {
    NotNeeded,
    Needed,
    /// The owner cannot tell whether a step will need it.
    Optional,
}

/// How a confirmed operation ended.
pub enum Outcome {
    /// The host confirmed the result. Only a pairing returns a secret: its link.
    Done(Option<Secret>),
    Unchanged(NativeError),
    /// The operation may have taken effect. Read the current state before another try.
    Unknown(NativeError),
}

#[derive(Clone, Copy)]
pub(crate) struct Limits {
    plan: Duration,
    ready: Duration,
    bytes: Duration,
    result: Duration,
    /// The final response of a root operation, as long as in a session.
    root_result: Duration,
    grace: Grace,
}
pub(crate) const LIMITS: Limits = Limits {
    plan: PLAN_LIMIT,
    ready: Duration::from_secs(40),
    bytes: Duration::from_secs(30),
    result: Duration::from_secs(600),
    root_result: Duration::from_secs(3600),
    grace: GRACE,
};
/// How long the answer is awaited beyond the bounded end of the process.
const MARGIN: Duration = Duration::from_secs(5);
const TIMEOUT: mpsc::RecvTimeoutError = mpsc::RecvTimeoutError::Timeout;

/// Cancels one stream, also while it is being planned. Each plan needs a new one.
#[derive(Default)]
pub struct Cancel(Mutex<Bound>);
#[derive(Default)]
enum Bound {
    #[default]
    Unused,
    Starting,
    Stream(Weak<Engine>, Grace),
    Cancelled,
}
impl Cancel {
    /// Closes the owner's input, which cancels the operation at any time. Never waits:
    /// `plan_protected` or `confirm` then returns what the owner answered. A plan that is
    /// not executed yet never will be.
    pub fn cancel(&self) {
        let before = std::mem::replace(&mut *self.bound(), Bound::Cancelled);
        if let Bound::Stream(engine, grace) = before {
            if let Some(engine) = engine.upgrade() {
                end(engine, grace, End::Cancelled);
            }
        }
    }
    fn bound(&self) -> std::sync::MutexGuard<'_, Bound> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Takes this handle for one stream.
    fn claim(&self) -> Result<(), NativeError> {
        let mut bound = self.bound();
        match *bound {
            Bound::Unused => *bound = Bound::Starting,
            Bound::Cancelled => return Err(cancelled()),
            _ => {
                return Err(NativeError::new(
                    "cancel_already_used",
                    "Veranda could not start this operation. Nothing was sent; try again.",
                ))
            }
        }
        Ok(())
    }
    fn attach(&self, engine: &Arc<Engine>, grace: Grace) -> Result<(), NativeError> {
        let mut bound = self.bound();
        if matches!(*bound, Bound::Cancelled) {
            return Err(cancelled());
        }
        *bound = Bound::Stream(Arc::downgrade(engine), grace);
        Ok(())
    }
}

/// Closes the input now and ends the process within its bounds in the background.
fn end(engine: Arc<Engine>, grace: Grace, cause: End) {
    if let Some(exchange) = &engine.exchange {
        exchange.end(cause);
    }
    engine.retire();
    thread::spawn(move || engine.close_within(grace));
}

/// Asked right before the plan is executed.
type Admit = Box<dyn Fn() -> Result<(), NativeError> + Send>;
/// Told after an execution, before anybody hears of its end. Returns what is known about that beside
/// the outcome, and what comes after everybody has heard of it.
type Finished =
    Box<dyn FnOnce(Vec<FollowUp>, Option<&NativeError>) -> (VerandaEvent, After) + Send>;
type After = Box<dyn FnOnce() + Send>;

/// The end of a confirmed plan.
pub struct Told {
    pub outcome: Outcome,
    /// The event of the owner without that outcome, if the execution was sent: who answered and
    /// what is left to do there.
    pub event: Option<VerandaEvent>,
}

pub(crate) struct Opening<'a> {
    pub command: Command,
    pub kind: Kind,
    pub parameters: Value,
    pub operation_id: String,
    pub processes: &'a Processes,
    pub diagnostics: Option<Arc<DiagnosticLog>>,
    pub limits: Limits,
    pub admit: Admit,
    pub finished: Finished,
}

/// What a plan says about the bytes and about root.
#[derive(Deserialize)]
struct Terms {
    input: Option<Channel>,
    output: Option<Channel>,
    plan: Privileged,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Channel {
    kind: Option<String>,
    max_bytes: usize,
}
#[derive(Deserialize)]
struct Privileged {
    privilege: Option<Privilege>,
}
#[derive(Deserialize)]
struct Privilege {
    root: String,
}

impl Terms {
    /// The input must be the one this stream is for: a credential never answers a
    /// password prompt.
    fn fit(&self, kind: Kind) -> bool {
        let input = self.input.as_ref().map(|input| input.kind.as_deref());
        let fits = match kind {
            Kind::Credential | Kind::ProfileSetup => input == Some(None) && self.output.is_none(),
            Kind::PairingLink => {
                input.is_none()
                    && self
                        .output
                        .as_ref()
                        .is_some_and(|output| output.max_bytes <= MAX_BYTES)
            }
            Kind::RootPassword => {
                matches!(input, None | Some(Some("root-password"))) && self.output.is_none()
            }
        };
        fits && [&self.input, &self.output]
            .into_iter()
            .flatten()
            .all(|channel| channel.max_bytes > 0)
    }
}

/// What the reader hands over; every other event is only progress.
enum Message {
    Answer(Box<Frame>),
    InputReady,
    Output(Secret),
    /// The owner left the contract.
    Broken,
}

enum Step {
    Answer(Value),
    /// The owner's own code decides about the outcome; the error is what is shown.
    Refused(String, NativeError),
    InputReady,
    Output(Secret),
    Broken,
    /// The stream ended without an answer.
    Lost(NativeError),
}

/// A reviewed plan and the open stream that can execute it once. Dropping it closes the
/// stream without waiting.
pub struct Plan {
    engine: Arc<Engine>,
    inbox: mpsc::Receiver<Message>,
    exchange: Arc<Exchange>,
    operation_id: String,
    kind: Kind,
    limits: Limits,
    /// A limit passed, and the process is being ended.
    timed_out: bool,
    reviewed: Option<Reviewed>,
    admit: Option<Admit>,
    finished: Option<Finished>,
}
struct Reviewed {
    plan: OperationPlan,
    expires: Instant,
    terms: Terms,
    /// Dropping it ends the watch.
    expiry: mpsc::Sender<()>,
}

/// Ends a stream whose plan expires unconfirmed.
fn watch_expiry(
    engine: Arc<Engine>,
    exchange: Arc<Exchange>,
    expires: Instant,
) -> mpsc::Sender<()> {
    let (stop, stopped) = mpsc::channel();
    thread::spawn(move || {
        let left = expires.saturating_duration_since(Instant::now());
        if stopped.recv_timeout(left) == Err(TIMEOUT) && exchange.expire() {
            engine.stop();
        }
    });
    stop
}

impl Opening<'_> {
    pub(crate) fn plan(
        self,
        cancel: &Cancel,
        review: impl FnOnce(Value, Ended) -> Result<(OperationPlan, Instant), NativeError>,
    ) -> Result<Plan, NativeError> {
        cancel.claim()?;
        let Spawned {
            child,
            input,
            output,
            end: early,
            shared,
        } = spawn(self.command, "operation.plan", self.diagnostics)?;
        let input = Input::new(input);
        let mut engine = Engine {
            child: Mutex::new(Some(child)),
            outgoing: Mutex::new(None),
            exchange: None,
            shared,
            next_id: AtomicU64::new(1),
        };
        let Ok(input) = input else {
            engine.stop();
            return Err(disconnected());
        };
        let exchange = Arc::new(Exchange::new(input));
        engine.exchange = Some(exchange.clone());
        let (sender, inbox) = mpsc::sync_channel(4);
        let (reader_shared, reader_exchange) = (engine.shared.clone(), exchange.clone());
        let operation = self.operation_id.clone();
        thread::spawn(move || {
            read(
                output,
                &operation,
                &reader_exchange,
                &reader_shared,
                &sender,
            )
        });
        let mut plan = Plan {
            engine: Arc::new(engine),
            inbox,
            exchange,
            operation_id: self.operation_id,
            kind: self.kind,
            limits: self.limits,
            timed_out: false,
            reviewed: None,
            admit: Some(self.admit),
            finished: Some(self.finished),
        };
        self.processes.track(&plan.engine)?;
        cancel.attach(&plan.engine, plan.limits.grace)?;
        let (id, frame) = plan.request("operation.plan", self.parameters);
        let limit = plan.limits.plan;
        plan.send("operation.plan", &id, &frame, limit);
        let raw = match plan.next("operation.plan", &id, limit) {
            Step::Answer(raw) => raw,
            Step::Refused(_, error) => return Err(error),
            Step::Lost(error) if error.code == "disconnected" => {
                return Err(early.cause(&plan.engine).unwrap_or(error));
            }
            Step::Lost(error) => return Err(error),
            Step::InputReady | Step::Output(_) | Step::Broken => return Err(invalid()),
        };
        early.forget();
        let terms = Terms::deserialize(&raw).map_err(|_| invalid())?;
        if !terms.fit(plan.kind) {
            return Err(invalid());
        }
        let (review, expires) = review(raw, Ended(plan.engine.shared.clone()))?;
        plan.reviewed = Some(Reviewed {
            plan: review,
            expires,
            terms,
            expiry: watch_expiry(plan.engine.clone(), plan.exchange.clone(), expires),
        });
        if plan.exchange.ended().is_some() {
            return Err(plan.loss());
        }
        Ok(plan)
    }
}

/// Reads frames, and the announced bytes of a link straight into their final place.
fn read(
    mut output: impl Read,
    operation: &str,
    exchange: &Exchange,
    shared: &Shared,
    inbox: &mpsc::SyncSender<Message>,
) {
    loop {
        let message = match read_frame::<Frame>(&mut output) {
            Err(error) if error.code == "invalid_frame" => Message::Broken,
            Err(_) => break,
            Ok(frame) if frame.version != PROTOCOL_VERSION => Message::Broken,
            Ok(frame) if frame.kind == "response" => {
                shared.answered(&frame.id);
                if exchange.answered() {
                    Message::Answer(Box::new(frame))
                } else {
                    Message::Broken
                }
            }
            Ok(frame) if frame.kind != "event" => Message::Broken,
            Ok(frame) => match EventName::parse(&frame.event) {
                Some(EventName::InputReady | EventName::OutputReady)
                    if frame.operation_id != operation =>
                {
                    Message::Broken
                }
                Some(EventName::InputReady) if exchange.ready() => Message::InputReady,
                Some(EventName::InputReady) => Message::Broken,
                Some(EventName::OutputReady) => match frame.data["outputBytes"].as_u64() {
                    Some(size) if exchange.link(size) => {
                        let mut link = Secret::new(vec![0; size as usize]);
                        if output.read_exact(&mut link.0).is_err() {
                            break;
                        }
                        Message::Output(link)
                    }
                    _ => Message::Broken,
                },
                _ => continue,
            },
        };
        let broken = matches!(message, Message::Broken);
        if broken {
            exchange.end(End::Broken);
        }
        if inbox.send(message).is_err() || broken {
            break;
        }
    }
    exchange.end(End::Closed);
    shared.close();
    // The owner may still unwind an operation; reading on keeps its writes from failing.
    // What it sends now can still be a link.
    let mut rest = Secret::new(vec![0; 4096]);
    while matches!(output.read(&mut rest.0), Ok(1..)) {}
    shared.ended.store(true, Ordering::Release);
}

impl Plan {
    /// What to show before the confirmation.
    pub fn review(&self) -> &OperationPlan {
        &self.reviewed().plan
    }
    /// The most bytes the owner accepts; `None` if it asks for none.
    pub fn max_input(&self) -> Option<usize> {
        let input = self.reviewed().terms.input.as_ref()?;
        Some(input.max_bytes.min(MAX_BYTES))
    }
    /// When it can no longer be confirmed.
    pub fn expires(&self) -> Instant {
        self.reviewed().expires
    }
    /// Tells once, on another thread or at once, that nothing more comes from the owner: it is
    /// lost, the plan expired, or its execution is over.
    pub fn on_end(&self, told: impl FnOnce() + Send + 'static) {
        self.engine.shared.on_end(told);
    }
    /// The value goes to the host to be stored there, and it is no password.
    pub fn stores_value(&self) -> bool {
        self.kind.stores_value()
    }
    /// Whether this plan needs the administrator password.
    pub fn password(&self) -> Password {
        let terms = &self.reviewed().terms;
        let root = terms
            .plan
            .privilege
            .as_ref()
            .map(|privilege| privilege.root.as_str());
        match (self.kind, &terms.input, root) {
            (Kind::RootPassword, Some(_), Some("required")) => Password::Needed,
            (Kind::RootPassword, Some(_), root) if root != Some("none") => Password::Optional,
            _ => Password::NotNeeded,
        }
    }
    fn reviewed(&self) -> &Reviewed {
        self.reviewed
            .as_ref()
            .expect("a plan is handed out only after its review")
    }

    /// Executes the reviewed plan once and sends or receives its bytes. Blocks until the
    /// owner answered or the stream ended; the value is cleared as soon as it is written. `told`
    /// hears of the end before a new connection can be made because of it.
    pub fn confirm(mut self, value: Option<Secret>, told: impl FnOnce(Told)) {
        let mut finished = None;
        let outcome = self.carry_out(value, &mut finished);
        drop(self);
        let (event, after) = finished.unzip();
        told(Told { outcome, event });
        if let Some(after) = after {
            after();
        }
    }
    fn carry_out(
        &mut self,
        value: Option<Secret>,
        ended: &mut Option<(VerandaEvent, After)>,
    ) -> Outcome {
        if let Err(error) = self.accepts(value.as_ref()) {
            return Outcome::Unchanged(error);
        }
        let Some(reviewed) = self.reviewed.take() else {
            return Outcome::Unchanged(crate::client::expired());
        };
        if let Some(Err(error)) = self.admit.as_ref().map(|admit| admit()) {
            return Outcome::Unchanged(error);
        }
        let mut parameters = json!({"confirmed":true,"digest":reviewed.plan.digest});
        if let Some(value) = &value {
            parameters["inputBytes"] = json!(value.len());
        }
        let (id, frame) = self.request("operation.execute", parameters);
        // Counted first, so that a shutdown in between gives the operation its time.
        if let Ok(mut executing) = self.engine.shared.executing.lock() {
            executing.insert(id.clone(), self.operation_id.clone());
        }
        let max_link = reviewed.terms.output.map_or(0, |output| output.max_bytes);
        let limit = self.limits.ready;
        // The expiry is checked in this admission, after everything that can wait.
        if !self
            .exchange
            .execute(reviewed.expires, value.is_some(), max_link)
            || self.send("operation.execute", &id, &frame, limit) == Progress::Nothing
        {
            self.engine.shared.answered(&id);
            return Outcome::Unchanged(self.loss());
        }
        drop(reviewed.expiry);
        let mut follow_ups = vec![];
        let outcome = self.exchange(&id, value, &mut follow_ups);
        if let Some(finished) = self.finished.take() {
            let error = match &outcome {
                Outcome::Done(_) => None,
                Outcome::Unknown(error) | Outcome::Unchanged(error) => Some(error),
            };
            *ended = Some(finished(follow_ups, error));
        }
        outcome
    }

    fn accepts(&self, value: Option<&Secret>) -> Result<(), NativeError> {
        let fits = match (value, self.max_input()) {
            (Some(value), Some(limit)) => {
                (1..=limit).contains(&value.len())
                    && (self.kind != Kind::RootPassword || self.password() != Password::NotNeeded)
            }
            (Some(_), None) => false,
            (None, _) => !self.kind.stores_value(),
        };
        if fits {
            Ok(())
        } else {
            Err(NativeError::new(
                "protected_value_invalid",
                "The value is empty, too long or not asked for. Nothing was sent: review a new plan.",
            ))
        }
    }

    fn exchange(
        &mut self,
        id: &str,
        mut value: Option<Secret>,
        follow_ups: &mut Vec<FollowUp>,
    ) -> Outcome {
        const METHOD: &str = "operation.execute";
        let announced = value.is_some();
        let (mut sent, mut link) = (Progress::Nothing, None);
        loop {
            let limit = if value.is_some() {
                self.limits.ready
            } else if self.kind == Kind::RootPassword {
                self.limits.root_result
            } else {
                self.limits.result
            };
            let (code, error) = match self.next(METHOD, id, limit) {
                Step::InputReady => {
                    let Some(value) = value.take() else {
                        self.broken(METHOD, id);
                        return unknown(&invalid());
                    };
                    // An exchange that has ended meanwhile does not take the bytes.
                    sent = self.send(METHOD, id, value.expose(), self.limits.bytes);
                    continue;
                }
                Step::Output(bytes) => {
                    link = Some(bytes);
                    continue;
                }
                Step::Answer(result) => {
                    let complete = (sent == Progress::All) == announced
                        && link.is_some() == (self.kind == Kind::PairingLink)
                        && validate_execution(&result, &self.operation_id).is_ok();
                    if complete {
                        *follow_ups = follow_ups::parse(&result);
                        return Outcome::Done(link);
                    }
                    self.broken(METHOD, id);
                    return unknown(&invalid());
                }
                Step::Broken => return unknown(&invalid()),
                Step::Refused(code, error) => (Some(code), error),
                Step::Lost(error) => (None, error),
            };
            let code = code.as_deref();
            let sent = sent != Progress::Nothing;
            return if !unchanged(self.kind, announced && !sent, sent, code, &error) {
                unknown(&error)
            } else if sent && code == Some(ErrorCode::InvalidParams.as_str()) {
                Outcome::Unchanged(NativeError {
                    refusals: error.refusals,
                    ..NativeError::new(
                        "protected_value_refused",
                        "The host did not accept the value, so nothing was changed. Check it, then review a new plan.",
                    )
                })
            } else {
                Outcome::Unchanged(error)
            };
        }
    }

    /// The ID and the encoded frame of a request.
    fn request(&self, method: &str, params: Value) -> (String, Vec<u8>) {
        let id = self.engine.request_id();
        let mut frame = vec![];
        // A request over the frame limit stays empty and is not sent.
        let _ = write_frame(
            &mut frame,
            &json!({"version":PROTOCOL_VERSION,"type":"request","id":id,"method":method,"operationId":self.operation_id,"params":params}),
        );
        (id, frame)
    }
    /// When the limit passes, the process is ended too.
    fn send(&mut self, method: &str, id: &str, bytes: &[u8], limit: Duration) -> Progress {
        let progress = self.exchange.send(bytes, limit);
        if progress != Progress::All && self.exchange.ended() == Some(End::TimedOut) {
            self.time_out(method, id);
        }
        progress
    }

    /// The next message for this request. When its limit passes, the input is closed, and
    /// the owner's answer to that still counts.
    fn next(&mut self, method: &str, id: &str, limit: Duration) -> Step {
        let grace = self.limits.grace;
        let unwinding = grace.operation + grace.terminate + MARGIN;
        let mut limit = if self.timed_out { unwinding } else { limit };
        let message = loop {
            match receive(&self.inbox, limit) {
                Ok(message) => break message,
                Err(TIMEOUT) if !self.timed_out => {
                    self.time_out(method, id);
                    limit = unwinding;
                }
                Err(_) => {
                    let error = self.loss();
                    self.engine.shared.record_failure(method, id, &error);
                    return Step::Lost(error);
                }
            }
        };
        match message {
            Message::InputReady => Step::InputReady,
            Message::Output(link) => Step::Output(link),
            Message::Answer(frame) if frame.id == id && frame.operation_id == self.operation_id => {
                match (frame.result, frame.error) {
                    (Some(result), None) => Step::Answer(result),
                    (None, Some(fault)) => {
                        let error = owner_fault(&fault, &self.engine.shared, method, id);
                        Step::Refused(fault.code, error)
                    }
                    _ => self.broken(method, id),
                }
            }
            Message::Answer(_) | Message::Broken => self.broken(method, id),
        }
    }
    fn broken(&self, method: &str, id: &str) -> Step {
        self.engine.shared.record_failure(method, id, &invalid());
        Step::Broken
    }
    fn time_out(&mut self, method: &str, id: &str) {
        self.timed_out = true;
        self.engine.shared.record_failure(method, id, &timed_out());
        end(self.engine.clone(), self.limits.grace, End::TimedOut);
    }
    /// Why there is no answer.
    fn loss(&self) -> NativeError {
        match self.exchange.ended() {
            Some(End::Cancelled) => cancelled(),
            Some(End::TimedOut) => timed_out(),
            Some(End::Expired) => crate::client::expired(),
            Some(End::Broken) => invalid(),
            Some(End::Closed) | None => disconnected(),
        }
    }
}

impl Drop for Plan {
    fn drop(&mut self) {
        // What the hooks hold may close a session, which must not block here either.
        let held = (
            self.admit.take(),
            self.finished.take(),
            self.reviewed.take(),
        );
        let (engine, grace) = (self.engine.clone(), self.limits.grace);
        engine.retire();
        thread::spawn(move || {
            engine.close_within(grace);
            drop(held);
        });
    }
}

/// Whether nothing was changed after `operation.execute` was sent. `waiting` says that bytes
/// were announced and none was handed over. `code` is the owner's own error code, or `None` if
/// the stream ended without an answer. Then a root operation is unknown, whoever closed the
/// input: the contract says so of every lost connection after `operation.execute`.
fn unchanged(
    kind: Kind,
    waiting: bool,
    sent: bool,
    code: Option<&str>,
    error: &NativeError,
) -> bool {
    let Some(code) = code else {
        return waiting && kind.stores_value();
    };
    waiting
        || match ErrorCode::parse(code) {
            Some(
                ErrorCode::PlanBindingInvalid
                | ErrorCode::InvalidParams
                | ErrorCode::InvalidRequest
                | ErrorCode::ConfirmationRequired,
            ) => true,
            // Completed steps of other operations stay done.
            Some(ErrorCode::Cancelled | ErrorCode::DeadlineExceeded) => kind.stores_value(),
            _ => sent && kind == Kind::RootPassword && password_refused(error),
        }
}

/// The owner refused the password before it started the operation. A step that finds no
/// authorization later reports `root-authorization-unavailable`, so that one proves nothing.
fn password_refused(error: &NativeError) -> bool {
    error.refusals.as_ref().is_some_and(|refusals| {
        !refusals.incomplete
            && refusals.omitted == 0
            && refusals.items.iter().all(|refusal| {
                refusal.source == crate::protocol::RefusalSource::Host
                    && matches!(
                        refusal.code.as_str(),
                        "root-authorization-failed"
                            | "root-authorization-timed-out"
                            | "root-authorization-not-session-wide"
                    )
            })
    })
}

/// Keeps the cause but not its text, which may say that nothing was done.
fn unknown(error: &NativeError) -> Outcome {
    Outcome::Unknown(NativeError {
        refusals: error.refusals.clone(),
        ..NativeError::new(
            error.code.clone(),
            "Veranda does not know whether this took effect. Refresh and look at the state of the host before you try again.",
        )
    })
}
fn timed_out() -> NativeError {
    NativeError::new(
        "rpc_timeout",
        "The host did not answer in time. Refresh before you try again.",
    )
}

#[cfg(test)]
#[path = "protected_tests.rs"]
pub(crate) mod protected_tests;
