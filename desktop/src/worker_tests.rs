//! A subprocess isolates PATH while exercising the actual worker, native RPC,
//! private atomic store, shutdown and reopen boundary. No GTK or live owner.
use super::*;
use crate::state::{OperationNote, StateKey};
use std::fs;
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const OWNER: &str = r#"#!/usr/bin/env python3
import datetime, json, os, struct, sys
root = os.environ['VERANDA_REOPEN_FIXTURE']
fixtures = os.environ['VERANDA_REOPEN_FRAMES']
events_during_read = os.environ.get('VERANDA_WORKER_EVENTS') == '1'
inventory_reads = 0
def fixture(name):
    with open(os.path.join(fixtures, name + '.frame'), 'rb') as source:
        return json.loads(source.read()[4:])['result']
def reply(request, result):
    value = {'version':1, 'type':'response', 'id':request['id'], 'result':result}
    if request['method'] != 'rpc.negotiate':
        value['operationId'] = request.get('operationId') or request['id']
    body = json.dumps(value).encode('utf8')
    sys.stdout.buffer.write(struct.pack('>I', len(body)) + body)
    sys.stdout.buffer.flush()
def event(sequence):
    with open(os.path.join(fixtures, 'snapshot-ready.frame'), 'rb') as source:
        value = json.loads(source.read()[4:])
    value.update(sequence=sequence, revision=sequence, event='incus.lifecycle', operationId='')
    body = json.dumps(value).encode('utf8')
    sys.stdout.buffer.write(struct.pack('>I', len(body)) + body)
    sys.stdout.buffer.flush()
while True:
    prefix = sys.stdin.buffer.read(4)
    if not prefix:
        break
    request = json.loads(sys.stdin.buffer.read(struct.unpack('>I', prefix)[0]))
    method = request['method']
    if method == 'owner.inventory':
        inventory_reads += 1
        if events_during_read and inventory_reads == 2:
            event(1)
            event(2)
    if method == 'operation.execute':
        fd = os.open(os.path.join(root, 'execute-observed'), os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, 'w') as output:
            output.write('1')
        os._exit(0)
    if method == 'operation.discard':
        fd = os.open(os.path.join(root, 'discard-observed'), os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
        with os.fdopen(fd, 'w') as output:
            output.write(request['operationId'] + '\n')
    if method == 'operation.plan':
        result = fixture('operation-exact')
        result['plan']['operationId'] = request['operationId']
        result['plan']['command'] = request['params']['command']
        result['plan']['arguments'] = request['params']['arguments']
        if os.path.exists(os.path.join(root, 'step')):
            with open(os.path.join(root, 'step')) as source:
                result['plan']['steps'][0].update(json.load(source))
        result['expiresAt'] = (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=60)).isoformat(timespec='seconds').replace('+00:00', 'Z')
    else:
        names = {'rpc.negotiate':'negotiate', 'owner.inventory':'owner-inventory', 'context.get':'context', 'profile.list':'profile-list', 'settings.list':'settings-list', 'host.sync.status':'host-sync-status', 'yard.status':'yard-status'}
        result = fixture(names[method]) if method in names else {'pong':True}
    if method == 'rpc.negotiate':
        # The published golden is illustrative and keeps an older revision.
        with open(os.path.join(fixtures, '..', 'vocabulary.json'), encoding='utf8') as source:
            result['contractRevision'] = json.load(source)['revision']
    reply(request, result)
"#;

#[test]
fn admitted_eof_stays_unknown_after_worker_reopen() {
    run_actor("worker::reopen_tests::reopen_actor", false);
}

#[test]
fn events_during_a_read_outdate_it_and_a_failed_read_needs_the_user() {
    run_actor("worker::reopen_tests::events_actor", true);
}

#[test]
fn a_new_name_is_saved_before_the_window_is_closed() {
    run_actor("worker::reopen_tests::rename_actor", true);
}

#[test]
fn a_plan_that_comes_back_to_its_review_has_the_new_name_of_its_host() {
    run_actor("worker::reopen_tests::notice_actor", true);
}

fn run_actor(actor: &str, events_during_read: bool) {
    let root = std::path::Path::new("/tmp").join(format!(
        "veranda-worker-reopen-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let script = root.join("yard");
    fs::write(&script, OWNER).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(root.clone())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let output = fs::File::create(root.join("actor.log")).unwrap();
    output
        .set_permissions(fs::Permissions::from_mode(0o600))
        .unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", actor, "--ignored", "--nocapture"])
        .process_group(0)
        .env("PATH", path)
        .env("VERANDA_REOPEN_FIXTURE", &root)
        .env(
            "VERANDA_WORKER_EVENTS",
            if events_during_read { "1" } else { "0" },
        )
        .env(
            "VERANDA_REOPEN_FRAMES",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../contract/yard-rpc/v1/fixtures"
            ),
        )
        .stdout(Stdio::from(output.try_clone().unwrap()))
        .stderr(Stdio::from(output))
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            // The isolated actor and every owned engine share this fresh group.
            let _ = Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .status();
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "worker reopen fixture exceeded its bounded deadline; {}",
                fs::read_to_string(root.join("actor.log")).unwrap()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(
        status.success(),
        "{}",
        fs::read_to_string(root.join("actor.log")).unwrap()
    );
    if !events_during_read {
        assert_eq!(
            fs::read_to_string(root.join("execute-observed")).unwrap(),
            "1"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

fn in_session(planned: Result<Planned, NativeError>) -> Box<OperationPlan> {
    match planned.unwrap() {
        Planned::Session(plan) => plan,
        Planned::Stream(_) => panic!("a stream of this computer"),
    }
}

// Invoked only by the bounded parent with a disposable PATH and private root.
#[test]
#[ignore]
fn reopen_actor() {
    let root = PathBuf::from(std::env::var_os("VERANDA_REOPEN_FIXTURE").unwrap());
    let (mut worker, updates) = Worker::start(root.join("private"), Probe::default());
    let mut state = loop {
        if let Update::Initialized { state, local, .. } = updates.recv_blocking().unwrap() {
            assert!(local.is_ok(), "fixture negotiation/inventory failed");
            break state.unwrap();
        }
    };
    // A read that was admitted ends, also if its host failed before its turn came.
    {
        let failed = NativeError::new("rpc_timeout", "Late.");
        let mut pending = worker.pending.0.lock().unwrap();
        pending.read(7, None, None, false);
        worker.events.lock().unwrap().finished(&None, Some(&failed));
        worker.pending.1.notify_one();
    }
    loop {
        if let Update::Fleet {
            generation, result, ..
        } = updates.recv_blocking().unwrap()
        {
            assert_eq!(
                (generation, result.unwrap_err().code),
                (7, "rpc_timeout".into())
            );
            break;
        }
    }
    worker.events.lock().unwrap().finished(&None, None);
    // A definite native rejection must release the persisted intent, even after
    // more than the 32-slot history bound, using the same UI save transition.
    let scope = Scope {
        connection: None,
        yard: None,
    };
    for index in 0..40 {
        assert!(worker.plan(
            PlanRequest {
                request: index,
                scope: scope.clone(),
                command: "config".into(),
                arguments: vec!["set".into(), "SSH_PORT".into(), "2223".into()],
                chosen: None,
                enter: false,
            },
            Default::default()
        ));
        let mut plan = loop {
            if let Update::Planned { result, .. } = updates.recv_blocking().unwrap() {
                break in_session(result);
            }
        };
        let id = plan.operation_id.clone();
        if index != 0 {
            plan.digest = "b".repeat(64);
        }
        state
            .intent(OperationNote {
                scope: StateKey {
                    connection: None,
                    host: "example-owner".into(),
                    yard: None,
                },
                operation_id: id.clone(),
                command: "config".into(),
                outcome: "unknown".into(),
                release: None,
            })
            .unwrap();
        if index == 0 {
            // Persistence rejects this before the client consumes the plan.
            // The worker must still explicitly discard that retained review.
            state.operations.last_mut().unwrap().command.clear();
        }
        assert!(worker.owner(OwnerCommand::Execute {
            request: index,
            plan,
            state: state.clone()
        }));
        loop {
            if let Update::Executed { result, .. } = updates.recv_blocking().unwrap() {
                let proof = result.expect_err("wrong digest cannot start execute");
                state.not_submitted(&id, &proof);
                break;
            }
        }
        if index == 0 {
            assert!(fs::read_to_string(root.join("discard-observed"))
                .unwrap()
                .lines()
                .any(|discarded| discarded == id));
        }
        worker.save_state(1, state.clone());
        loop {
            if let Update::StateSaved {
                revision: 1,
                result,
            } = updates.recv_blocking().unwrap()
            {
                result.unwrap();
                break;
            }
        }
    }
    assert!(
        !root.join("execute-observed").exists(),
        "definite rejections executed an owner request"
    );
    worker.close();
    while !matches!(updates.recv_blocking().unwrap(), Update::Closed) {}
    let (next, next_updates) = Worker::start(root.join("private"), Probe::default());
    worker = next;
    let updates = next_updates;
    state = loop {
        if let Update::Initialized { state, .. } = updates.recv_blocking().unwrap() {
            let state = state.unwrap();
            assert!(
                state.operations.is_empty(),
                "definite rejection consumed unknown history after reopen"
            );
            break state;
        }
    };
    assert!(worker.plan(
        PlanRequest {
            request: 1,
            scope: scope.clone(),
            command: "config".into(),
            arguments: vec!["set".into(), "SSH_PORT".into(), "2223".into()],
            chosen: None,
            enter: false,
        },
        Default::default()
    ));
    let plan = loop {
        if let Update::Planned { result, .. } = updates.recv_blocking().unwrap() {
            break in_session(result);
        }
    };
    let operation_id = plan.operation_id.clone();
    state
        .intent(OperationNote {
            scope: StateKey {
                connection: None,
                host: "example-owner".into(),
                yard: None,
            },
            operation_id: operation_id.clone(),
            command: "config".into(),
            outcome: "unknown".into(),
            release: None,
        })
        .unwrap();
    // The intent save encounters the same store lock contention as session
    // validation. It must preserve both the plan and the document baseline.
    use std::os::fd::AsRawFd;
    let lock = fs::File::open(root.join("private/connections.lock")).unwrap();
    assert_eq!(
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    assert!(worker.owner(OwnerCommand::Execute {
        request: 2,
        plan: plan.clone(),
        state: state.clone()
    }));
    loop {
        if let Update::Executed { result, .. } = updates.recv_blocking().unwrap() {
            let proof = result.expect_err("busy store cannot submit");
            assert_eq!(proof.0.code, "connection_store_busy");
            assert!(retryable_not_submitted(&proof.0));
            state.not_submitted(&operation_id, &proof);
            break;
        }
    }
    assert!(!root.join("execute-observed").exists());
    drop(lock);
    state
        .intent(OperationNote {
            scope: StateKey {
                connection: None,
                host: "example-owner".into(),
                yard: None,
            },
            operation_id: operation_id.clone(),
            command: "config".into(),
            outcome: "unknown".into(),
            release: None,
        })
        .unwrap();
    assert!(worker.owner(OwnerCommand::Execute {
        request: 2,
        plan,
        state: state.clone()
    }));
    let mut started = false;
    let mut unknown = false;
    while !started || !unknown {
        if let Update::Executed { result, .. } = updates.recv_blocking().unwrap() {
            assert_eq!(result.map_err(|failure| failure.0).unwrap(), operation_id);
            started = true;
        }
        for heard in worker.take_operations(drop) {
            let event = heard.event;
            if event.operation_id.as_deref() == Some(operation_id.as_str()) {
                assert_eq!(event.state, "unknown");
                state.outcome(&operation_id, &event.state);
                unknown = true;
            }
        }
    }
    assert_eq!(
        fs::read_to_string(root.join("execute-observed")).unwrap(),
        "1"
    );
    worker.save_state(1, state);
    loop {
        if let Update::StateSaved {
            revision: 1,
            result,
        } = updates.recv_blocking().unwrap()
        {
            result.unwrap();
            break;
        }
    }
    worker.close();
    while !matches!(updates.recv_blocking().unwrap(), Update::Closed) {}
    let (mut reopened, updates) = Worker::start(root.join("private"), Probe::default());
    loop {
        if let Update::Initialized { state, .. } = updates.recv_blocking().unwrap() {
            let state = state.unwrap();
            assert_eq!(state.operations.len(), 1);
            assert_eq!(state.operations[0].operation_id, operation_id);
            assert_eq!(state.operations[0].outcome, "unknown");
            break;
        }
    }
    reopened.close();
    while !matches!(updates.recv_blocking().unwrap(), Update::Closed) {}
}

// The parent runs this actor once with the existing framed OWNER and a private
// /tmp root. Two real receipts arrive during the first authoritative read.
#[test]
#[ignore]
fn events_actor() {
    let root = PathBuf::from(std::env::var_os("VERANDA_REOPEN_FIXTURE").unwrap());
    let (mut worker, updates) = Worker::start(root.join("private"), Probe::default());
    let fleet = |wanted: u64| loop {
        if let Update::Fleet {
            generation,
            invalidation,
            result,
            ..
        } = updates.recv_blocking().unwrap()
        {
            assert_eq!(generation, wanted);
            break (invalidation, result.is_ok());
        }
    };
    loop {
        if let Update::Initialized { local, .. } = updates.recv_blocking().unwrap() {
            assert!(local.is_ok());
            break;
        }
    }
    assert!(worker.read(11, None, None, true));
    let (first, success) = fleet(11);
    assert!(success);
    assert!(!worker.read_is_current(&None, first));
    // Reads repeat until no event of the owner or read of the client came meanwhile.
    loop {
        assert!(worker.read(11, None, None, false));
        let (next, success) = fleet(11);
        assert!(success);
        if worker.read_is_current(&None, next) {
            break;
        }
    }

    let missing = Some("missing".to_string());
    assert!(worker.read(13, missing.clone(), None, true));
    assert!(!fleet(13).1);
    assert!(!worker.read(13, missing, None, false));
    worker.close();
    while !matches!(updates.recv_blocking().unwrap(), Update::Closed) {}
}

#[test]
#[ignore = "isolated subprocess actor"]
fn rename_actor() {
    let root = PathBuf::from(std::env::var_os("VERANDA_REOPEN_FIXTURE").unwrap()).join("state");
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let store = root.join("connections.json");
    let saved = serde_json::json!({
        "schemaVersion": 1, "revision": 1, "selectedConnectionId": null,
        "connections": [{
            "id": "server", "hostId": "owner", "destination": "user@owner.test",
            "auth": {"kind": "agent"},
            "publicHostKey": "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEB",
            "fingerprint": "SHA256:RXm/ruZ0eTzRXKwi1AQEDynB0VgHQ2ac9KPSFdf/YnA",
        }],
    });
    fs::write(&store, saved.to_string()).unwrap();
    fs::set_permissions(&store, fs::Permissions::from_mode(0o600)).unwrap();
    let (mut worker, updates) = Worker::start(root, Probe::from_environment());
    worker.rename("server".into(), "Workshop".into());
    worker.close();
    let mut named = None;
    loop {
        match updates.recv_blocking().unwrap() {
            Update::Renamed { result } => named = result.unwrap().name,
            Update::Closed => break,
            _ => {}
        }
    }
    assert_eq!(named.as_deref(), Some("Workshop"));
    assert!(fs::read_to_string(store).unwrap().contains("Workshop"));
}

#[test]
#[ignore = "isolated subprocess actor"]
fn notice_actor() {
    use crate::operation::{Ask, Asked, Operation, Phase};
    use crate::task::{Place, Task};
    let root = PathBuf::from(std::env::var_os("VERANDA_REOPEN_FIXTURE").unwrap());
    let restarts = r#"{"id": "init.stage.network", "desired": "ready after a reboot"}"#;
    fs::write(root.join("step"), restarts).unwrap();
    let (mut worker, updates) = Worker::start(root.join("private"), Probe::default());
    let (command, arguments) = ("config", ["set", "SSH_PORT", "2223"].map(str::to_owned));
    let scope = Scope {
        connection: None,
        yard: None,
    };
    let request = PlanRequest {
        request: 1,
        scope: scope.clone(),
        command: command.into(),
        arguments: arguments.to_vec(),
        chosen: None,
        enter: false,
    };
    assert!(worker.plan(request, Default::default()));
    let plan = loop {
        if let Update::Planned { result, .. } = updates.recv_blocking().unwrap() {
            break result.unwrap();
        }
    };
    let task = |host: &str| {
        let named = format!("{host} (user@owner.test)");
        let place = Place {
            host,
            named: &named,
            yard: None,
            new: false,
        };
        Task::new(command, &arguments, place)
    };
    // The plan is one of this computer; only the words for a server matter here.
    let ask = Ask {
        request: 1,
        scope,
        key: StateKey {
            connection: Some("server".into()),
            host: "owner".into(),
            yard: None,
        },
        from: (1, None),
        command: command.into(),
        arguments: arguments.to_vec(),
        project: None,
        enter: false,
        place: Asked::Object,
        take: false,
        basis: None,
    };
    let mut operation = Operation::planning(ask, task("Workshop"));
    assert!(operation.reviewed(1, plan, "10:00".into(), Default::default()));
    let says = |operation: &Operation, host: &str| {
        let notice = operation.root.notice.as_ref().unwrap();
        let text = notice.restart.as_deref().unwrap();
        let first = format!("{host} (user@owner.test) may have to be restarted");
        assert!(text.starts_with(&first), "{text}");
    };
    says(&operation, "Workshop");
    operation.admitted("10:00".into());
    assert_eq!(operation.phase, Phase::Starting);
    operation.renamed(task("Studio"), Default::default());
    let busy = NativeError::new("connection_store_busy", "");
    operation.execution_not_submitted(&busy);
    assert!(operation.reviewing());
    says(&operation, "Studio");
    worker.close();
    while !matches!(updates.recv_blocking().unwrap(), Update::Closed) {}
}
