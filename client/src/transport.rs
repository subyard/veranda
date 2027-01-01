//! Bounded Yard RPC sessions. Only the native shell owns process handles and frames.
use crate::child::OwnedChild;
use crate::diagnostics::{Class, DiagnosticLog};
use crate::functions::{Function, Subyard};
use crate::local_fleet::{read_frame, write_frame, NativeError, OwnerText};
use crate::protocol::MAX_ARRAY_ITEMS;
use crate::vocabulary::{ErrorCode, EventName, Method, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc, Mutex, Weak,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

mod exchange;
mod input;
pub mod protected;

const MAX_PENDING: usize = 64;
const MAX_STDERR: usize = 8 * 1024;
const POLL: Duration = Duration::from_millis(10);

/// How long closing waits for the engine. An engine finishes the calls it accepted
/// after its input ends, so an executing operation is cancelled first and then gets
/// time to undo or finish its work. The longest step that the engine shields from
/// cancellation is a clean yard stop, which it bounds at 195 seconds.
#[derive(Clone, Copy)]
struct Grace {
    idle: Duration,
    operation: Duration,
    terminate: Duration,
}
/// How long an owner may plan. A real yard took up to 39 seconds.
pub(crate) const PLAN_LIMIT: Duration = Duration::from_secs(90);
const GRACE: Grace = Grace {
    idle: Duration::from_millis(500),
    operation: Duration::from_secs(210),
    terminate: Duration::from_secs(5),
};
pub type Notify = Arc<dyn Fn(Event) + Send + Sync>;
type SentRequest = (String, mpsc::Receiver<Result<Value, NativeError>>);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub operation_id: String,
    pub event: String,
    pub sequence: u64,
    pub revision: u64,
    pub stale: bool,
    /// It tells of a change in Incus, not of something that was only read or run there.
    pub changed: bool,
}

/// What an `incus.lifecycle` event says of a command or a read. The owner reads a running yard
/// with them, so they must not lead to another read. The names are those of the Incus API.
const NO_CHANGE: [&str; 11] = [
    "image-retrieved",
    "instance-backup-retrieved",
    "instance-console",
    "instance-console-retrieved",
    "instance-exec",
    "instance-file-retrieved",
    "instance-log-retrieved",
    "instance-metadata-retrieved",
    "instance-metadata-template-retrieved",
    "storage-volume-backup-retrieved",
    "storage-volume-file-retrieved",
];

/// Every change also comes as `incus.lifecycle`. The other two streams name none, and what is not
/// known counts as a change.
fn changed(event: &str, data: &Value) -> bool {
    match EventName::parse(event) {
        Some(EventName::IncusOperation | EventName::IncusLogging) => false,
        Some(EventName::IncusLifecycle) => data["data"]["action"]
            .as_str()
            .is_none_or(|action| !NO_CHANGE.contains(&action)),
        _ => event.starts_with("incus."),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Frame {
    version: u32,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    operation_id: String,
    #[serde(default)]
    event: String,
    #[serde(default)]
    sequence: u64,
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    data: Value,
    result: Option<Value>,
    error: Option<Fault>,
}

#[derive(Deserialize)]
struct Fault {
    code: String,
    #[serde(default)]
    message: Option<Value>,
    #[serde(default)]
    data: Option<Value>,
}

/// Tells whether a transport has ended, without keeping its process.
#[derive(Clone)]
pub(crate) struct Ended(Arc<Shared>);
impl Ended {
    pub(crate) fn get(&self) -> bool {
        self.0.closed.load(Ordering::Acquire)
    }
}

/// The state of a session at one moment.
#[cfg(target_os = "linux")]
#[derive(Default)]
pub(crate) struct Running {
    /// The operations that the owner has not answered.
    pub operations: Vec<String>,
    /// Changes with every operation that starts.
    pub run: u64,
}

/// What a local session runs, without keeping its process.
#[cfg(target_os = "linux")]
pub(crate) struct Operations(Weak<Engine>);
#[cfg(target_os = "linux")]
impl Operations {
    /// What runs now. An execution starts and ends under the same lock.
    pub(crate) fn running(&self) -> Running {
        let Some(engine) = self.0.upgrade() else {
            return Running::default();
        };
        let Ok(executing) = engine.shared.executing.lock() else {
            return Running::default();
        };
        let mut operations: Vec<_> = executing.values().cloned().collect();
        operations.sort();
        let run = engine.shared.runs.load(Ordering::Acquire);
        Running { operations, run }
    }
    /// Tells each time that one of them has ended. It must not wait or ask for them itself.
    pub(crate) fn on_answer(&self, told: impl Fn() + Send + 'static) {
        if let Some(engine) = self.0.upgrade() {
            if let Ok(mut slot) = engine.shared.on_answer.lock() {
                *slot = Some(Box::new(told));
            }
        }
    }
    /// This client closes the session, which cancels everything that it runs.
    pub(crate) fn ending(&self) -> bool {
        let engine = self.0.upgrade();
        engine.is_none_or(|engine| engine.shared.closing.load(Ordering::Acquire))
    }
    /// Asks the owner to cancel these operations. False if it was not asked.
    pub(crate) fn cancel(&self, operations: &[String]) -> bool {
        let Some(engine) = self.0.upgrade() else {
            return false;
        };
        if !engine.shared.cancels.load(Ordering::Acquire) {
            return false;
        }
        let Ok(outgoing) = engine.outgoing.lock() else {
            return false;
        };
        let Some(outgoing) = outgoing.as_ref() else {
            // Closing the session has cancelled them.
            return true;
        };
        operations.iter().all(|operation| {
            let frame = cancellation(&engine.request_id(), operation);
            outgoing.try_send(frame).is_ok()
        })
    }
}

struct Shared {
    pending: Mutex<HashMap<String, Pending>>,
    /// Admitted operation.execute requests the owner has not answered, including
    /// those whose waiter timed out, with their operations.
    executing: Mutex<HashMap<String, String>>,
    /// Told each time that an execution is answered.
    #[cfg(target_os = "linux")]
    on_answer: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// Counts the executions.
    runs: AtomicU64,
    /// Told once when the session is over.
    on_end: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// The owner's output ended, so it no longer runs anything.
    ended: AtomicBool,
    /// Cancellations the writer sends after every queued request, before end of input.
    farewell: Mutex<Vec<Value>>,
    closed: AtomicBool,
    /// Set only when this client closes the session, so the failures that
    /// closing causes are not logged.
    closing: AtomicBool,
    stale: AtomicBool,
    /// The owner accepts cancel frames. End of input cancels its work in any case.
    cancels: AtomicBool,
    sequence: AtomicU64,
    diagnostics: Option<Arc<DiagnosticLog>>,
}

impl Shared {
    /// The output ended or cannot be read any more.
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let told = self.on_end.lock().ok().and_then(|mut told| told.take());
        if let Some(told) = told {
            told();
        }
    }
    /// Tells it once, at once if it has happened.
    fn on_end(&self, told: impl FnOnce() + Send + 'static) {
        if let Ok(mut slot) = self.on_end.lock() {
            if !self.closed.load(Ordering::Acquire) {
                *slot = Some(Box::new(told));
                return;
            }
        }
        told();
    }
    fn executing(&self) -> bool {
        self.executing
            .lock()
            .map_or(true, |requests| !requests.is_empty())
    }
    fn answered(&self, request: &str) {
        let removed = self.executing.lock().ok();
        let _ended = removed.and_then(|mut executing| executing.remove(request));
        #[cfg(target_os = "linux")]
        if let (Some(_), Ok(told)) = (_ended, self.on_answer.lock()) {
            if let Some(told) = &*told {
                told();
            }
        }
    }
    fn record(&self, class: Class, method: &str, code: &str, request: &str) {
        if let Some(log) = &self.diagnostics {
            if !self.closing.load(Ordering::Acquire) {
                log.record(class, method, code, request);
            }
        }
    }
    /// Logs a local failure whose cause the operator does not see.
    fn record_failure(&self, method: &str, request: &str, error: &NativeError) {
        let class = match error.code.as_str() {
            "disconnected" => Class::Disconnected,
            "rpc_timeout" => Class::RpcTimeout,
            "invalid_response" => Class::InvalidResponse,
            _ => return,
        };
        self.record(class, method, &error.code, request);
    }
}

struct Pending {
    operation_id: String,
    method: String,
    sender: mpsc::SyncSender<Result<Value, NativeError>>,
}
pub struct Call {
    id: String,
    operation_id: String,
    method: String,
    receiver: mpsc::Receiver<Result<Value, NativeError>>,
}

/// The owned child and the state needed to end it safely from any owner.
struct Engine {
    child: Mutex<Option<OwnedChild>>,
    /// Absent for a protected stream, which writes through its exchange.
    outgoing: Mutex<Option<mpsc::SyncSender<Value>>>,
    exchange: Option<Arc<exchange::Exchange>>,
    shared: Arc<Shared>,
    next_id: AtomicU64,
}

impl Engine {
    fn request_id(&self) -> String {
        format!("veranda-{}", self.next_id.fetch_add(1, Ordering::Relaxed))
    }

    /// Refuses new requests, then queues cancellation and end of input. Never waits.
    fn retire(&self) {
        self.end_exchange();
        self.shared.closing.store(true, Ordering::Release);
        self.shared.closed.store(true, Ordering::Release);
        if let (Ok(pending), Ok(mut outgoing)) = (self.shared.pending.lock(), self.outgoing.lock())
        {
            // Taking the sender under the lock keeps an execute from being queued
            // behind its own cancellation.
            if let Some(outgoing) = outgoing.take() {
                if let (true, Ok(executing), Ok(mut farewell)) = (
                    self.shared.cancels.load(Ordering::Acquire),
                    self.shared.executing.lock(),
                    self.shared.farewell.lock(),
                ) {
                    // An operation whose waiter gave up is no longer pending, and the
                    // cancellation sent then may not have fitted into the queue.
                    let operations: BTreeSet<_> = pending
                        .values()
                        .map(|request| &request.operation_id)
                        .chain(executing.values())
                        .filter(|operation| !operation.is_empty())
                        .collect();
                    farewell.extend(
                        operations
                            .into_iter()
                            .map(|operation| cancellation(&self.request_id(), operation)),
                    );
                }
                drop(outgoing);
            }
        }
    }

    fn end_exchange(&self) {
        if let Some(exchange) = &self.exchange {
            exchange.end(exchange::End::Closed);
        }
    }

    /// Waits for the child to exit and ends it when its time is over. An engine
    /// without an executing operation gets only the short idle grace.
    fn close(&self) {
        self.close_within(GRACE);
    }
    fn close_within(&self, grace: Grace) {
        self.retire();
        let Ok(mut owned) = self.child.lock() else {
            return;
        };
        let Some(mut child) = owned.take() else {
            return;
        };
        let deadline = Instant::now() + grace.operation;
        let mut idle = None;
        let exited = loop {
            if child.exited() {
                break true;
            }
            let now = Instant::now();
            let end = if self.shared.executing() {
                deadline
            } else {
                *idle.get_or_insert(now + grace.idle)
            };
            if now >= end {
                break false;
            }
            thread::sleep(POLL);
        };
        if !exited && self.shared.executing() {
            terminate(&mut child, grace.terminate);
        }
        stop_child(&mut child);
        self.shared.ended.store(true, Ordering::Release);
    }

    /// Ends a child that never served a session at once, any other as `close` does.
    fn stop(&self) {
        self.end_exchange();
        if self.shared.executing() || self.shared.closing.load(Ordering::Acquire) {
            self.close();
        } else if let Ok(mut child) = self.child.lock() {
            if let Some(mut child) = child.take() {
                stop_child(&mut child);
            }
        }
    }

    /// The exit code of a child that ends by itself within `limit`.
    fn exit_code(&self, limit: Duration) -> Option<i32> {
        let deadline = Instant::now() + limit;
        loop {
            {
                let mut child = self.child.lock().ok()?;
                let child = child.as_mut()?;
                if child.exited() {
                    return child.exit_code();
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            thread::sleep(POLL);
        }
    }
}

fn cancellation(id: &str, operation_id: &str) -> Value {
    json!({"version":PROTOCOL_VERSION,"type":"cancel","id":id,"operationId":operation_id})
}

/// The end of the child's standard error, kept only until the session is open. It
/// is matched against fixed phrases and never shown, logged or returned.
#[derive(Default)]
struct Stderr {
    tail: Mutex<Option<Vec<u8>>>,
}

impl Stderr {
    fn capture(mut source: impl Read + Send + 'static) -> (Arc<Self>, mpsc::Receiver<()>) {
        let captured = Arc::new(Self {
            tail: Mutex::new(Some(Vec::new())),
        });
        let (done, finished) = mpsc::sync_channel(1);
        let target = captured.clone();
        // Not joined: a descendant that left the process group may hold the pipe.
        thread::spawn(move || {
            let mut buffer = [0; 1024];
            while let Ok(count @ 1..) = source.read(&mut buffer) {
                if let Ok(mut tail) = target.tail.lock() {
                    if let Some(tail) = tail.as_mut() {
                        tail.extend_from_slice(&buffer[..count]);
                        let excess = tail.len().saturating_sub(MAX_STDERR);
                        tail.drain(..excess);
                    }
                }
            }
            let _ = done.send(());
        });
        (captured, finished)
    }
    fn take(&self) -> Vec<u8> {
        self.tail
            .lock()
            .ok()
            .and_then(|mut tail| tail.take())
            .unwrap_or_default()
    }
}

/// Tells why a child ended before it served anything.
struct EarlyEnd {
    tool: std::ffi::OsString,
    stderr: Arc<Stderr>,
    finished: mpsc::Receiver<()>,
}
impl EarlyEnd {
    /// The cause that ssh states by its exit code and fixed phrases, if any.
    fn cause(&self, engine: &Engine) -> Option<NativeError> {
        let limit = Duration::from_secs(2);
        let code = engine.exit_code(limit)?;
        if self.tool != "ssh" {
            return None;
        }
        // On a busy computer the last lines are read some time after the end of ssh.
        let _ = self.finished.recv_timeout(limit);
        ssh_exit(code, &self.stderr.take())
    }
    /// Standard error is not kept once the owner has answered.
    fn forget(&self) {
        drop(self.stderr.take());
    }
}

struct Spawned {
    child: OwnedChild,
    input: ChildStdin,
    output: ChildStdout,
    end: EarlyEnd,
    shared: Arc<Shared>,
}

/// Starts an engine or ssh in its own process group with bounded pipes.
fn spawn(
    mut command: Command,
    method: &str,
    diagnostics: Option<Arc<DiagnosticLog>>,
) -> Result<Spawned, NativeError> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let tool = std::path::Path::new(command.get_program())
        .file_stem()
        .unwrap_or_default()
        .to_os_string();
    let mut child = OwnedChild::spawn(&mut command).map_err(|error| {
        let error = not_started(command.get_program(), &error);
        if let Some(log) = &diagnostics {
            log.record(Class::TransportUnavailable, method, &error.code, "");
        }
        error
    })?;
    let input = child.take_stdin().ok_or_else(disconnected)?;
    let output = child.take_stdout().ok_or_else(disconnected)?;
    let (stderr, finished) = Stderr::capture(child.take_stderr().ok_or_else(disconnected)?);
    Ok(Spawned {
        child,
        input,
        output,
        end: EarlyEnd {
            tool,
            stderr,
            finished,
        },
        shared: Arc::new(Shared {
            pending: Mutex::new(HashMap::new()),
            executing: Mutex::new(HashMap::new()),
            #[cfg(target_os = "linux")]
            on_answer: Mutex::new(None),
            runs: AtomicU64::new(0),
            on_end: Mutex::new(None),
            ended: AtomicBool::new(false),
            farewell: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            stale: AtomicBool::new(false),
            cancels: AtomicBool::new(false),
            sequence: AtomicU64::new(0),
            diagnostics,
        }),
    })
}

pub struct RpcClient {
    engine: Arc<Engine>,
    reader: Mutex<Option<JoinHandle<()>>>,
    writer: Mutex<Option<JoinHandle<()>>>,
    /// What the owner reported about itself, and so what it offers.
    pub subyard: Subyard,
}

/// Includes children that are still negotiating and therefore not in a session cache yet.
#[derive(Default)]
pub struct Processes {
    children: Mutex<Vec<Weak<Engine>>>,
    stopped: AtomicBool,
}
impl Processes {
    #[cfg(test)]
    pub(crate) fn tracked_count_for_test(&self) -> usize {
        self.children
            .lock()
            .unwrap()
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|engine| engine.child.lock().unwrap().is_some())
            .count()
    }
    pub fn stop_accepting(&self) {
        self.stopped.store(true, Ordering::Release);
    }
    fn track(&self, engine: &Arc<Engine>) -> Result<(), NativeError> {
        let mut children = self.children.lock().map_err(|_| disconnected())?;
        children.retain(|child| child.strong_count() != 0);
        if self.stopped.load(Ordering::Acquire) || children.len() >= 32 {
            drop(children);
            engine.stop();
            return Err(disconnected());
        }
        children.push(Arc::downgrade(engine));
        Ok(())
    }
    /// Whether any owner still runs an operation, including one whose waiter gave up
    /// or whose session was closed. Never waits for a child.
    pub(crate) fn executing(&self) -> bool {
        self.children.lock().is_ok_and(|children| {
            children.iter().filter_map(Weak::upgrade).any(|engine| {
                engine.shared.executing() && !engine.shared.ended.load(Ordering::Acquire)
            })
        })
    }
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        let engines: Vec<_> = self.children.lock().map_or_else(
            |_| Vec::new(),
            |mut children| {
                children
                    .drain(..)
                    .filter_map(|child| child.upgrade())
                    .collect()
            },
        );
        thread::scope(|scope| {
            for engine in &engines {
                scope.spawn(|| engine.stop());
            }
        });
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Negotiation {
    version: u32,
    protocol_min: u32,
    protocol_max: u32,
    engine_version: String,
    contract_revision: Option<u32>,
    capabilities: Vec<String>,
}

impl RpcClient {
    #[cfg(test)]
    pub fn open(command: Command, own_version: &str, notify: Notify) -> Result<Self, NativeError> {
        Self::open_tracked(command, own_version, notify, None)
    }
    pub fn open_tracked(
        command: Command,
        own_version: &str,
        notify: Notify,
        processes: Option<&Processes>,
    ) -> Result<Self, NativeError> {
        Self::open_tracked_attempt(command, own_version, notify, processes, None, None)
    }

    pub(crate) fn open_tracked_attempt(
        command: Command,
        own_version: &str,
        notify: Notify,
        processes: Option<&Processes>,
        attempt: Option<&Processes>,
        diagnostics: Option<Arc<DiagnosticLog>>,
    ) -> Result<Self, NativeError> {
        let Spawned {
            child,
            mut input,
            mut output,
            end,
            shared,
        } = spawn(command, "rpc.negotiate", diagnostics)?;
        let reader_shared = shared.clone();
        let reader = thread::spawn(move || {
            while let Ok(frame) = read_frame::<Frame>(&mut output) {
                if frame.version != PROTOCOL_VERSION {
                    break;
                }
                match frame.kind.as_str() {
                    "response" => {
                        if !identity(&frame.id) || frame.result.is_some() == frame.error.is_some() {
                            break;
                        }
                        reader_shared.answered(&frame.id);
                        let Ok(target) = reader_shared
                            .pending
                            .lock()
                            .map(|mut pending| pending.remove(&frame.id))
                        else {
                            break;
                        };
                        if let Some(target) = target {
                            if frame.operation_id != target.operation_id {
                                // The waiter logs the invalid response.
                                let _ = target.sender.try_send(Err(invalid()));
                                break;
                            }
                            let response = match frame.error {
                                Some(error) => Err(owner_fault(
                                    &error,
                                    &reader_shared,
                                    &target.method,
                                    &frame.id,
                                )),
                                None => Ok(frame.result.unwrap_or(Value::Null)),
                            };
                            let _ = target.sender.try_send(response);
                        }
                    }
                    "event" => {
                        if !identity(&frame.event)
                            || (!frame.operation_id.is_empty() && !identity(&frame.operation_id))
                            || frame.sequence == 0
                        {
                            break;
                        }
                        let previous = reader_shared
                            .sequence
                            .swap(frame.sequence, Ordering::AcqRel);
                        let gap = frame.sequence != previous.saturating_add(1);
                        if gap {
                            reader_shared.stale.store(true, Ordering::Release);
                        }
                        notify(Event {
                            changed: changed(&frame.event, &frame.data),
                            operation_id: frame.operation_id,
                            event: frame.event,
                            sequence: frame.sequence,
                            revision: frame.revision,
                            stale: gap,
                        });
                    }
                    _ => break,
                }
            }
            reader_shared.close();
            if let Ok(mut pending) = reader_shared.pending.lock() {
                for (_, waiter) in pending.drain() {
                    let _ = waiter.sender.try_send(Err(disconnected()));
                }
            }
            notify(Event {
                operation_id: String::new(),
                event: "transport.disconnected".into(),
                sequence: 0,
                revision: 0,
                stale: true,
                changed: false,
            });
            // An owner that broke the protocol may still unwind an operation. Reading on
            // keeps its writes from failing and shows when it is done.
            let _ = std::io::copy(&mut output, &mut std::io::sink());
            reader_shared.ended.store(true, Ordering::Release);
        });
        let (outgoing, writes) = mpsc::sync_channel::<Value>(16);
        let writer_shared = shared.clone();
        let writer = thread::spawn(move || {
            while let Ok(request) = writes.recv() {
                if write_frame(&mut input, &request).is_err() || input.flush().is_err() {
                    writer_shared.closed.store(true, Ordering::Release);
                    if let Ok(mut pending) = writer_shared.pending.lock() {
                        for (_, waiter) in pending.drain() {
                            let _ = waiter.sender.try_send(Err(disconnected()));
                        }
                    }
                    return;
                }
            }
            let farewell = writer_shared
                .farewell
                .lock()
                .map(|mut requests| std::mem::take(&mut *requests))
                .unwrap_or_default();
            for request in farewell {
                if write_frame(&mut input, &request).is_err() || input.flush().is_err() {
                    return;
                }
            }
        });
        let mut client = Self {
            engine: Arc::new(Engine {
                child: Mutex::new(Some(child)),
                outgoing: Mutex::new(Some(outgoing)),
                exchange: None,
                shared,
                next_id: AtomicU64::new(1),
            }),
            reader: Mutex::new(Some(reader)),
            writer: Mutex::new(Some(writer)),
            subyard: Subyard::default(),
        };
        if let Some(processes) = processes {
            processes.track(&client.engine)?;
        }
        if let Some(attempt) = attempt {
            attempt.track(&client.engine)?;
        }
        let mut request = String::new();
        // The child may have ended before the request is queued; its cause counts too.
        let raw = client
            .begin("rpc.negotiate", "", json!({}))
            .and_then(|call| {
                request.clone_from(&call.id);
                client.wait_unrecorded(call, Duration::from_secs(8))
            })
            .map_err(|error| {
                if error.code == "disconnected" {
                    if let Some(cause) = end.cause(&client.engine) {
                        client.engine.shared.record(
                            Class::Disconnected,
                            "rpc.negotiate",
                            &cause.code,
                            &request,
                        );
                        return cause;
                    }
                }
                client
                    .engine
                    .shared
                    .record_failure("rpc.negotiate", &request, &error);
                error
            })?;
        end.forget();
        let negotiation: Negotiation = client.decode("rpc.negotiate", raw)?;
        let protocol = crate::compatibility::Protocol {
            version: negotiation.version,
            min: negotiation.protocol_min,
            max: negotiation.protocol_max,
        };
        if !protocol.coherent()
            || !version(&negotiation.engine_version)
            || negotiation.capabilities.len() > MAX_ARRAY_ITEMS
            || negotiation
                .capabilities
                .iter()
                .any(|capability| !identity(capability))
        {
            client.engine.shared.record(
                Class::InvalidResponse,
                "rpc.negotiate",
                "invalid_response",
                &request,
            );
            return Err(invalid());
        }
        let admitted = crate::compatibility::admit(
            own_version,
            &negotiation.engine_version,
            protocol,
            &negotiation.capabilities,
            negotiation.contract_revision,
        )
        .inspect_err(|error| {
            client.engine.shared.record(
                Class::IncompatibleEngine,
                "rpc.negotiate",
                &error.code,
                &request,
            );
        });
        client.subyard = match admitted {
            Ok(subyard) => subyard,
            Err(error) => {
                let revision = negotiation.contract_revision.unwrap_or(0);
                let engine = &negotiation.engine_version;
                client.subyard = Subyard::new(engine, revision, negotiation.capabilities);
                return Err(crate::validation::name_yards(&client, error));
            }
        };
        let cancels = client.subyard.offers(Function::Cancellation).is_ok();
        let shared = &client.engine.shared;
        shared.cancels.store(cancels, Ordering::Release);
        Ok(client)
    }

    pub fn require(&self, function: Function) -> Result<(), NativeError> {
        self.subyard.offers(function).map_err(|unavailable| {
            NativeError::new(
                "capability_missing",
                format!("{}: {}", function.name(), unavailable.text),
            )
        })
    }

    pub fn call(
        &self,
        method: &str,
        operation_id: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, NativeError> {
        self.wait(self.begin(method, operation_id, params)?, timeout)
    }
    pub fn begin(
        &self,
        method: &str,
        operation_id: &str,
        params: Value,
    ) -> Result<Call, NativeError> {
        let (id, receiver) = self.send("request", method, operation_id, params)?;
        Ok(Call {
            id,
            operation_id: operation_id.into(),
            method: method.into(),
            receiver,
        })
    }
    pub fn wait(&self, call: Call, timeout: Duration) -> Result<Value, NativeError> {
        let (method, request) = (call.method.clone(), call.id.clone());
        self.wait_unrecorded(call, timeout)
            .inspect_err(|error| self.engine.shared.record_failure(&method, &request, error))
    }
    /// Decodes a result, logging a failure without the offending value.
    pub(crate) fn decode<T: for<'de> Deserialize<'de>>(
        &self,
        method: &str,
        value: Value,
    ) -> Result<T, NativeError> {
        serde_json::from_value(value).map_err(|error| {
            if let Some(log) = &self.engine.shared.diagnostics {
                if !self.engine.shared.closing.load(Ordering::Acquire) {
                    log.decode_failed::<T>(method, &error);
                }
            }
            invalid()
        })
    }
    fn wait_unrecorded(&self, call: Call, timeout: Duration) -> Result<Value, NativeError> {
        match receive(&call.receiver, timeout) {
            Ok(result) => result,
            Err(_) => {
                if let Ok(mut pending) = self.engine.shared.pending.lock() {
                    pending.remove(&call.id);
                }
                let operation_id = if call.operation_id.is_empty() {
                    &call.id
                } else {
                    &call.operation_id
                };
                let _ = self.cancel(operation_id);
                Err(NativeError::new(
                    "rpc_timeout",
                    "The host did not answer in time, so the result is not known. Refresh before you try again.",
                ))
            }
        }
    }

    pub fn subscribe(&self, operation_id: &str) -> Result<(), NativeError> {
        self.require(Function::LiveUpdates)?;
        let _ = self.send(
            "request",
            "incus.events",
            operation_id,
            json!({"types":["lifecycle","operation"]}),
        )?;
        Ok(())
    }

    pub fn discard(&self, operation_id: &str) -> Result<(), NativeError> {
        let _ = self.send("request", "operation.discard", operation_id, json!({}))?;
        Ok(())
    }

    /// Ends the local wait for an operation with `cancelled`. A later answer is dropped.
    pub(crate) fn abandon(&self, operation_id: &str) {
        let pending = self.engine.shared.pending.lock();
        pending
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|_, request| {
                let ends = request.operation_id == operation_id;
                if ends {
                    let _ = request.sender.try_send(Err(cancelled()));
                }
                !ends
            });
    }

    pub fn cancel(&self, operation_id: &str) -> Result<(), NativeError> {
        self.require(Function::Cancellation)?;
        if !identity(operation_id) {
            return Err(invalid());
        }
        let id = self.engine.request_id();
        self.engine
            .outgoing
            .lock()
            .map_err(|_| disconnected())?
            .as_ref()
            .ok_or_else(disconnected)?
            .try_send(cancellation(&id, operation_id))
            .map_err(|_| {
                NativeError::new(
                    "request_capacity",
                    "Too many requests are waiting. Try to cancel again in a moment.",
                )
            })
    }

    fn send(
        &self,
        kind: &str,
        method: &str,
        operation_id: &str,
        params: Value,
    ) -> Result<SentRequest, NativeError> {
        if self.engine.shared.closed.load(Ordering::Acquire) {
            return Err(disconnected());
        }
        if (!method.is_empty() && !identity(method))
            || (!operation_id.is_empty() && !identity(operation_id))
        {
            return Err(invalid());
        }
        let id = self.engine.request_id();
        let operation_id = if operation_id.is_empty() {
            id.as_str()
        } else {
            operation_id
        };
        let (sender, receiver) = mpsc::sync_channel(1);
        {
            let mut pending = self
                .engine
                .shared
                .pending
                .lock()
                .map_err(|_| disconnected())?;
            if pending.len() >= MAX_PENDING {
                return Err(NativeError::new(
                    "request_capacity",
                    "Finish or cancel an existing operation before starting another.",
                ));
            }
            pending.insert(
                id.clone(),
                Pending {
                    operation_id: if method == "rpc.negotiate" {
                        String::new()
                    } else {
                        operation_id.into()
                    },
                    method: method.into(),
                    sender,
                },
            );
        }
        let executes = Method::parse(method) == Some(Method::OperationExecute);
        if executes {
            let shared = &self.engine.shared;
            let mut executing = shared.executing.lock().map_err(|_| disconnected())?;
            shared.runs.fetch_add(1, Ordering::AcqRel);
            executing.insert(id.clone(), operation_id.into());
        }
        let request = json!({"version":PROTOCOL_VERSION,"type":kind,"id":id,"method":method,"operationId":operation_id,"params":params});
        let result = (|| {
            let outgoing = self.engine.outgoing.lock().map_err(|_| disconnected())?;
            let outgoing = outgoing.as_ref().ok_or_else(disconnected)?;
            outgoing.try_send(request).map_err(|_| {
                NativeError::new(
                    "request_capacity",
                    "Too many requests are waiting. Try again in a moment.",
                )
            })
        })();
        match result {
            Ok(()) => Ok((id, receiver)),
            Err(error) => {
                if let Ok(mut pending) = self.engine.shared.pending.lock() {
                    pending.remove(&id);
                }
                self.engine.shared.answered(&id);
                Err(error)
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        self.engine.shared.closed.load(Ordering::Acquire)
    }
    pub(crate) fn ended(&self) -> Ended {
        Ended(self.engine.shared.clone())
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn operations(&self) -> Operations {
        Operations(Arc::downgrade(&self.engine))
    }
    /// Tells when the owner's output ended or cannot be read any more, at once if it has.
    #[cfg(target_os = "linux")]
    pub(crate) fn on_end(&self, told: impl FnOnce() + Send + 'static) {
        self.engine.shared.on_end(told);
    }
    pub fn take_stale(&self) -> bool {
        self.engine.shared.stale.swap(false, Ordering::AcqRel)
    }

    #[cfg(test)]
    pub(crate) fn mark_stale_for_test(&self) {
        self.engine.shared.stale.store(true, Ordering::Release);
    }
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn kill_owned_child_for_test(&self) -> Result<(), NativeError> {
        self.engine
            .child
            .lock()
            .map_err(|_| disconnected())?
            .as_mut()
            .ok_or_else(disconnected)?
            .kill()
            .map_err(|_| disconnected())
    }

    /// Refuses new requests and asks the owner to cancel and finish, without waiting.
    pub(crate) fn retire(&self) {
        self.engine.retire();
    }
    /// The owner has not answered an admitted operation.execute request.
    pub(crate) fn executing(&self) -> bool {
        self.engine.shared.executing()
    }

    /// Cancels pending requests, ends the input and waits for the child to exit
    /// before ending it. An unanswered operation gets the long bounded wait; its
    /// waiter then receives the owner's outcome or `disconnected`.
    pub fn close(&self) {
        self.engine.close();
        if let Ok(mut reader) = self.reader.lock() {
            if let Some(reader) = reader.take() {
                let _ = reader.join();
            }
        }
        if let Ok(mut writer) = self.writer.lock() {
            if let Some(writer) = writer.take() {
                let _ = writer.join();
            }
        }
    }
}

/// Waits for at most `timeout`, which includes the time this computer sleeps on Linux.
fn receive<T>(
    receiver: &mpsc::Receiver<T>,
    timeout: Duration,
) -> Result<T, mpsc::RecvTimeoutError> {
    #[cfg(target_os = "linux")]
    return receive_with_deadline(receiver, timeout, boottime);
    #[cfg(not(target_os = "linux"))]
    receiver.recv_timeout(timeout)
}

#[cfg(target_os = "linux")]
fn boottime() -> Option<Duration> {
    let mut value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut value) } != 0
        || !(0..1_000_000_000).contains(&value.tv_nsec)
    {
        return None;
    }
    Some(Duration::new(
        value.tv_sec.try_into().ok()?,
        value.tv_nsec.try_into().ok()?,
    ))
}

#[cfg(target_os = "linux")]
fn receive_with_deadline<T>(
    receiver: &mpsc::Receiver<T>,
    timeout: Duration,
    mut clock: impl FnMut() -> Option<Duration>,
) -> Result<T, mpsc::RecvTimeoutError> {
    use mpsc::RecvTimeoutError::Timeout;
    let mut previous = clock().ok_or(Timeout)?;
    let deadline = previous.checked_add(timeout).ok_or(Timeout)?;
    loop {
        let now = clock().ok_or(Timeout)?;
        if now < previous || now >= deadline {
            return Err(Timeout);
        }
        previous = now;
        // Linux channel waits exclude suspend. Short slices bound the wake-up
        // delay while CLOCK_BOOTTIME includes time spent asleep.
        match receiver.recv_timeout((deadline - now).min(Duration::from_millis(100))) {
            Ok(result) => {
                let now = clock().ok_or(Timeout)?;
                if now < previous || now >= deadline {
                    return Err(Timeout);
                }
                return Ok(result);
            }
            Err(Timeout) => {}
            Err(error) => return Err(error),
        }
    }
}

/// Asks only the leader to end: the engine unwinds its own helpers.
fn terminate(child: &mut OwnedChild, limit: Duration) {
    #[cfg(unix)]
    {
        unsafe {
            libc::kill(child.id() as i32, libc::SIGTERM);
        }
        let deadline = Instant::now() + limit;
        while !child.exited() && Instant::now() < deadline {
            thread::sleep(POLL);
        }
    }
    #[cfg(not(unix))]
    let _ = (child, limit);
}

fn stop_child(child: &mut OwnedChild) {
    // Kill the dedicated group before reaping its leader: descendants may keep
    // the pipes open after the leader exits. Ownership is consumed exactly once.
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Drop for RpcClient {
    fn drop(&mut self) {
        if self.executing() {
            // Only an operation whose waiter gave up gets here. Its owner still gets
            // the long wait, but not on the thread that evicts the session.
            self.retire();
            let engine = self.engine.clone();
            thread::spawn(move || engine.close());
        } else {
            self.close();
        }
    }
}

pub(crate) fn identity(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}
pub(crate) fn version(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".+-".contains(&byte))
}
pub(crate) fn invalid() -> NativeError {
    NativeError::new(
        "invalid_response",
        "This Veranda does not understand the answer of Subyard. Update both, then try again.",
    )
}
fn disconnected() -> NativeError {
    NativeError::new(
        "disconnected",
        "The connection to Subyard ended. The outcome of an operation that was running is not known until the host answers again.",
    )
}

fn not_started(program: &std::ffi::OsStr, error: &std::io::Error) -> NativeError {
    let missing = error.kind() == std::io::ErrorKind::NotFound;
    let path = std::path::Path::new(program);
    let tool = path.file_stem().unwrap_or_default();
    // A file that is there but whose interpreter is not gives the same error.
    if missing && tool == "yard" && !path.exists() {
        return crate::engine::absent();
    }
    let (code, message) = if missing && tool == "ssh" {
        (
            "ssh_tool_unavailable",
            "Install the OpenSSH client on this computer, then try again.",
        )
    } else {
        (
            "transport_unavailable",
            "Veranda could not start Subyard or the SSH client on this computer. Check that both are installed completely.",
        )
    };
    NativeError::new(code, message)
}

/// Why ssh ended before a session opened, when its exit code and one of its fixed
/// phrases say so. The captured text never leaves this function.
pub(crate) fn ssh_exit(code: i32, stderr: &[u8]) -> Option<NativeError> {
    // OpenSSH exits with 255 for its own failures and otherwise with the remote status. A
    // shell reports 126 or 127 for what it could not start, also for an engine it found.
    let stderr = String::from_utf8_lossy(stderr);
    let absent = |line: &str| line.trim() == crate::engine::REMOTE_ABSENT;
    let (code, message) = match code {
        127 if stderr.lines().any(absent) => (
            "yard_not_installed",
            "The sign-in worked, but Subyard is not on this server. Install it there, then try again.",
        ),
        126 | 127 => (
            "transport_unavailable",
            "The sign-in worked, but Subyard does not start on this server. Install it there again, then try again.",
        ),
        255 => {
            // The last matching line decides: a server banner comes earlier.
            stderr.lines().rev().find_map(|line| ssh_failure(line.trim()))?
        }
        _ => return None,
    };
    Some(NativeError::new(code, message))
}

fn ssh_failure(line: &str) -> Option<(&'static str, &'static str)> {
    let host_key = line.starts_with("Host key verification failed.")
        || line.starts_with("Unable to negotiate with ")
            && line.contains(": no matching host key type found.");
    let refused = line.contains(": Permission denied (")
        || line.contains(": Too many authentication failures");
    let unreachable = line.starts_with("ssh: connect to host ")
        || line.starts_with("ssh: Could not resolve hostname ")
        || line.starts_with("kex_exchange_identification: ")
        || line.starts_with("Connection timed out during banner exchange");
    if host_key {
        Some((
            "ssh_host_key_changed",
            "The key of this server is not the saved one. Check the new one with somebody who runs the server, then choose “Review server key…”.",
        ))
    } else if refused {
        Some((
            "ssh_authentication_failed",
            "The server answered but accepted no key of this computer. Check the user name and that the server knows a key of yours, then try again.",
        ))
    } else if unreachable {
        Some((
            "ssh_unreachable",
            "The server cannot be reached. Check the address, the port and your network, then try again.",
        ))
    } else {
        None
    }
}

const MAX_OWNER_TEXT: usize = 8192;
/// The fixed text for the code, plus the owner's typed refusals when its
/// data is within the contract; other data is ignored. A code this client
/// shows only as a generic failure, and ignored data, are logged.
fn owner_fault(error: &Fault, shared: &Shared, method: &str, request: &str) -> NativeError {
    let mut fault = public_fault(&error.code);
    if let Some(data) = &error.data {
        fault.refusals = crate::refusals::parse(data).ok().map(Box::new);
        if fault.refusals.is_none() {
            shared.record(Class::ErrorDataRejected, method, &error.code, request);
        }
    }
    // Its only explanation. Before the plan nothing secret was sent.
    if fault.code == ErrorCode::PlanFailed.as_str() && method == "operation.plan" {
        let words = error.message.as_ref().filter(|_| fault.refusals.is_none());
        fault.owner_text = words
            .and_then(|words| crate::refusals::shown(words, MAX_OWNER_TEXT))
            .map(|words| Box::new(OwnerText(words)));
    }
    if fault.code == "owner_request_failed" || fault.code == ErrorCode::PlanFailed.as_str() {
        shared.record(Class::OwnerError, method, &error.code, request);
    }
    fault
}

pub(crate) fn cancelled() -> NativeError {
    public_fault(ErrorCode::Cancelled.as_str())
}
fn public_fault(code: &str) -> NativeError {
    let (code, message) = match ErrorCode::parse(code) {
        Some(ErrorCode::PlanStale) | Some(ErrorCode::PlanBindingInvalid) => (
            "plan_stale",
            "Something changed on the host since the plan was made. Refresh, then review a new one.",
        ),
        Some(ErrorCode::PlanNotFound) => (
            "plan_not_found",
            "The plan is no longer valid. Review a new one.",
        ),
        Some(ErrorCode::Cancelled) => (
            "cancelled",
            "The operation was cancelled. Refresh to see the state of the host.",
        ),
        Some(ErrorCode::ConfirmationRequired) => (
            "confirmation_required",
            "Review and confirm the plan before it is carried out.",
        ),
        Some(ErrorCode::PlanFailed) => (
            "plan_failed",
            "Subyard could not prepare this change, so nothing was changed. For example, a name is already used, or a repository was not found.",
        ),
        // Subyard gives no reason: a cleanup without anything to do is answered with it too.
        Some(ErrorCode::OperationStepsUnsupported) => (
            "operation_steps_unsupported",
            "Subyard has no exact plan for this, so nothing was changed. There is nothing to do, or this Subyard release cannot do it.",
        ),
        Some(ErrorCode::MethodNotFound) | Some(ErrorCode::IncompatibleVersion) => (
            "incompatible_engine",
            "Subyard on the host is too old for this. Update it there.",
        ),
        Some(ErrorCode::SecretForbidden) | Some(ErrorCode::InteractiveOrPayloadCommand) => (
            "protected_operation",
            "Subyard does not offer this to Veranda yet.",
        ),
        Some(ErrorCode::SessionToolUnavailable) => (
            "session_tool_unavailable",
            "The program that shows processor and memory use is missing on the host. A shell of the host works without it.",
        ),
        Some(ErrorCode::SessionYardUnavailable) => (
            "session_yard_unavailable",
            "This yard is not running. Start it, then try again.",
        ),
        Some(ErrorCode::SessionSshUnavailable) | Some(ErrorCode::SessionHostKeyUnavailable) => (
            "session_ssh_unavailable",
            "VS Code cannot reach this yard yet. Choose “Apply settings…” in its menu, then try again.",
        ),
        Some(ErrorCode::SessionProjectUnavailable) => (
            "session_project_unavailable",
            "The host does not list this project any more. Refresh and choose it again.",
        ),
        Some(ErrorCode::SessionProjectForbidden) => (
            "session_project_forbidden",
            "A yard of this kind does not open projects.",
        ),
        Some(ErrorCode::ProfileCatalogInvalid) => (
            "incompatible_engine",
            "The environments of the host cannot be read. Update Subyard there.",
        ),
        Some(ErrorCode::OwnerInventoryFailed) => (
            "owner_inventory_failed",
            "Subyard could not list the yards of this host.",
        ),
        Some(ErrorCode::OwnerConfigurationInvalid) => (
            "owner_configuration_invalid",
            "The settings or environments of the host have an error. Correct them there, then try again.",
        ),
        Some(ErrorCode::OwnerContextChanged) => (
            "owner_context_changed",
            "Subyard or this yard changed outside Veranda, so nothing was done. Try again after Veranda has reconnected.",
        ),
        Some(code) if code.is_release_gate() => (
            "owner_repair_required",
            "Subyard on the host has to be repaired or updated before it can do this.",
        ),
        _ => (
            "owner_request_failed",
            "Subyard could not do this. Refresh to see the state of the host.",
        ),
    };
    NativeError::new(code, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faults_never_forward_owner_text_or_unknown_error_codes() {
        let error = public_fault("private/path/token-secret");
        assert_eq!(error.code, "owner_request_failed");
        assert!(!error.message.contains("token-secret"));
        assert_eq!(public_fault("plan_stale").code, "plan_stale");
    }

    #[test]
    fn every_shared_gate_error_code_maps_to_owner_repair() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../contract/yard-rpc/v1/vocabulary.json"))
                .unwrap();
        for (code, entry) in fixture["errorCodes"].as_object().unwrap() {
            if entry["group"] == "release-gate" {
                assert_eq!(public_fault(code).code, "owner_repair_required", "{code}");
            }
        }
        assert_eq!(
            public_fault("migration_required").code,
            "owner_request_failed"
        );
    }

    #[test]
    fn identities_and_versions_are_bounded_before_ipc_or_process_use() {
        assert!(identity("operation-23.test"));
        assert!(!identity("../../bad"));
        assert!(!identity("a\nsecret"));
        assert!(!identity(&"a".repeat(129)));
        assert!(version("0.1.0-dev+build.3"));
        assert!(!version("0.1.0\nprivate"));
    }
}

#[cfg(test)]
#[path = "transport_tests.rs"]
pub(crate) mod transport_tests;

#[cfg(all(test, target_os = "linux"))]
#[path = "child_tests.rs"]
mod child_tests;
