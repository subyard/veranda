#[cfg(test)]
use crate::functions::Function;
use crate::functions::{Subyard, Unavailable};
use crate::protocol::{ProjectMode, ReadinessFreshness, YardKind, YardRole, MAX_ARRAY_ITEMS};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
#[cfg(test)]
use serde_json::Value;
use std::collections::HashSet;
use std::io::{self, Read, Write};
#[cfg(test)]
use std::process::{Child, Command, Stdio};
#[cfg(test)]
use std::sync::mpsc;
#[cfg(test)]
use std::thread;
#[cfg(test)]
use std::time::{Duration, Instant};

#[cfg(test)]
use crate::vocabulary::PROTOCOL_VERSION;
const MAX_READINESS_COUNT: u32 = 65536;
const MAX_FRAME_SIZE: usize = 1024 * 1024;
#[cfg(test)]
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(test)]
const EXIT_GRACE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalProject {
    pub id: String,
    pub name: String,
    /// Where its files come from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<ProjectMode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalYard {
    /// Stable across a rename; absent when the owner has no identity record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub kind: YardKind,
    pub role: Option<YardRole>,
    pub state: String,
    /// It runs, but its owner has not finished the start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_state: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waiting_for_addresses: Vec<String>,
    pub projects: Vec<LocalProject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub readiness: Option<YardReadiness>,
}

/// What saved state records a yard under: its stable ID, or its name when the
/// owner sends no ID. The two forms never compare equal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum YardKey {
    Id(String),
    Name(String),
}

impl YardKey {
    pub fn new(id: Option<&str>, name: &str) -> Self {
        match id {
            Some(id) => Self::Id(id.into()),
            None => Self::Name(name.into()),
        }
    }
    pub fn valid(&self) -> bool {
        match self {
            Self::Id(id) => yard_id(id),
            Self::Name(name) => safe_name(name),
        }
    }
}

impl LocalYard {
    pub fn key(&self) -> YardKey {
        YardKey::new(self.id.as_deref(), &self.name)
    }
}

/// The owner's condensed result of its last check of a yard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YardReadiness {
    pub freshness: ReadinessFreshness,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<String>,
    pub findings: u32,
    pub unknown: u32,
    #[serde(default)]
    pub security_fail: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalOwnerHost {
    pub id: String,
    pub yards: Vec<LocalYard>,
}

impl LocalOwnerHost {
    pub fn yard(&self, name: &str) -> Option<&LocalYard> {
        self.yards.iter().find(|yard| yard.name == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalFleetSnapshot {
    pub engine_version: String,
    pub observed_at: String,
    pub current_yard_name: String,
    pub owner: LocalOwnerHost,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    /// What this owner offers.
    pub subyard: Subyard,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub veranda_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NativeError {
    pub code: String,
    pub message: String,
    /// The owner's typed refusals; `message` stays this client's fixed text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusals: Option<crate::refusals::Refusals>,
    /// Set only when Veranda does not admit the owner's Subyard: the answer for the whole host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<Unavailable>,
    /// The yards whose settings do not load, if that is why the inventory failed.
    #[serde(skip)]
    pub unloaded: Option<Box<crate::validation::Unloaded>>,
}

impl NativeError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            refusals: None,
            unavailable: None,
            unloaded: None,
        }
    }

    /// The yards whose settings do not load; empty if the reason is another one.
    pub fn yards(&self) -> &[crate::validation::YardValidation] {
        self.unloaded.as_ref().map_or(&[], |unloaded| &unloaded.0)
    }

    /// The fixed message followed by every owner refusal and its next step.
    pub fn detail(&self) -> String {
        let mut lines = vec![self.message.clone()];
        if let Some(refusals) = &self.refusals {
            lines.extend(refusals.lines());
        }
        lines.join("\n")
    }

    /// What a user reads: no code, and the words of Subyard only as a quotation.
    pub fn plain(&self) -> String {
        // The answer for the whole host names the side to update; the message has the versions.
        let message = match &self.unavailable {
            Some(answer) => answer.text.clone(),
            None => self.message.clone(),
        };
        let mut lines = vec![message];
        lines.extend(self.refusals.iter().flat_map(|refusals| refusals.plain()));
        lines.join("\n")
    }

    /// `code: detail`, for status lines and banners.
    pub fn summary(&self) -> String {
        format!("{}: {}", self.code, self.detail())
    }

    fn io(context: &'static str, error: io::Error) -> Self {
        let code = if error.kind() == io::ErrorKind::NotFound {
            "yard_not_found"
        } else {
            "yard_io_failed"
        };
        Self::new(
            code,
            format!("{context}. Check that Subyard is installed, then try again."),
        )
    }
}

#[cfg(test)]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RpcRequest<'a> {
    version: u32,
    #[serde(rename = "type")]
    kind: &'static str,
    id: &'a str,
    method: &'a str,
}

#[cfg(test)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RpcResponse {
    version: u32,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    operation_id: String,
    #[serde(default)]
    result: Option<Value>,
    #[serde(default)]
    error: Option<RpcFault>,
}

#[cfg(test)]
#[derive(Debug, Deserialize)]
struct RpcFault {
    code: String,
    #[allow(dead_code)]
    message: String,
}

#[cfg(test)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Negotiation {
    version: u32,
    protocol_min: u32,
    protocol_max: u32,
    engine_version: String,
    capabilities: Vec<String>,
}

#[cfg(test)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurrentContext {
    yard_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OwnerInventory {
    schema: u32,
    host_id: String,
    observed_at: String,
    yards: Vec<OwnerYard>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnerYard {
    id: Option<String>,
    name: String,
    kind: YardKind,
    role: Option<YardRole>,
    state: String,
    start_state: Option<String>,
    #[serde(default)]
    waiting_for_addresses: Vec<String>,
    projects: Vec<OwnerProject>,
    readiness: Option<YardReadiness>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnerProject {
    project_id: String,
    name: String,
    mode: Option<ProjectMode>,
}

#[cfg(test)]
pub fn load_from_yard() -> Result<LocalFleetSnapshot, NativeError> {
    let mut child = Command::new(crate::engine::local()?)
        .args(["rpc", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| NativeError::io("Veranda could not start Subyard", error))?;

    let mut input = child.stdin.take().ok_or_else(|| {
        NativeError::new(
            "yard_io_failed",
            "Veranda could not talk to Subyard. Try again.",
        )
    })?;
    let mut output = child.stdout.take().ok_or_else(|| {
        NativeError::new(
            "yard_io_failed",
            "Veranda could not listen to Subyard. Try again.",
        )
    })?;

    let (responses, receiver) = mpsc::sync_channel(1);
    let reader = thread::spawn(move || loop {
        let response = read_frame::<RpcResponse>(&mut output);
        let terminal = response.is_err();
        if responses.send(response).is_err() || terminal {
            break;
        }
    });

    let result = exchange(
        |request| write_frame(&mut input, request),
        || {
            receiver
                .recv_timeout(RESPONSE_TIMEOUT)
                .map_err(|error| match error {
                    mpsc::RecvTimeoutError::Timeout => NativeError::new(
                        "yard_timeout",
                        "Subyard did not answer in time. Try again.",
                    ),
                    mpsc::RecvTimeoutError::Disconnected => {
                        NativeError::new("yard_disconnected", "Subyard ended the connection.")
                    }
                })?
        },
    );

    drop(input);
    finish_child(&mut child);
    drop(receiver);
    let _ = reader.join();
    result
}

#[cfg(test)]
fn finish_child(child: &mut Child) {
    let deadline = Instant::now() + EXIT_GRACE;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
fn exchange(
    mut send: impl FnMut(&RpcRequest<'_>) -> Result<(), NativeError>,
    mut receive: impl FnMut() -> Result<RpcResponse, NativeError>,
) -> Result<LocalFleetSnapshot, NativeError> {
    send(&request("negotiate", "rpc.negotiate"))?;
    let negotiation: Negotiation = response_result(receive()?, "negotiate")?;
    if negotiation.version != PROTOCOL_VERSION
        || negotiation.protocol_min > PROTOCOL_VERSION
        || negotiation.protocol_max < PROTOCOL_VERSION
    {
        return Err(NativeError::new(
            "incompatible_engine",
            "Subyard and Veranda do not fit together. Update both.",
        ));
    }
    if !negotiation
        .capabilities
        .iter()
        .any(|capability| capability == Function::Inventory.needs()[0].as_str())
    {
        return Err(NativeError::new(
            "capability_missing",
            "Subyard cannot list its yards. Update it.",
        ));
    }
    if negotiation.engine_version.is_empty() || negotiation.engine_version.len() > 128 {
        return Err(invalid_response("Subyard sent an invalid engine version."));
    }

    send(&request("context", "context.get"))?;
    let context: CurrentContext = response_result(receive()?, "context")?;
    if !safe_name(&context.yard_name) {
        return Err(invalid_response("Subyard sent an invalid current yard."));
    }

    send(&request("inventory", "owner.inventory"))?;
    let inventory: OwnerInventory = response_result(receive()?, "inventory")?;
    inventory.into_snapshot(negotiation.engine_version, context.yard_name)
}

#[cfg(test)]
fn request<'a>(id: &'a str, method: &'a str) -> RpcRequest<'a> {
    RpcRequest {
        version: PROTOCOL_VERSION,
        kind: "request",
        id,
        method,
    }
}

#[cfg(test)]
fn response_result<T: DeserializeOwned>(
    response: RpcResponse,
    expected_id: &str,
) -> Result<T, NativeError> {
    if response.version != PROTOCOL_VERSION {
        return Err(NativeError::new(
            "incompatible_engine",
            "Subyard sent an answer of another version. Update both.",
        ));
    }
    if response.kind != "response" || response.id != expected_id {
        return Err(invalid_response("Subyard sent an unexpected answer."));
    }
    if !response.operation_id.is_empty() && response.operation_id != expected_id {
        return Err(invalid_response(
            "Subyard sent an answer to another request.",
        ));
    }
    if let Some(fault) = response.error {
        let code = if safe_error_code(&fault.code) {
            fault.code
        } else {
            "yard_rpc_failed".to_string()
        };
        let message = match expected_id {
            "negotiate" => "Subyard and Veranda could not agree on a version. Update both.",
            "context" => "Subyard could not name the current yard.",
            "inventory" => "Subyard could not list the yards. Try again.",
            _ => "Subyard could not answer. Try again.",
        };
        return Err(NativeError::new(code, message));
    }
    let result = response
        .result
        .ok_or_else(|| invalid_response("Subyard sent an empty answer."))?;
    serde_json::from_value(result)
        .map_err(|_| invalid_response("Subyard sent a result that Veranda cannot read."))
}

impl OwnerInventory {
    pub(crate) fn into_snapshot(
        self,
        engine_version: String,
        current_yard_name: String,
    ) -> Result<LocalFleetSnapshot, NativeError> {
        if self.schema != 1
            || !safe_id(&self.host_id, 128)
            || self.host_id.contains('/')
            || self.host_id.contains('\\')
        {
            return Err(invalid_response(
                "Subyard sent an invalid name of the host.",
            ));
        }
        if !observation_time(&self.observed_at) {
            return Err(invalid_response(
                "Subyard sent an invalid observation time.",
            ));
        }
        if self.yards.len() > MAX_ARRAY_ITEMS {
            return Err(invalid_response("Subyard sent too many local yards."));
        }

        let mut yard_names = HashSet::with_capacity(self.yards.len());
        let mut yard_ids = HashSet::new();
        let mut yards = Vec::with_capacity(self.yards.len());
        for yard in self.yards {
            if !safe_name(&yard.name) || !yard_names.insert(yard.name.clone()) {
                return Err(invalid_response("Subyard sent an invalid local yard."));
            }
            // A shared ID would let one yard's saved state reach another.
            if yard
                .id
                .as_ref()
                .is_some_and(|id| !yard_id(id) || !yard_ids.insert(id.clone()))
            {
                return Err(invalid_response("Subyard sent an invalid yard identity."));
            }
            if yard.readiness.as_ref().is_some_and(|readiness| {
                readiness.findings > MAX_READINESS_COUNT
                    || readiness.unknown > MAX_READINESS_COUNT
                    || readiness
                        .observed_at
                        .as_ref()
                        .is_some_and(|time| !observation_time(time))
            }) {
                return Err(invalid_response(
                    "Subyard sent invalid results of yard checks.",
                ));
            }
            if !safe_id(yard.kind.as_str(), 128)
                || yard
                    .role
                    .as_ref()
                    .is_some_and(|role| !safe_id(role.as_str(), 128))
            {
                return Err(invalid_response("Subyard sent an invalid yard kind."));
            }
            if yard.state.is_empty()
                || yard.state.len() > 64
                || yard.state.chars().any(char::is_control)
            {
                return Err(invalid_response("Subyard sent an invalid yard state."));
            }
            if yard.waiting_for_addresses.len() > MAX_ARRAY_ITEMS
                || yard
                    .waiting_for_addresses
                    .iter()
                    .chain(&yard.start_state)
                    .any(|text| text.len() > 255 || text.chars().any(char::is_control))
            {
                return Err(invalid_response("Subyard sent an invalid start state."));
            }
            if yard.projects.len() > MAX_ARRAY_ITEMS {
                return Err(invalid_response("Subyard sent too many projects."));
            }

            let mut project_ids = HashSet::with_capacity(yard.projects.len());
            let mut projects = Vec::with_capacity(yard.projects.len());
            for project in yard.projects {
                if !safe_id(&project.project_id, 128)
                    || !safe_id(&project.name, 50)
                    || project
                        .mode
                        .as_ref()
                        .is_some_and(|mode| !safe_id(mode.as_str(), 128))
                    || !project_ids.insert(project.project_id.clone())
                {
                    return Err(invalid_response(
                        "Subyard sent an invalid project identity.",
                    ));
                }
                projects.push(LocalProject {
                    id: project.project_id,
                    name: project.name,
                    mode: project.mode,
                });
            }
            yards.push(LocalYard {
                id: yard.id,
                name: yard.name,
                kind: yard.kind,
                role: yard.role,
                state: yard.state,
                start_state: yard.start_state,
                waiting_for_addresses: yard.waiting_for_addresses,
                projects,
                readiness: yard.readiness,
            });
        }

        Ok(LocalFleetSnapshot {
            engine_version,
            observed_at: self.observed_at,
            current_yard_name,
            owner: LocalOwnerHost {
                id: self.host_id,
                yards,
            },
            connection_id: None,
            subyard: Subyard::default(),
            veranda_version: None,
        })
    }
}

pub(crate) fn write_frame<T: Serialize>(
    writer: &mut impl Write,
    value: &T,
) -> Result<(), NativeError> {
    let payload = serde_json::to_vec(value).map_err(|_| {
        NativeError::new("native_encode_failed", "Veranda could not write a request.")
    })?;
    if payload.is_empty() || payload.len() > MAX_FRAME_SIZE {
        return Err(NativeError::new(
            "invalid_frame",
            "Veranda refused to send an invalid request.",
        ));
    }
    writer
        .write_all(&(payload.len() as u32).to_be_bytes())
        .and_then(|_| writer.write_all(&payload))
        .and_then(|_| writer.flush())
        .map_err(|error| NativeError::io("Veranda could not write to Subyard", error))
}

pub(crate) fn read_frame<T: DeserializeOwned>(reader: &mut impl Read) -> Result<T, NativeError> {
    let mut header = [0_u8; 4];
    reader
        .read_exact(&mut header)
        .map_err(|error| NativeError::io("Veranda could not read from Subyard", error))?;
    let size = u32::from_be_bytes(header) as usize;
    if size == 0 || size > MAX_FRAME_SIZE {
        return Err(NativeError::new(
            "invalid_frame",
            "Subyard sent an answer of a size that is not allowed.",
        ));
    }
    let mut payload = vec![0; size];
    reader.read_exact(&mut payload).map_err(|error| {
        NativeError::io("Veranda could not read a whole answer of Subyard", error)
    })?;
    decode_frame(&payload).map_err(|_| {
        NativeError::new(
            "invalid_frame",
            "Subyard sent an answer that Veranda cannot read.",
        )
    })
}

/// Every text of a host comes through here, so none can hide or reorder what stands beside it.
fn decode_frame<T: DeserializeOwned>(payload: &[u8]) -> serde_json::Result<T> {
    let plain = payload.is_ascii() && !payload.windows(2).any(|pair| pair == b"\\u");
    if plain {
        return serde_json::from_slice(payload);
    }
    let mut answer = serde_json::from_slice(payload)?;
    crate::words::show_hidden(&mut answer);
    serde_json::from_value(answer)
}

fn invalid_response(message: &'static str) -> NativeError {
    NativeError::new("invalid_response", message)
}

fn observation_time(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && !value.chars().any(char::is_control)
}

/// The contract's lowercase UUID form.
pub(crate) fn yard_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
        })
}

pub(crate) fn safe_id(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value != "."
        && value != ".."
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub(crate) fn safe_name(value: &str) -> bool {
    value.len() <= 128
        && value
            .as_bytes()
            .first()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
}

#[cfg(test)]
fn safe_error_code(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::io::Cursor;

    fn response(id: &str, result: Value) -> Value {
        json!({
            "version": 1,
            "type": "response",
            "id": id,
            "operationId": if id == "negotiate" { "" } else { id },
            "result": result
        })
    }

    fn success_frames(capabilities: Value, inventory: Value) -> Vec<u8> {
        let values = [
            response(
                "negotiate",
                json!({
                    "version": 1,
                    "protocolMin": 1,
                    "protocolMax": 1,
                    "engineVersion": "0.4.0",
                    "capabilities": capabilities
                }),
            ),
            response(
                "context",
                json!({ "yardName": "default", "paths": { "hostBase": "/private" } }),
            ),
            response("inventory", inventory),
        ];
        let mut frames = Vec::new();
        for value in values {
            write_frame(&mut frames, &value).expect("fixture frame");
        }
        frames
    }

    fn valid_inventory() -> Value {
        json!({
            "schema": 1,
            "hostId": "owner-a",
            "observedAt": "2026-08-12T10:00:00Z",
            "yards": [{
                "name": "default",
                "kind": "container",
                "instance": "subyard",
                "state": "RUNNING",
                "sshPort": 2222,
                "devUser": "dev",
                "projects": [{
                    "projectId": "demo",
                    "name": "Demo",
                    "mode": "sync",
                    "target": "yard",
                    "sourceKey": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                }]
            }]
        })
    }

    fn run_exchange(frames: Vec<u8>) -> (Result<LocalFleetSnapshot, NativeError>, Vec<u8>) {
        let mut reader = Cursor::new(frames);
        let mut requests = Vec::new();
        let result = exchange(
            |request| write_frame(&mut requests, request),
            || read_frame(&mut reader),
        );
        (result, requests)
    }

    #[test]
    fn golden_exchange_returns_only_the_narrow_local_fleet() {
        let (snapshot, requests) = run_exchange(success_frames(
            json!(["snapshot", "owner-inventory-v1", "context"]),
            valid_inventory(),
        ));
        let snapshot = snapshot.expect("valid fleet");
        assert_eq!(snapshot.engine_version, "0.4.0");
        assert_eq!(snapshot.current_yard_name, "default");
        assert_eq!(snapshot.owner.id, "owner-a");
        assert_eq!(snapshot.owner.yards[0].projects[0].name, "Demo");

        let encoded = serde_json::to_string(&snapshot).expect("serialize fleet");
        for forbidden in ["hostBase", "sourceKey", "sshPort", "devUser", "target"] {
            assert!(
                !encoded.contains(forbidden),
                "leaked {forbidden}: {encoded}"
            );
        }

        let mut request_reader = Cursor::new(requests);
        let mut methods = VecDeque::new();
        for _ in 0..3 {
            let request: Value = read_frame(&mut request_reader).expect("request frame");
            methods.push_back(request["method"].as_str().unwrap().to_string());
        }
        assert_eq!(
            methods,
            VecDeque::from([
                "rpc.negotiate".to_string(),
                "context.get".to_string(),
                "owner.inventory".to_string()
            ])
        );
    }

    #[test]
    fn missing_owner_inventory_capability_fails_closed() {
        let (result, _) = run_exchange(success_frames(json!(["snapshot"]), valid_inventory()));
        assert_eq!(result.unwrap_err().code, "capability_missing");
    }

    #[test]
    fn incompatible_protocol_fails_closed() {
        let frames = {
            let mut frames = Vec::new();
            write_frame(
                &mut frames,
                &response(
                    "negotiate",
                    json!({
                        "version": 2,
                        "protocolMin": 2,
                        "protocolMax": 2,
                        "engineVersion": "1.0.0",
                        "capabilities": ["owner-inventory-v1", "context"]
                    }),
                ),
            )
            .unwrap();
            frames
        };
        let (result, _) = run_exchange(frames);
        assert_eq!(result.unwrap_err().code, "incompatible_engine");
    }

    #[test]
    fn malformed_and_oversized_frames_are_rejected() {
        let mut malformed = Cursor::new([0, 0, 0, 1, b'{']);
        assert_eq!(
            read_frame::<RpcResponse>(&mut malformed).unwrap_err().code,
            "invalid_frame"
        );

        for size in [0, MAX_FRAME_SIZE as u32 + 1] {
            assert_eq!(
                read_frame::<RpcResponse>(&mut Cursor::new(size.to_be_bytes()))
                    .unwrap_err()
                    .code,
                "invalid_frame"
            );
        }
    }

    #[test]
    fn an_answer_cannot_hide_a_character() {
        // Written as it is, and as an escape.
        for text in [
            r#"{"text":"\u202eKO"}"#.to_owned(),
            "{\"text\":\"\u{202e}KO\"}".into(),
        ] {
            let mut frame = (text.len() as u32).to_be_bytes().to_vec();
            frame.extend(text.bytes());
            let answer: Value = read_frame(&mut Cursor::new(frame)).unwrap();
            assert_eq!(answer["text"], "‹U+202E›KO");
        }
    }

    #[test]
    fn typed_owner_error_is_redacted_for_the_frontend() {
        let mut frames =
            success_frames(json!(["owner-inventory-v1", "context"]), valid_inventory());
        let mut reader = Cursor::new(&frames);
        let _: RpcResponse = read_frame(&mut reader).unwrap();
        let _: RpcResponse = read_frame(&mut reader).unwrap();
        let inventory_offset = reader.position() as usize;
        frames.truncate(inventory_offset);
        write_frame(
            &mut frames,
            &json!({
                "version": 1,
                "type": "response",
                "id": "inventory",
                "operationId": "inventory",
                "error": {
                    "code": "owner_inventory_failed",
                    "message": "private path must never cross IPC"
                }
            }),
        )
        .unwrap();

        let (result, _) = run_exchange(frames);
        let error = result.unwrap_err();
        assert_eq!(error.code, "owner_inventory_failed");
        assert!(!error.message.contains("private path"));
    }

    #[test]
    fn invalid_inventory_identity_is_rejected() {
        let mut inventory = valid_inventory();
        inventory["yards"][0]["projects"][0]["projectId"] = json!("../escape");
        let (result, _) = run_exchange(success_frames(
            json!(["owner-inventory-v1", "context"]),
            inventory,
        ));
        assert_eq!(result.unwrap_err().code, "invalid_response");
    }

    #[test]
    fn yard_identity_and_readiness_are_optional_and_validated() {
        let snapshot = |inventory| {
            let (result, _) = run_exchange(success_frames(
                json!(["owner-inventory-v1", "context"]),
                inventory,
            ));
            result.map(|snapshot| snapshot.owner.yards)
        };
        let id = "0b0e7a52-3c1d-4f6a-8b9c-0d1e2f3a4b5c";
        let yards = snapshot(valid_inventory()).unwrap();
        assert_eq!(yards[0].key(), YardKey::Name("default".into()));
        assert_eq!(yards[0].readiness, None);

        let mut inventory = valid_inventory();
        inventory["yards"][0]["id"] = json!(id);
        inventory["yards"][0]["readiness"] =
            json!({"freshness": "future-freshness", "findings": 2, "unknown": 0});
        let yards = snapshot(inventory.clone()).unwrap();
        assert_eq!(yards[0].key(), YardKey::Id(id.into()));
        let readiness = yards[0].readiness.as_ref().unwrap();
        assert_eq!(readiness.freshness.label(), "unknown");
        assert_eq!((readiness.findings, readiness.security_fail), (2, false));

        let mut second = inventory["yards"][0].clone();
        second["name"] = json!("copy");
        let mut shared = inventory.clone();
        shared["yards"].as_array_mut().unwrap().push(second);
        assert_eq!(snapshot(shared).unwrap_err().code, "invalid_response");
        for (field, value) in [
            ("/yards/0/id", json!("default")),
            ("/yards/0/id", json!(id.to_uppercase())),
            ("/yards/0/readiness/findings", json!(65537)),
            ("/yards/0/readiness/unknown", json!(-1)),
        ] {
            let mut invalid = inventory.clone();
            *invalid.pointer_mut(field).unwrap() = value;
            assert_eq!(
                snapshot(invalid).unwrap_err().code,
                "invalid_response",
                "{field}"
            );
        }
    }

    #[test]
    #[ignore = "requires a built `yard` on PATH and a disposable initialized owner host"]
    fn real_yard_process_returns_the_local_owner_inventory() {
        let snapshot = load_from_yard().expect("real local Yard RPC exchange");
        assert!(!snapshot.engine_version.is_empty());
        assert!(!snapshot.observed_at.is_empty());
        assert!(!snapshot.current_yard_name.is_empty());
        assert!(!snapshot.owner.id.is_empty());
        assert!(
            snapshot
                .owner
                .yards
                .iter()
                .any(|yard| yard.name == snapshot.current_yard_name),
            "current yard must be present in the owner inventory"
        );
    }
}
