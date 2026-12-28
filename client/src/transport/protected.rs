//! Protected streams: one operation whose secret passes as raw bytes beside a session.
//!
//! One engine process carries one plan, its confirmation, the bytes and the final response.
//! The bytes never enter a frame, an argument, a log or an error. A stream never sends again:
//! after an [`Outcome::Unknown`] the caller reads the current state and plans anew.
use super::*;
use crate::client::{reconnect_required, validate_execution, OperationPlan};
use crate::ssh::RpcMode;
use crate::vocabulary::EventName;
use std::sync::atomic::{compiler_fence, AtomicUsize};

/// The most bytes a stream carries, in either direction: the contract's `inputBytes` maximum.
const MAX_BYTES: usize = 1024 * 1024;

/// Secret bytes on their way to or from an owner. They are overwritten when dropped and have
/// no `Debug`, `Clone` or `Serialize`. The pipe, the kernel and ssh hold copies of their own.
pub struct Secret(Vec<u8>);

impl Secret {
    /// Takes the bytes over without copying them. A password has no line end.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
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
    /// The owner verified the operation. Only a pairing returns a secret: its link.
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
    plan: Duration::from_secs(40),
    ready: Duration::from_secs(40),
    bytes: Duration::from_secs(30),
    result: Duration::from_secs(600),
    root_result: Duration::from_secs(3600),
    grace: GRACE,
};
/// How long the answer is awaited beyond the bounded end of the process.
const MARGIN: Duration = Duration::from_secs(5);
const TIMEOUT: mpsc::RecvTimeoutError = mpsc::RecvTimeoutError::Timeout;

/// Cancels one stream, also while it is being planned.
#[derive(Default)]
pub struct Cancel {
    cancelled: Arc<AtomicBool>,
    stream: Mutex<Option<(Weak<Engine>, Grace)>>,
}
impl Cancel {
    /// Closes the owner's input, which cancels the operation at any time. Never waits:
    /// `plan_protected` or `confirm` then returns what the owner answered.
    pub fn cancel(&self) {
        let Ok(mut stream) = self.stream.lock() else {
            return;
        };
        self.cancelled.store(true, Ordering::Release);
        if let Some((engine, grace)) = stream.take() {
            if let Some(engine) = engine.upgrade() {
                end(engine, grace);
            }
        }
    }
    fn attach(&self, engine: &Arc<Engine>, grace: Grace) -> Result<(), NativeError> {
        let mut stream = self.stream.lock().map_err(|_| disconnected())?;
        if self.cancelled.load(Ordering::Acquire) {
            return Err(cancelled());
        }
        *stream = Some((Arc::downgrade(engine), grace));
        Ok(())
    }
}

/// Closes the input now and ends the process within its bounds in the background.
fn end(engine: Arc<Engine>, grace: Grace) {
    engine.retire();
    thread::spawn(move || engine.close_within(grace));
}

/// Asked right before the plan is executed.
type Admit = Box<dyn Fn() -> Result<(), NativeError> + Send>;
/// Told after an execution whether the owner asks for a new session.
type Finished = Box<dyn FnOnce(bool) + Send>;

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
    /// The longest link the reader accepts now.
    max_link: Arc<AtomicUsize>,
    operation_id: String,
    kind: Kind,
    limits: Limits,
    /// A limit passed, and the process is being ended.
    timed_out: bool,
    cancelled: Arc<AtomicBool>,
    reviewed: Option<Reviewed>,
    admit: Option<Admit>,
    finished: Option<Finished>,
}
struct Reviewed {
    plan: OperationPlan,
    expires: Instant,
    terms: Terms,
    expiry: Expiry,
}

/// Ends a stream whose plan expired unconfirmed.
struct Expiry {
    stop: mpsc::Sender<()>,
    watcher: JoinHandle<()>,
}
impl Expiry {
    fn watch(engine: Arc<Engine>, expires: Instant) -> Self {
        let (stop, stopped) = mpsc::channel();
        let watcher = thread::spawn(move || {
            let left = expires.saturating_duration_since(Instant::now());
            if stopped.recv_timeout(left) == Err(TIMEOUT) {
                engine.stop();
            }
        });
        Self { stop, watcher }
    }
    /// Afterwards the watcher ends nothing any more.
    fn stop(self) {
        drop(self.stop);
        let _ = self.watcher.join();
    }
}

impl Opening<'_> {
    pub(crate) fn plan(
        self,
        cancel: &Cancel,
        review: impl FnOnce(Value, Ended) -> Result<(OperationPlan, Instant), NativeError>,
    ) -> Result<Plan, NativeError> {
        let Spawned {
            child,
            mut input,
            output,
            end: early,
            shared,
        } = spawn(self.command, "operation.plan", self.diagnostics)?;
        let max_link = Arc::new(AtomicUsize::new(0));
        let (sender, inbox) = mpsc::sync_channel(4);
        let (reader_shared, limit) = (shared.clone(), max_link.clone());
        let operation = self.operation_id.clone();
        thread::spawn(move || read(output, &operation, &limit, &reader_shared, &sender));
        let (outgoing, writes) = mpsc::sync_channel(4);
        // The end of this thread closes the owner's input. No cancel frame is sent.
        thread::spawn(move || write_queued(&mut input, &writes));
        let mut plan = Plan {
            engine: Arc::new(Engine {
                child: Mutex::new(Some(child)),
                outgoing: Mutex::new(Some(outgoing)),
                shared,
                next_id: AtomicU64::new(1),
            }),
            inbox,
            max_link,
            operation_id: self.operation_id,
            kind: self.kind,
            limits: self.limits,
            timed_out: false,
            cancelled: cancel.cancelled.clone(),
            reviewed: None,
            admit: Some(self.admit),
            finished: Some(self.finished),
        };
        self.processes.track(&plan.engine)?;
        cancel.attach(&plan.engine, plan.limits.grace)?;
        let (id, frame) = plan.request("operation.plan", self.parameters);
        let step = if plan.queue(frame) {
            plan.next("operation.plan", &id, plan.limits.plan)
        } else {
            Step::Lost(plan.loss())
        };
        let raw = match step {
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
            expiry: Expiry::watch(plan.engine.clone(), expires),
        });
        Ok(plan)
    }
}

/// Reads frames, and the announced bytes of a link straight into their final place.
fn read(
    mut output: impl Read,
    operation: &str,
    max_link: &AtomicUsize,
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
                Message::Answer(Box::new(frame))
            }
            Ok(frame) if frame.kind != "event" => Message::Broken,
            Ok(frame) => match EventName::parse(&frame.event) {
                Some(EventName::InputReady | EventName::OutputReady)
                    if frame.operation_id != operation =>
                {
                    Message::Broken
                }
                Some(EventName::InputReady) => Message::InputReady,
                Some(EventName::OutputReady) => {
                    // One link at most, and none before the confirmation.
                    let limit = max_link.swap(0, Ordering::AcqRel) as u64;
                    match frame.data["outputBytes"].as_u64() {
                        Some(size) if (1..=limit).contains(&size) => {
                            let mut link = Secret::new(vec![0; size as usize]);
                            if output.read_exact(&mut link.0).is_err() {
                                break;
                            }
                            Message::Output(link)
                        }
                        _ => Message::Broken,
                    }
                }
                _ => continue,
            },
        };
        let broken = matches!(message, Message::Broken);
        if inbox.send(message).is_err() || broken {
            break;
        }
    }
    shared.closed.store(true, Ordering::Release);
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
    /// owner answered or the stream ended; the value is cleared as soon as it is written.
    pub fn confirm(mut self, value: Option<Secret>) -> Outcome {
        if let Err(error) = self.accepts(value.as_ref()) {
            return Outcome::Unchanged(error);
        }
        let Some(reviewed) = self.reviewed.take() else {
            return Outcome::Unchanged(crate::client::expired());
        };
        reviewed.expiry.stop();
        if Instant::now() >= reviewed.expires {
            return Outcome::Unchanged(crate::client::expired());
        }
        if let Some(Err(error)) = self.admit.as_ref().map(|admit| admit()) {
            return Outcome::Unchanged(error);
        }
        self.max_link.store(
            reviewed.terms.output.map_or(0, |output| output.max_bytes),
            Ordering::Release,
        );
        let mut parameters = json!({"confirmed":true,"digest":reviewed.plan.digest});
        if let Some(value) = &value {
            parameters["inputBytes"] = json!(value.len());
        }
        let (id, frame) = self.request("operation.execute", parameters);
        if let Ok(mut executing) = self.engine.shared.executing.lock() {
            executing.insert(id.clone(), self.operation_id.clone());
        }
        if !self.queue(frame) {
            self.engine.shared.answered(&id);
            return Outcome::Unchanged(self.loss());
        }
        let mut reconnect = false;
        let outcome = self.exchange(&id, value, &mut reconnect);
        if let Some(finished) = self.finished.take() {
            finished(reconnect);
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
                "The value is empty, too long or not asked for. Nothing was sent; prepare a new plan.",
            ))
        }
    }

    fn exchange(&mut self, id: &str, mut value: Option<Secret>, reconnect: &mut bool) -> Outcome {
        const METHOD: &str = "operation.execute";
        let announced = value.is_some();
        let (mut sent, mut link) = (false, None);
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
                    // A stream that was cancelled meanwhile does not take the bytes.
                    let (written, done) = mpsc::sync_channel(1);
                    sent = self.queue(Outgoing::Bytes(value, written));
                    if sent && receive(&done, self.limits.bytes) == Err(TIMEOUT) {
                        self.time_out(METHOD, id);
                    }
                    continue;
                }
                Step::Output(bytes) => {
                    link = Some(bytes);
                    continue;
                }
                Step::Answer(result) => {
                    *reconnect = reconnect_required(&result);
                    let complete = sent == announced
                        && link.is_some() == (self.kind == Kind::PairingLink)
                        && validate_execution(&result, &self.operation_id).is_ok();
                    if complete {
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
            return if !unchanged(self.kind, announced, sent, code, &error) {
                unknown(&error)
            } else if sent && code == Some(ErrorCode::InvalidParams.as_str()) {
                Outcome::Unchanged(NativeError {
                    refusals: error.refusals,
                    ..NativeError::new(
                        "protected_value_refused",
                        "The owner did not accept the value, so nothing was changed. Check it and prepare a new plan.",
                    )
                })
            } else {
                Outcome::Unchanged(error)
            };
        }
    }

    fn request(&self, method: &str, params: Value) -> (String, Outgoing) {
        let id = self.engine.request_id();
        let frame = json!({"version":PROTOCOL_VERSION,"type":"request","id":id,"method":method,"operationId":self.operation_id,"params":params});
        (id, Outgoing::Frame(frame))
    }
    /// False if the stream has ended; then nothing of it is sent.
    fn queue(&self, next: Outgoing) -> bool {
        self.engine.outgoing.lock().is_ok_and(|outgoing| {
            outgoing
                .as_ref()
                .is_some_and(|outgoing| outgoing.try_send(next).is_ok())
        })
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
        end(self.engine.clone(), self.limits.grace);
    }
    /// Why there is no answer.
    fn loss(&self) -> NativeError {
        if self.cancelled.load(Ordering::Acquire) {
            cancelled()
        } else if self.timed_out {
            timed_out()
        } else {
            disconnected()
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

/// Whether the contract says that nothing was changed after `operation.execute` was sent.
/// `code` is the owner's own error code, or `None` if the stream ended without an answer.
fn unchanged(
    kind: Kind,
    announced: bool,
    sent: bool,
    code: Option<&str>,
    error: &NativeError,
) -> bool {
    // The owner starts only with the announced bytes.
    let waiting = announced && !sent;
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
            "Veranda does not know whether the operation took effect. Refresh the owner and check its current state before you try again.",
        )
    })
}
fn cancelled() -> NativeError {
    public_fault(ErrorCode::Cancelled.as_str())
}
fn timed_out() -> NativeError {
    NativeError::new(
        "rpc_timeout",
        "The owner did not answer in time. Refresh the owner before trying again.",
    )
}

#[cfg(test)]
#[path = "protected_tests.rs"]
pub(crate) mod protected_tests;
