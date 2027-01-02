//! Manager regressions use the same synthetic subprocess owner as transport tests.
use super::*;
use crate::protected::protected_tests::StreamOwner;
use crate::transport::transport_tests::OwnerFixture;
use crate::vocabulary::CONTRACT_REVISION;

#[cfg(unix)]
#[test]
fn provisional_cancel_keeps_publication_guard_and_two_registry_ownership() {
    let fixture = OwnerFixture::new();
    let command = fixture.command("negotiation-blocked");
    let registry = Arc::new(Processes::default());
    let attempt = Arc::new(ConnectionAttempt::default());
    let registry_child = registry.clone();
    let attempt_child = attempt.clone();
    let opening = thread::spawn(move || {
        RpcClient::open_tracked_attempt(
            command,
            product_version(),
            Arc::new(|_| {}),
            Some(&registry_child),
            Some(&attempt_child.processes),
            None,
        )
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    let started = fixture.store_root().with_file_name("child.pid");
    while registry.tracked_count_for_test() == 0 || !started.exists() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    attempt.cancel();
    assert!(opening.join().unwrap().is_err());
    registry.shutdown();
    let published = AtomicBool::new(false);
    assert_eq!(
        attempt
            .publish(|| {
                published.store(true, Ordering::SeqCst);
                Ok(())
            })
            .unwrap_err()
            .code,
        "cancelled"
    );
    assert!(!published.load(Ordering::SeqCst));
    assert_eq!(attempt.processes.tracked_count_for_test(), 0);
    assert_eq!(registry.tracked_count_for_test(), 0);
    fixture.assert_child_reaped();
}

#[cfg(target_os = "linux")]
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoreActorRequest {
    version: u32,
    action: String,
    store_root: PathBuf,
    record_id: Option<String>,
    destination: Option<String>,
}

#[cfg(target_os = "linux")]
fn actor_private_directory(path: &std::path::Path) -> Result<(), &'static str> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let metadata = std::fs::symlink_metadata(path).map_err(|_| "invalid_actor_request")?;
    if !path.is_absolute()
        || std::fs::canonicalize(path).map_err(|_| "invalid_actor_request")? != path
        || !metadata.is_dir()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.permissions().mode() & 0o7777 != 0o700
    {
        return Err("invalid_actor_request");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn actor_read(path: &std::path::Path) -> Result<Vec<u8>, &'static str> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| "invalid_actor_request")?;
    let metadata = file.metadata().map_err(|_| "invalid_actor_request")?;
    if !metadata.is_file()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.permissions().mode() & 0o7777 != 0o600
        || metadata.nlink() != 1
        || metadata.len() > 4096
    {
        return Err("invalid_actor_request");
    }
    let mut bytes = Vec::new();
    file.take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| "invalid_actor_request")?;
    if bytes.len() > 4096 {
        return Err("invalid_actor_request");
    }
    Ok(bytes)
}

#[cfg(target_os = "linux")]
fn actor_write(path: &std::path::Path, bytes: &[u8]) -> Result<(), &'static str> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| "actor_failed")?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(|_| "actor_failed")?;
    file.write_all(bytes).map_err(|_| "actor_failed")?;
    file.sync_all().map_err(|_| "actor_failed")
}

#[cfg(target_os = "linux")]
fn actor_request(path: &std::path::Path) -> Result<StoreActorRequest, &'static str> {
    let root = path.parent().ok_or("invalid_actor_request")?;
    actor_private_directory(root)?;
    let owner = root.parent().ok_or("invalid_actor_request")?;
    actor_private_directory(owner)?;
    let name = owner
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let suffix = name.strip_prefix("veranda-transport-test-").unwrap_or("");
    if suffix.len() != 32
        || !suffix
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        || path.file_name().and_then(|name| name.to_str()) != Some("request.json")
        || root
            .file_name()
            .and_then(|name| name.to_str())
            .is_none_or(|name| !name.starts_with("store-actor-") || !transport::identity(name))
        || actor_read(&root.join(".marker"))? != b"veranda-store-actor-v1\n"
    {
        return Err("invalid_actor_request");
    }
    let request: StoreActorRequest =
        serde_json::from_slice(&actor_read(path)?).map_err(|_| "invalid_actor_request")?;
    if request.version != 1 || request.store_root != owner.join("connections") {
        return Err("invalid_actor_request");
    }
    actor_private_directory(&request.store_root)?;
    match request.action.as_str() {
        "lock-probe" if request.record_id.is_none() && request.destination.is_none() => {}
        "remove"
            if request.destination.is_none()
                && request
                    .record_id
                    .as_deref()
                    .is_some_and(transport::identity) => {}
        "repair"
            if request
                .record_id
                .as_deref()
                .is_some_and(transport::identity) =>
        {
            let endpoint = crate::ssh::Endpoint::parse(
                request
                    .destination
                    .as_deref()
                    .ok_or("invalid_actor_request")?,
            )
            .map_err(|_| "invalid_actor_request")?;
            if endpoint.host != "127.0.0.1" || endpoint.user.is_none() || endpoint.port < 1024 {
                return Err("invalid_actor_request");
            }
        }
        _ => return Err("invalid_actor_request"),
    }
    Ok(request)
}

#[cfg(target_os = "linux")]
fn actor_apply(request: StoreActorRequest) -> Result<(), &'static str> {
    if request.action == "lock-probe" {
        return crate::connections::try_store_lock_for_test(&request.store_root)
            .map(|_| ())
            .map_err(|error| {
                if error.code == "connection_store_busy" {
                    "connection_store_busy"
                } else {
                    "actor_failed"
                }
            });
    }
    let client = Client::new(request.store_root, Arc::new(|_| {}));
    let _shutdown = SmokeShutdown(client.clone());
    let id = request.record_id.ok_or("invalid_actor_request")?;
    if request.action == "remove" {
        let review = client.assess_removal(&id).map_err(|_| "actor_failed")?;
        return client
            .remove(&review.assessment_id, true)
            .map_err(|_| "actor_failed");
    }
    let previous = client
        .connections()
        .map_err(|_| "actor_failed")?
        .into_iter()
        .find(|record| record.id == id)
        .ok_or("actor_failed")?;
    if Some(&previous.destination) != request.destination.as_ref() {
        return Err("invalid_actor_request");
    }
    let review = client.repair(&id).map_err(|_| "actor_failed")?;
    if review.previous_fingerprint.as_deref() == Some(&review.fingerprint) {
        return Err("actor_failed");
    }
    let repaired = client
        .connect(&review.assessment_id, true, &review.fingerprint)
        .map_err(|_| "actor_failed")?;
    if repaired != previous {
        return Err("actor_failed");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "private request supplied only by the subprocess fixture"]
fn external_store_actor() {
    let path = PathBuf::from(
        std::env::var_os("VERANDA_TEST_STORE_ACTOR_REQUEST")
            .expect("marked store actor request required"),
    );
    let request = actor_request(&path).expect("invalid marked store actor request");
    let code = actor_apply(request).err().unwrap_or("ok");
    actor_write(&path.with_file_name("result"), code.as_bytes()).expect("private actor result");
}

#[cfg(target_os = "linux")]
fn run_store_actor(
    root: &std::path::Path,
    action: &str,
    record: Option<&ConnectionSummary>,
) -> String {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let directory = root
        .parent()
        .unwrap()
        .join(format!("store-actor-{}", random_id().unwrap()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&directory)
        .unwrap();
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    actor_write(&directory.join(".marker"), b"veranda-store-actor-v1\n").unwrap();
    let request = StoreActorRequest {
        version: 1,
        action: action.into(),
        store_root: root.to_path_buf(),
        record_id: record.map(|record| record.id.clone()),
        destination: (action == "repair").then(|| record.unwrap().destination.clone()),
    };
    let path = directory.join("request.json");
    actor_write(&path, &serde_json::to_vec(&request).unwrap()).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "client::client_tests::external_store_actor",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("VERANDA_TEST_STORE_ACTOR_REQUEST", path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "store actor failed");
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("store actor timed out");
        }
        thread::sleep(Duration::from_millis(10));
    }
    let result = actor_read(&directory.join("result")).unwrap();
    assert!(
        matches!(
            result.as_slice(),
            b"ok" | b"connection_store_busy" | b"actor_failed" | b"invalid_actor_request"
        ),
        "invalid actor status"
    );
    std::fs::remove_dir_all(directory).unwrap();
    String::from_utf8(result).unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn separate_process_store_lock_and_removal_reject_stale_cached_trust() {
    let fixture = ManagerFixture::with_registration("manager", true);
    let record = fixture.client.connections().unwrap().remove(0);
    let root = fixture.owner.store_root();
    let held = crate::connections::try_store_lock_for_test(&root).unwrap();
    assert_eq!(
        run_store_actor(&root, "lock-probe", None),
        "connection_store_busy"
    );
    drop(held);
    assert_eq!(run_store_actor(&root, "lock-probe", None), "ok");
    let plan = fixture
        .client
        .plan(
            Some(record.id.clone()),
            None,
            "config".into(),
            vec!["set".into(), "SSH_PORT".into(), "2223".into()],
        )
        .unwrap();
    assert_eq!(run_store_actor(&root, "remove", Some(&record)), "ok");
    assert!(!fixture.session.rpc.is_closed());
    assert_eq!(fixture.stats()["executes"], 0);
    assert!(fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .is_err());
    assert!(fixture.session.rpc.is_closed());
    assert!(fixture.client.fleet(Some(record.id)).is_err());
}

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../contract/yard-rpc/v1/fixtures")
        .join(format!("{name}.json"));
    serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()["result"].clone()
}
fn owner_noop_plan() -> Value {
    // Go's remote-operation no-op contract still requires the owner live recheck.
    let mut exact = fixture("operation-exact");
    exact["plan"]["confirmation"] = json!("never");
    exact["plan"]["confirmed"] = json!(true);
    exact["plan"]["steps"][0]["desired"] = exact["plan"]["steps"][0]["observed"].clone();
    exact["plan"]["steps"][0]["decision"] = json!("skip");
    exact
}

#[test]
fn owner_noop_exact_plan_allows_confirmed_never_but_rejects_confirmed_prompts() {
    let mut exact = owner_noop_plan();
    decode::<ExactPlan>(exact.clone())
        .unwrap()
        .validate("selection-1", "config")
        .unwrap();
    for policy in ["prompt-default-yes", "prompt-default-no"] {
        exact["plan"]["confirmation"] = json!(policy);
        assert_eq!(
            decode::<ExactPlan>(exact.clone())
                .unwrap()
                .validate("selection-1", "config")
                .unwrap_err()
                .code,
            "invalid_response"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn production_monitor_resyncs_a_gap_and_resubscribes_after_transport_loss() {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    const CHILD_ROOT: &str = "VERANDA_TEST_MONITOR_ROOT";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        actor_private_directory(&root).unwrap();
        actor_private_directory(root.parent().unwrap()).unwrap();
        assert_eq!(root.file_name().unwrap(), "monitor");
        assert_eq!(
            actor_read(&root.join(".marker")).unwrap(),
            b"veranda-monitor-v1\n"
        );
        let (sender, events) = mpsc::channel();
        let client = Client::new(
            root.join("connections"),
            Arc::new(move |event| {
                let _ = sender.send(event);
            }),
        );
        let _shutdown = SmokeShutdown(client.clone());
        assert_eq!(client.fleet(None).unwrap().observed_at, "initial-1");
        let key = SessionKey {
            connection: None,
            yard: None,
        };
        let initial = client.sessions.lock().unwrap()[&key].clone();
        let stats = || {
            initial
                .rpc
                .call(
                    "synthetic.monitor.stats",
                    "",
                    json!({}),
                    Duration::from_secs(2),
                )
                .unwrap()
        };
        assert_eq!(stats()["subscriptions"], 1);
        while events.try_recv().is_ok() {}
        initial
            .rpc
            .call(
                "synthetic.monitor.gap",
                "",
                json!({}),
                Duration::from_secs(2),
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let event = events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("production monitor did not autonomously resync the gap");
            if let Some(snapshot) = event.snapshot {
                assert_eq!(event.state, "connected");
                assert_eq!(snapshot.observed_at, "gap-resynced");
                break;
            }
        }
        assert!(Arc::ptr_eq(
            &initial,
            &client.sessions.lock().unwrap()[&key]
        ));
        assert_eq!(stats()["subscriptions"], 1);
        initial.rpc.kill_owned_child_for_test().unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut disconnected = false;
        loop {
            let event = events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("production monitor did not autonomously replace the lost transport");
            disconnected |= event.state == "disconnected";
            if let Some(snapshot) = event.snapshot {
                assert!(disconnected);
                assert_eq!(event.state, "connected");
                assert_eq!(snapshot.observed_at, "initial-2");
                break;
            }
        }
        let replacement = client.sessions.lock().unwrap()[&key].clone();
        assert!(!Arc::ptr_eq(&initial, &replacement));
        assert_eq!(
            replacement
                .rpc
                .call(
                    "synthetic.monitor.stats",
                    "",
                    json!({}),
                    Duration::from_secs(2)
                )
                .unwrap()["subscriptions"],
            1
        );
        // Exercise production callbacks during a real cache eviction. Keep all
        // other sessions in use so the named target is the sole eviction choice.
        let retired_key = SessionKey {
            connection: None,
            yard: Some("retired".into()),
        };
        let retired = client.session(retired_key.clone()).unwrap();
        let retired_weak = Arc::downgrade(&retired);
        drop(retired);
        let mut retained = Vec::new();
        for index in 0..MAX_SESSIONS - 2 {
            retained.push(
                client
                    .session(SessionKey {
                        connection: None,
                        yard: Some(format!("cached-{index}")),
                    })
                    .unwrap(),
            );
        }
        assert_eq!(client.sessions.lock().unwrap().len(), MAX_SESSIONS);
        while events.try_recv().is_ok() {}
        let acquire = |key: SessionKey| {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match client.session(key.clone()) {
                    Ok(session) => break session,
                    Err(error) if error.code == "request_capacity" && Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("cache eviction failed: {}", error.code),
                }
            }
        };
        let next = acquire(SessionKey {
            connection: None,
            yard: Some("next".into()),
        });
        assert!(!client.sessions.lock().unwrap().contains_key(&retired_key));
        assert_eq!(client.sessions.lock().unwrap().len(), MAX_SESSIONS);
        assert!(retired_weak.upgrade().is_none());
        // It is told once, and not as a lost connection.
        let told = events.try_iter();
        let told = told.filter(|event| event.yard.as_deref() == Some("retired"));
        assert_eq!(told.map(|event| event.state).collect::<Vec<_>>(), [EVICTED]);
        let identity = actor_read(&root.join("owner-3.identity")).unwrap();
        let pid: i32 = std::str::from_utf8(&identity)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            unsafe { libc::kill(pid, 0) },
            -1,
            "evicted child was not reaped"
        );
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
        retained.pop();
        let reopened = acquire(retired_key.clone());
        let ready = events
            .try_iter()
            .find(|event| event.yard.as_deref() == Some("retired") && event.state == "connected")
            .expect("reopened scope did not publish healthy inventory");
        let ready = ready
            .snapshot
            .expect("connected scope did not include its snapshot");
        assert_eq!(ready.observed_at, "initial-11");
        assert!(ready.owner.yards.iter().any(|yard| yard.name == "retired"));
        let reopened_stats = || {
            reopened
                .rpc
                .call(
                    "synthetic.monitor.stats",
                    "",
                    json!({}),
                    Duration::from_secs(2),
                )
                .unwrap()
        };
        assert_eq!(reopened_stats()["subscriptions"], 1);
        assert_eq!(reopened_stats()["inventoryQueries"], 1);
        assert_eq!(
            client.snapshot(&reopened).unwrap().observed_at,
            "initial-11"
        );
        assert_eq!(
            reopened_stats()["inventoryQueries"],
            1,
            "publication consumed the initial read"
        );
        assert!(Arc::ptr_eq(
            &client.session(retired_key).unwrap(),
            &reopened
        ));
        assert!(
            events
                .try_iter()
                .all(|event| event.yard.as_deref() != Some("retired")),
            "cached hits duplicated publication"
        );
        // Two scopes open at once and each finds room. The later one needs the room of the other.
        retained.pop();
        let scope = |yard: &str| SessionKey {
            connection: None,
            yard: Some(yard.into()),
        };
        let later = client.session_with_open(scope("later"), false, |key| {
            drop(acquire(scope("meanwhile")));
            client.open_session(key)
        });
        assert!(later.is_ok(), "a full cache refused what it had room for");
        assert_eq!(client.sessions.lock().unwrap().len(), MAX_SESSIONS);
        assert!(!client
            .sessions
            .lock()
            .unwrap()
            .contains_key(&scope("meanwhile")));
        let context_client = Client::new(root.join("scope-connections"), Arc::new(|_| {}));
        let _context_shutdown = SmokeShutdown(context_client.clone());
        for yard in ["wrong-scope", "unsafe-scope"] {
            assert_eq!(
                context_client.yard(None, yard.into()).err().unwrap().code,
                "invalid_response"
            );
            assert!(context_client.sessions.lock().unwrap().is_empty());
        }
        actor_write(
            &root.join("invalid-default-context"),
            b"invalid-context-v1\n",
        )
        .unwrap();
        assert_eq!(
            context_client.fleet(None).unwrap_err().code,
            "invalid_response"
        );
        assert!(context_client.sessions.lock().unwrap().is_empty());
        assert!(
            !root.join("unexpected-context-query").exists(),
            "invalid context reached inventory, subscription or detail queries"
        );
        // Retention is opt-in: the LRU and reconnect checks above keep their
        // original cache behavior. Reuse their children to prove real reaping.
        let held = client
            .plan(
                None,
                Some("next".into()),
                "config.set".into(),
                vec!["SSH_PORT".into(), "65001".into()],
            )
            .unwrap();
        let next_weak = Arc::downgrade(&next);
        drop(next);
        let reopened_weak = Arc::downgrade(&reopened);
        drop(reopened);
        let temporary = retained.pop().unwrap();
        let temporary_key = temporary.key.clone();
        let temporary_weak = Arc::downgrade(&temporary);
        while events.try_recv().is_ok() {}
        client
            .retain_read_scope(None, Some("default".into()))
            .unwrap();
        let wait_released = |weak: &Weak<Session>| {
            let deadline = Instant::now() + Duration::from_secs(2);
            while weak.upgrade().is_some() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            assert!(
                weak.upgrade().is_none(),
                "unused read session remained cached"
            );
        };
        wait_released(&reopened_weak);
        assert!(
            next_weak.upgrade().is_some(),
            "retention lost the exact plan's session"
        );
        assert!(client.sessions.lock().unwrap().contains_key(&temporary_key));
        assert!(Arc::ptr_eq(
            &replacement,
            &client.session(key.clone()).unwrap()
        ));
        drop(temporary);
        let _ = client.wake.try_send(());
        wait_released(&temporary_weak);
        assert!(!client.sessions.lock().unwrap().contains_key(&temporary_key));
        let started = client.execute(&held.plan_id, &held.digest, true).unwrap();
        assert_eq!(started.operation_id, held.operation_id);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let event = events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("retained exact plan did not complete");
            assert_ne!(
                event.state, "disconnected",
                "retirement reported transport loss"
            );
            if event.operation_id.as_deref() == Some(&held.operation_id) {
                assert_eq!(event.state, "completed");
                break;
            }
        }
        wait_released(&next_weak);
        assert!(client.running.lock().unwrap().is_empty());
        assert!(events.try_iter().all(|event| event.state != "disconnected"));
        for generation in [8, 10, 11] {
            let identity = actor_read(&root.join(format!("owner-{generation}.identity"))).unwrap();
            let pid: i32 = std::str::from_utf8(&identity)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            while unsafe { libc::kill(pid, 0) } == 0 && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(
                unsafe { libc::kill(pid, 0) },
                -1,
                "retired child was not reaped"
            );
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
        }
        let started = Instant::now();
        client.shutdown();
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(initial.rpc.is_closed() && replacement.rpc.is_closed());
        assert!(retained.iter().all(|session| session.rpc.is_closed()));
        assert!(client.sessions.lock().unwrap().is_empty());
        for generation in 1..=MAX_SESSIONS + 8 {
            let identity = actor_read(&root.join(format!("owner-{generation}.identity"))).unwrap();
            let identity = std::str::from_utf8(&identity).unwrap();
            let pid: i32 = identity.split_whitespace().next().unwrap().parse().unwrap();
            assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
        }
        return;
    }

    // Re-exec isolates PATH from parallel tests while reaching the actual open_session handler.
    let owner = OwnerFixture::new();
    let root = owner.store_root().parent().unwrap().join("monitor");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    actor_write(&root.join(".marker"), b"veranda-monitor-v1\n").unwrap();
    let command = owner.command("manager-monitor");
    let arguments: Vec<_> = command
        .get_args()
        .map(|value| value.to_str().unwrap())
        .collect();
    let fixture_arguments = serde_json::to_string(&arguments[3..]).unwrap();
    let source = arguments[2].replace(
        "mode, pid_file, fixtures = sys.argv[1:]",
        &format!(
            "mode, pid_file, fixtures = json.loads({})",
            serde_json::to_string(&fixture_arguments).unwrap()
        ),
    );
    let setup = format!(
        r#"
monitor_root = {root}
os.chmod(pid_file, 0o600)
generation_file = os.path.join(monitor_root, 'generation')
generation = int(open(generation_file).read()) + 1 if os.path.exists(generation_file) else 1
assert 1 <= generation <= 16
with open(generation_file, 'w') as output: output.write(str(generation))
os.chmod(generation_file, 0o600)
identity = os.path.join(monitor_root, 'owner-%d.identity' % generation)
with open('/proc/self/stat') as source: start = source.read().rsplit(')', 1)[1].split()[19]
with open(identity, 'w') as output: output.write('%d %s\n' % (os.getpid(), start))
os.chmod(identity, 0o600)
monitor_observed = 'initial-%d' % generation
subscriptions = 0
inventory_queries = 0
selected_yard = sys.argv[sys.argv.index('-Y') + 1] if '-Y' in sys.argv else 'default'
invalid_context = selected_yard in ('wrong-scope', 'unsafe-scope') or os.path.exists(os.path.join(monitor_root, 'invalid-default-context'))
"#,
        root = serde_json::to_string(root.to_str().unwrap()).unwrap()
    );
    let source = source.replace(
        "negotiate = read()",
        &format!("{setup}\nnegotiate = read()"),
    );
    let behavior = r#"    if method == 'context.get':
        context = fixture('context')['result']
        context['yardName'] = ('default' if selected_yard == 'wrong-scope' else '../escape') if invalid_context else selected_yard
        reply(request, context)
        continue
    if invalid_context:
        path = os.path.join(monitor_root, 'unexpected-context-query')
        with open(path, 'w') as output: output.write('unexpected-query\n')
        os.chmod(path, 0o600)
    if method == 'incus.events':
        subscriptions += 1
        reply(request, {'subscribed':True})
        continue
    if method == 'synthetic.monitor.stats':
        reply(request, {'subscriptions':subscriptions, 'inventoryQueries':inventory_queries})
        continue
    if method == 'synthetic.monitor.gap':
        monitor_observed = 'gap-resynced'
        event(1)
        event(3)
        reply(request, {'gapSent':True})
        continue
    if method == 'owner.inventory':
        inventory_queries += 1
        inventory = fixture('owner-inventory')['result']
        inventory['yards'].append({'name':'retired', 'kind':'container', 'state':'NOT_CREATED', 'projects':[]})
        inventory['observedAt'] = monitor_observed
        reply(request, inventory)
        continue
"#;
    let source = source.replace(
        "    method = request['method']\n",
        &format!("    method = request['method']\n{behavior}"),
    );
    let script = root.join("owner.py");
    actor_write(&script, source.as_bytes()).unwrap();
    let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    let wrapper = format!(
        "#!/bin/sh\nexec {} -u {} \"$@\"\n",
        quote(command.get_program().to_str().unwrap()),
        quote(script.to_str().unwrap())
    );
    crate::transport::transport_tests::write_script(&root.join("yard"), &wrapper);
    let path = std::env::join_paths(
        std::iter::once(root.clone())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "client::client_tests::production_monitor_resyncs_a_gap_and_resubscribes_after_transport_loss", "--nocapture", "--test-threads=1"])
        .env(CHILD_ROOT, &root).env("PATH", path)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null())
        .spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(
                status.success(),
                "isolated production monitor regression failed"
            );
            break;
        }
        if Instant::now() >= deadline {
            // Revoke only recorded fixture children whose UID, parent, group and start still match.
            for generation in 1..=MAX_SESSIONS + 8 {
                if let Ok(identity) = actor_read(&root.join(format!("owner-{generation}.identity")))
                {
                    let identity = std::str::from_utf8(&identity).unwrap();
                    let fields: Vec<_> = identity.split_whitespace().collect();
                    let pid: i32 = fields[0].parse().unwrap();
                    let entry = PathBuf::from(format!("/proc/{pid}"));
                    if let (Ok(metadata), Ok(current)) = (
                        entry.metadata(),
                        std::fs::read_to_string(entry.join("stat")),
                    ) {
                        let current: Vec<_> = current
                            .rsplit(')')
                            .next()
                            .unwrap()
                            .split_whitespace()
                            .collect();
                        if metadata.uid() == unsafe { libc::geteuid() }
                            && current[1] == child.id().to_string()
                            && current[2] == pid.to_string()
                            && current[19] == fields[1]
                        {
                            unsafe {
                                libc::kill(-pid, libc::SIGKILL);
                            }
                        }
                    }
                }
            }
            // Give the test's shutdown guard time to reap the revoked RPC child.
            let cleanup_deadline = Instant::now() + Duration::from_secs(2);
            while child.try_wait().unwrap().is_none() && Instant::now() < cleanup_deadline {
                thread::sleep(Duration::from_millis(10));
            }
            let _ = child.kill();
            let _ = child.wait();
            panic!("isolated production monitor regression exceeded its deadline");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

struct ManagerFixture {
    owner: OwnerFixture,
    client: Arc<Client>,
    session: Arc<Session>,
    /// Whether a session was to end already when the end of an operation was told.
    ends_early: Arc<AtomicBool>,
    events: mpsc::Receiver<VerandaEvent>,
}
impl ManagerFixture {
    fn new(mode: &str) -> Self {
        Self::with_registration(mode, false)
    }
    fn with_registration(mode: &str, registered: bool) -> Self {
        let owner = OwnerFixture::new();
        let (sender, events) = mpsc::channel();
        let handle = Arc::new(std::sync::OnceLock::<Weak<Client>>::new());
        let receiver = handle.clone();
        let ends_early = Arc::new(AtomicBool::new(false));
        let told = ends_early.clone();
        let client = Client::new(
            owner.store_root(),
            Arc::new(move |event: VerandaEvent| {
                // A receiver may call the client, so no lock is held while it runs.
                if event.state == "plan_dropped" {
                    if let Some(client) = receiver.get().and_then(Weak::upgrade) {
                        assert!(client.discard("already-dropped").is_err());
                    }
                }
                if event.operation_id.is_some() {
                    if let Some(client) = receiver.get().and_then(Weak::upgrade) {
                        let sessions = client.sessions.lock().unwrap();
                        let due = |one: &Arc<Session>| one.renew_at.lock().unwrap().is_some();
                        told.store(sessions.values().any(due), Ordering::Release);
                    }
                }
                let _ = sender.send(event);
            }),
        );
        let _ = handle.set(Arc::downgrade(&client));
        let dirty = Arc::new(AtomicBool::new(false));
        let epoch = Arc::new(AtomicU64::new(0));
        let callback_dirty = dirty.clone();
        let callback_epoch = epoch.clone();
        let original = owner.command(mode);
        let command = if mode == "manager-noop" {
            // Reuse the real subprocess fixture with a private no-op golden.
            let directory = owner.store_root().with_file_name("noop-fixtures");
            std::fs::create_dir(&directory).unwrap();
            let public =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contract/yard-rpc/v1/fixtures");
            for name in ["negotiate", "operation-exact", "owner-inventory"] {
                std::fs::copy(
                    public.join(format!("{name}.frame")),
                    directory.join(format!("{name}.frame")),
                )
                .unwrap();
            }
            let body = serde_json::to_vec(&json!({"result": owner_noop_plan()})).unwrap();
            let mut frame = (body.len() as u32).to_be_bytes().to_vec();
            frame.extend(body);
            std::fs::write(directory.join("operation-exact.frame"), frame).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
                    .unwrap();
                for name in ["negotiate", "operation-exact", "owner-inventory"] {
                    std::fs::set_permissions(
                        directory.join(format!("{name}.frame")),
                        std::fs::Permissions::from_mode(0o600),
                    )
                    .unwrap();
                }
            }
            let arguments: Vec<_> = original.get_args().collect();
            let mut command = std::process::Command::new(original.get_program());
            command
                .args(&arguments[..arguments.len() - 1])
                .arg(directory);
            command
        } else {
            original
        };
        let rpc = RpcClient::open_tracked(
            command,
            product_version(),
            Arc::new(move |event| {
                callback_dirty.store(true, Ordering::Release);
                if event.stale || event.event == "transport.disconnected" {
                    callback_epoch.fetch_add(1, Ordering::AcqRel);
                }
            }),
            Some(&client.processes),
        )
        .unwrap();
        let pin = registered.then(|| {
            let mut store = client.store.lock().unwrap();
            let consent = synthetic_trust(&mut store, None);
            let record = store
                .finalize_registration(consent, "example-owner")
                .unwrap();
            store.registered_ssh_command(&record.id).unwrap()
        });
        let key = SessionKey {
            connection: client
                .connections()
                .unwrap()
                .first()
                .map(|record| record.id.clone()),
            yard: None,
        };
        let session = Arc::new(Session {
            rpc,
            _pin: pin,
            key: key.clone(),
            host_id: "example-owner".into(),
            current_yard: "default".into(),
            yard_key: Some(YardKey::Name("default".into())),
            initial_snapshot: Mutex::new(None),
            dirty,
            epoch,
            retired: Arc::new(AtomicBool::new(false)),
            last_used: Mutex::new(Instant::now()),
            renew_at: Mutex::new(None),
            opened: Instant::now(),
            refreshing: AtomicBool::new(false),
        });
        client.sessions.lock().unwrap().insert(key, session.clone());
        Self {
            owner,
            client,
            session,
            ends_early,
            events,
        }
    }
    fn plan(&self) -> OperationPlan {
        // Its session stays open afterwards.
        self.client
            .plan(None, None, "start".into(), vec![])
            .unwrap()
    }
    fn stats(&self) -> Value {
        self.session
            .rpc
            .call("synthetic.stats", "", json!({}), Duration::from_secs(2))
            .unwrap()
    }
}

fn external_trust_change(fixture: &ManagerFixture, change: &str) {
    let id = fixture.session.key.connection.as_deref().unwrap();
    external_store_change(fixture.owner.store_root(), id, change);
}
fn external_store_change(root: PathBuf, id: &str, change: &str) {
    let mut other = ConnectionStore::new(root);
    match change {
        "repair" => {
            let pin = synthetic_trust(&mut other, Some(id));
            other.finalize_registration(pin, "example-owner").unwrap();
        }
        "remove" => {
            let assessment = other.prepare_remove(id).unwrap();
            other.remove(&assessment.token, true).unwrap();
        }
        "unrelated" => {
            let assessment = other
                .assess_test_key(
                    "other@unrelated.test:2222",
                    crate::ssh::HostKey {
                        key: "ssh-ed25519 CCCC".into(),
                        fingerprint: format!("SHA256:{}", "C".repeat(43)),
                    },
                    None,
                )
                .unwrap();
            let pin = other
                .consented_ssh_command(&assessment.token, true, &assessment.fingerprint)
                .unwrap();
            let record = other.finalize_registration(pin, "unrelated-owner").unwrap();
            other.select(Some(&record.id)).unwrap();
        }
        _ => unreachable!(),
    }
}

#[test]
fn external_trust_change_rejects_cached_owner_and_current_yard() {
    for change in ["repair", "remove"] {
        for yard in [None, Some("default".to_string())] {
            let fixture = ManagerFixture::with_registration("manager", true);
            external_trust_change(&fixture, change);
            let result = fixture.client.session_with_open(
                SessionKey {
                    connection: fixture.session.key.connection.clone(),
                    yard,
                },
                false,
                |_| panic!("stale cached trust must be rejected before reopening"),
            );
            assert!(result.is_err(), "accepted external {change}");
            assert!(fixture.session.rpc.is_closed());
            assert!(fixture.client.sessions.lock().unwrap().is_empty());
        }
    }
}

#[test]
fn external_trust_change_rejects_held_execution() {
    for change in ["repair", "remove"] {
        let fixture = ManagerFixture::with_registration("manager", true);
        let plan = fixture
            .client
            .plan(
                fixture.session.key.connection.clone(),
                None,
                "config".into(),
                vec!["set".into(), "SSH_PORT".into(), "2223".into()],
            )
            .unwrap();
        external_trust_change(&fixture, change);
        assert!(
            fixture
                .client
                .execute(&plan.plan_id, &plan.digest, true)
                .is_err(),
            "accepted external {change}"
        );
        assert!(fixture.session.rpc.is_closed());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn trust_refusals_before_any_store_side_effect_keep_sessions_plans_and_epoch() {
    let fixture = ManagerFixture::with_registration("manager", true);
    let connection = fixture.session.key.connection.clone().unwrap();
    let plan = fixture
        .client
        .plan(
            Some(connection.clone()),
            None,
            "config".into(),
            vec!["set".into(), "SSH_PORT".into(), "2223".into()],
        )
        .unwrap();
    let epoch = fixture.client.trust_epoch.load(Ordering::Acquire);
    let untouched = || assert_trust_untouched(&fixture, &plan, epoch);
    let removal = fixture.client.assess_removal(&connection).unwrap();
    let held = crate::connections::try_store_lock_for_test(&fixture.owner.store_root()).unwrap();
    assert_eq!(
        fixture
            .client
            .remove(&removal.assessment_id, true)
            .err()
            .unwrap()
            .code,
        "connection_store_busy"
    );
    drop(held);
    untouched();
    let removal = fixture.client.assess_removal(&connection).unwrap();
    assert_eq!(
        fixture
            .client
            .remove(&removal.assessment_id, false)
            .err()
            .unwrap()
            .code,
        "consent_declined"
    );
    untouched();
    assert!(fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .is_ok());
}

fn assert_trust_untouched(fixture: &ManagerFixture, plan: &OperationPlan, epoch: u64) {
    assert!(!fixture.session.rpc.is_closed());
    assert_eq!(fixture.client.sessions.lock().unwrap().len(), 1);
    assert!(fixture
        .client
        .plans
        .lock()
        .unwrap()
        .contains_key(&plan.plan_id));
    assert_eq!(fixture.client.trust_epoch.load(Ordering::Acquire), epoch);
    assert_eq!(fixture.client.connections().unwrap().len(), 1);
}

#[test]
fn removal_refused_by_a_read_only_check_keeps_sessions_plans_and_epoch() {
    let fixture = ManagerFixture::with_registration("manager", true);
    let connection = fixture.session.key.connection.clone().unwrap();
    let plan = fixture
        .client
        .plan(
            Some(connection.clone()),
            None,
            "config".into(),
            vec!["set".into(), "SSH_PORT".into(), "2223".into()],
        )
        .unwrap();
    let epoch = fixture.client.trust_epoch.load(Ordering::Acquire);
    // A pin path that is not a private file is refused before anything is removed.
    let pin = fixture
        .owner
        .store_root()
        .join(format!("veranda-stored-{connection}.known_hosts"));
    let _ = std::fs::remove_file(&pin);
    std::fs::create_dir(&pin).unwrap();
    let removal = fixture.client.assess_removal(&connection).unwrap();
    assert_eq!(
        fixture
            .client
            .remove(&removal.assessment_id, true)
            .err()
            .unwrap()
            .code,
        "unsafe_connection_store"
    );
    assert_trust_untouched(&fixture, &plan, epoch);
    std::fs::remove_dir(&pin).unwrap();
}

#[test]
fn reregistering_an_unchanged_endpoint_keeps_sessions_plans_and_epoch() {
    let fixture = ManagerFixture::with_registration("manager", true);
    let connection = fixture.session.key.connection.clone().unwrap();
    let plan = fixture
        .client
        .plan(
            Some(connection.clone()),
            None,
            "config".into(),
            vec!["set".into(), "SSH_PORT".into(), "2223".into()],
        )
        .unwrap();
    let epoch = fixture.client.trust_epoch.load(Ordering::Acquire);
    let pin = synthetic_trust(&mut fixture.client.store.lock().unwrap(), None);
    let record = fixture
        .client
        .commit_trust(|store| {
            let record = store.finalize_registration(pin, "example-owner")?;
            Ok((record.clone(), record.id))
        })
        .unwrap();
    assert_eq!(record.id, connection);
    assert_trust_untouched(&fixture, &plan, epoch);
    assert!(fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .is_ok());
}

#[test]
fn only_a_changed_registration_retires_a_session() {
    for (code, retire) in [
        ("connection_changed", true),
        ("connection_store_busy", false),
        ("invalid_connection_store", false),
        ("native_unavailable", false),
    ] {
        assert_eq!(
            retires_session(&NativeError::new(code, "message")),
            retire,
            "{code}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn transient_connection_store_errors_keep_session_and_reviewed_plan_for_retry() {
    let fixture = ManagerFixture::with_registration("manager", true);
    let plan = fixture
        .client
        .plan(
            fixture.session.key.connection.clone(),
            None,
            "start".into(),
            vec!["set".into(), "SSH_PORT".into(), "2223".into()],
        )
        .unwrap();
    let held = crate::connections::try_store_lock_for_test(&fixture.owner.store_root()).unwrap();
    assert_eq!(
        fixture
            .client
            .snapshot(&fixture.session)
            .err()
            .unwrap()
            .code,
        "connection_store_busy"
    );
    let error = fixture
        .client
        .execute_with_submission(&plan.plan_id, &plan.digest, true)
        .err()
        .unwrap();
    assert_eq!(error.error().code, "connection_store_busy");
    assert!(retryable_not_submitted(error.error()));
    let connection = fixture.session.key.connection.clone();
    assert_eq!(
        fixture
            .client
            .launch(connection.clone(), None, None, "shell".into())
            .err()
            .unwrap()
            .code,
        "connection_store_busy"
    );
    assert_eq!(
        fixture
            .client
            .shell_command(connection, None, None)
            .err()
            .unwrap()
            .code,
        "connection_store_busy"
    );
    assert_eq!(fixture.client.launch_count.load(Ordering::Acquire), 0);
    assert!(!fixture.session.rpc.is_closed());
    assert_eq!(fixture.client.sessions.lock().unwrap().len(), 1);
    assert_eq!(fixture.stats()["executes"], 0);
    drop(held);
    // An unavailable store directory produces a read I/O error before the
    // client can consume the review. Restoring it needs no new plan or session.
    let root = fixture.owner.store_root();
    let moved = root.with_extension("unavailable");
    std::fs::rename(&root, &moved).unwrap();
    let error = fixture
        .client
        .execute_with_submission(&plan.plan_id, &plan.digest, true)
        .err()
        .unwrap();
    std::fs::rename(&moved, &root).unwrap();
    assert_eq!(error.error().code, "connection_store_io");
    assert!(retryable_not_submitted(error.error()));
    {
        let plans = fixture.client.plans.lock().unwrap();
        let retained = plans.get(&plan.plan_id).unwrap();
        assert!(Arc::ptr_eq(&retained.session, &fixture.session));
        assert_eq!(retained.plan.digest, plan.digest);
        assert_eq!(
            retained.epoch,
            fixture.session.epoch.load(Ordering::Acquire)
        );
    }
    let started = fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap();
    assert_eq!(started.operation_id, plan.operation_id);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let event = fixture
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if event.operation_id.as_deref() == Some(&plan.operation_id) {
            assert_eq!(event.state, "completed");
            break;
        }
    }
    assert_eq!(
        fixture
            .client
            .execute(&plan.plan_id, &plan.digest, true)
            .err()
            .unwrap()
            .code,
        "plan_stale"
    );
    assert_eq!(fixture.stats()["executes"], 1);
}

#[test]
fn only_transient_store_errors_allow_retrying_an_unsubmitted_execution() {
    for code in [
        "confirmation_required",
        "connection_changed",
        "invalid_connection_store",
        "unsafe_connection_store",
        "native_unavailable",
        "plan_stale",
        "request_capacity",
        "disconnected",
        "desktop_state_changed",
    ] {
        assert!(!retryable_not_submitted(&NativeError::new(code, "message")));
    }
}

#[test]
fn unrelated_external_registration_and_selection_preserve_cached_trust() {
    let fixture = ManagerFixture::with_registration("manager", true);
    external_trust_change(&fixture, "unrelated");
    let session = fixture
        .client
        .session_with_open(fixture.session.key.clone(), false, |_| {
            panic!("unrelated registration reopened session")
        })
        .unwrap();
    assert!(Arc::ptr_eq(&session, &fixture.session));
    assert!(!session.rpc.is_closed());
    let pin = fixture
        .client
        .store
        .lock()
        .unwrap()
        .registered_ssh_command_bound(session._pin.as_ref().unwrap())
        .unwrap();
    assert!(pin.public_pin().contains("AAAA"));
    assert!(fixture.client.snapshot(&session).is_ok());
}

#[test]
fn external_trust_change_rejects_snapshot_and_bound_launch_pin() {
    for change in ["repair", "remove"] {
        let fixture = ManagerFixture::with_registration("manager", true);
        // The bound pin belongs to a live, negotiated subprocess owner. Launch
        // must not recapture another registration after preparing its descriptor.
        let _: OwnerInventory = query_for_test(&fixture.session.rpc, "owner.inventory");
        external_trust_change(&fixture, change);
        assert_eq!(
            fixture
                .client
                .store
                .lock()
                .unwrap()
                .registered_ssh_command_bound(fixture.session._pin.as_ref().unwrap())
                .err()
                .unwrap()
                .code,
            "connection_changed"
        );
        assert!(fixture.client.snapshot(&fixture.session).is_err());
        assert!(fixture.session.rpc.is_closed());
        assert!(fixture.client.sessions.lock().unwrap().is_empty());
    }
}
impl Drop for ManagerFixture {
    fn drop(&mut self) {
        self.client.shutdown();
    }
}

fn synthetic_trust(store: &mut ConnectionStore, repair: Option<&str>) -> ConsentedConnection {
    let marker = if repair.is_some() { 'B' } else { 'A' };
    let assessment = store
        .assess_test_key(
            "user@synthetic.test:2222",
            crate::ssh::HostKey {
                key: format!("ssh-ed25519 {}", marker.to_string().repeat(4)),
                fingerprint: format!("SHA256:{}", marker.to_string().repeat(43)),
            },
            repair,
        )
        .unwrap();
    store
        .consented_ssh_command(&assessment.token, true, &assessment.fingerprint)
        .unwrap()
}

enum TrustChange {
    Repair,
    Remove,
    FailedReadback,
    ExternalRepair,
    ExternalRemove,
    ExternalUnrelated,
}

fn opening_across_trust_change_is_rejected(change: TrustChange) {
    let owner = OwnerFixture::new();
    let client = Client::new(owner.store_root(), Arc::new(|_| {}));
    let record = {
        let mut store = client.store.lock().unwrap();
        let pin = synthetic_trust(&mut store, None);
        store.finalize_registration(pin, "example-owner").unwrap()
    };
    let key = SessionKey {
        connection: Some(record.id.clone()),
        yard: None,
    };
    let (ready, opened) = mpsc::sync_channel(1);
    let (resume, paused) = mpsc::sync_channel(1);
    let opening_client = client.clone();
    let command = owner.command("manager");
    let opening = thread::spawn(move || {
        opening_client.session_with_open(key, false, |key| {
            // This is an actual negotiated subprocess session holding the old
            // registration's pin; only its cache publication is deliberately paused.
            let pin = opening_client
                .store
                .lock()
                .unwrap()
                .registered_ssh_command(key.connection.as_deref().unwrap())?;
            let rpc = RpcClient::open(command, product_version(), Arc::new(|_| {}))?;
            let inventory: OwnerInventory = query_for_test(&rpc, "owner.inventory");
            let snapshot = inventory.into_snapshot(
                product_version().into(),
                "default".into(),
                crate::read_start::ReadStart::before(|| ()).0,
            )?;
            let session = Arc::new(Session {
                rpc,
                _pin: Some(pin),
                key: key.clone(),
                host_id: snapshot.owner.id.clone(),
                current_yard: "default".into(),
                yard_key: Some(YardKey::Name("default".into())),
                initial_snapshot: Mutex::new(Some(InitialSnapshot {
                    epoch: 0,
                    outcomes: 0,
                    changes: 0,
                    fleet: snapshot,
                })),
                dirty: Arc::new(AtomicBool::new(false)),
                epoch: Arc::new(AtomicU64::new(0)),
                retired: Arc::new(AtomicBool::new(false)),
                last_used: Mutex::new(Instant::now()),
                renew_at: Mutex::new(None),
                opened: Instant::now(),
                refreshing: AtomicBool::new(false),
            });
            ready.send(session.clone()).unwrap();
            paused.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(session)
        })
    });
    let old = opened.recv_timeout(Duration::from_secs(5)).unwrap();
    let _: Value = query_for_test(&old.rpc, "synthetic.stats");
    assert_eq!(old.host_id, record.host_id);
    if matches!(
        change,
        TrustChange::ExternalRepair | TrustChange::ExternalRemove | TrustChange::ExternalUnrelated
    ) {
        external_store_change(
            owner.store_root(),
            &record.id,
            match change {
                TrustChange::ExternalRepair => "repair",
                TrustChange::ExternalRemove => "remove",
                _ => "unrelated",
            },
        );
        assert_eq!(client.trust_epoch.load(Ordering::Acquire), 0);
    } else if !matches!(change, TrustChange::Remove) {
        let pin = synthetic_trust(&mut client.store.lock().unwrap(), Some(&record.id));
        let repaired = client.commit_trust(|store| {
            let repaired = store.finalize_registration(pin, "example-owner")?;
            if matches!(change, TrustChange::FailedReadback) {
                // Model a durability/readback error after the atomic rename:
                // persisted new trust must not leave the old opening usable.
                return Err(NativeError::new(
                    "connection_store_io",
                    "Synthetic verification failed after commit.",
                ));
            }
            Ok((repaired.clone(), repaired.id))
        });
        // Repair preserves both identifiers. HostID-only validation would accept
        // this old session even though its public key has explicitly been revoked.
        if matches!(change, TrustChange::FailedReadback) {
            assert!(repaired.is_err());
            assert_eq!(client.connections().unwrap(), vec![record.clone()]);
        } else {
            assert_eq!(repaired.unwrap(), record);
        }
        assert!(client
            .store
            .lock()
            .unwrap()
            .registered_ssh_command(&record.id)
            .unwrap()
            .public_pin()
            .contains("BBBB"));
    } else {
        let removal = client.assess_removal(&record.id).unwrap();
        client.remove(&removal.assessment_id, true).unwrap();
        assert!(client.connections().unwrap().is_empty());
    }
    resume.send(()).unwrap();
    if matches!(change, TrustChange::ExternalUnrelated) {
        let published = opening.join().unwrap().unwrap();
        assert!(Arc::ptr_eq(&published, &old));
        assert!(!old.rpc.is_closed());
        client.shutdown();
        return;
    }
    assert!(opening.join().unwrap().is_err());
    assert!(old.rpc.is_closed());
    assert!(old
        .rpc
        .call("synthetic.stats", "", json!({}), Duration::from_secs(1))
        .is_err());
    assert!(client.sessions.lock().unwrap().is_empty());
    assert!(client.opening.lock().unwrap().is_empty());
    client.shutdown();
}

fn query_for_test<T: for<'de> Deserialize<'de>>(rpc: &RpcClient, method: &str) -> T {
    decode(
        rpc.call(method, "", json!({}), Duration::from_secs(2))
            .unwrap(),
    )
    .unwrap()
}

#[test]
fn opening_with_revoked_key_cannot_publish_after_same_host_id_repair() {
    opening_across_trust_change_is_rejected(TrustChange::Repair);
}

#[test]
fn opening_cannot_publish_after_connection_removal() {
    opening_across_trust_change_is_rejected(TrustChange::Remove);
}

#[test]
fn opening_cannot_publish_after_a_committed_repair_reports_readback_failure() {
    opening_across_trust_change_is_rejected(TrustChange::FailedReadback);
}

#[test]
fn external_trust_change_checks_opening_publication_without_global_revision_invalidation() {
    for change in [
        TrustChange::ExternalRepair,
        TrustChange::ExternalRemove,
        TrustChange::ExternalUnrelated,
    ] {
        opening_across_trust_change_is_rejected(change);
    }
}

#[test]
fn current_yard_details_share_the_fleet_owner_process() {
    let manager = ManagerFixture::new("manager");
    let session = manager
        .client
        .session(SessionKey {
            connection: None,
            yard: Some("default".into()),
        })
        .unwrap();
    assert!(Arc::ptr_eq(&session, &manager.session));
    manager.client.yard(None, "default".into()).unwrap();
    assert_eq!(manager.client.sessions.lock().unwrap().len(), 1);
}

#[test]
fn profile_details_preserve_owner_ineligibility_and_surface_unknown_reasons() {
    for reason in ["lifecycle-only", "policy-disabled", "unknown-policy"] {
        let manager = ManagerFixture::new(&format!("manager-profile-{reason}"));
        for profiles in [
            manager
                .client
                .yard(None, "default".into())
                .unwrap()
                .profiles
                .map(|list| list.profiles),
            manager.client.host(None).unwrap().profiles,
        ] {
            let profiles = profiles.value().unwrap();
            assert!(!profiles[0].eligible);
            assert_eq!(profiles[0].eligibility.as_str(), reason);
            assert_eq!(
                profiles[0].eligibility(),
                if reason == "unknown-policy" {
                    "unknown"
                } else {
                    reason
                }
            );
        }
    }
}

fn keep_initial(session: &Session, fleet: &LocalFleetSnapshot) {
    *session.initial_snapshot.lock().unwrap() = Some(InitialSnapshot {
        epoch: session.epoch.load(Ordering::Acquire),
        outcomes: 0,
        changes: 0,
        fleet: fleet.clone(),
    });
}

#[test]
fn initial_inventory_is_used_once_and_invalidated_by_an_event_gap() {
    let manager = ManagerFixture::new("manager");
    let mut initial = decode::<OwnerInventory>(fixture("owner-inventory"))
        .unwrap()
        .into_snapshot(
            product_version().into(),
            "default".into(),
            crate::read_start::ReadStart::before(|| ()).0,
        )
        .unwrap();
    initial.observed_at = "initial-captured-snapshot".into();
    keep_initial(&manager.session, &initial);
    assert_eq!(
        manager.client.fleet(None).unwrap().observed_at,
        initial.observed_at
    );
    assert_ne!(
        manager.client.fleet(None).unwrap().observed_at,
        initial.observed_at
    );
    keep_initial(&manager.session, &initial);
    manager.session.epoch.fetch_add(1, Ordering::AcqRel);
    assert_ne!(
        manager.client.fleet(None).unwrap().observed_at,
        initial.observed_at
    );
}

#[test]
fn native_multiline_settings_preserve_values_and_reject_unsafe_controls() {
    let mut settings = fixture("settings-list");
    for kind in ["multiline", "link-list", "mount-list", "name-list"] {
        settings["settings"][0]["type"] = json!(kind);
        settings["settings"][0]["value"] = json!("first\nsecond");
        settings["settings"][0]["default"] = json!("first\nsecond");
        settings["settings"][0]["provenance"][0]["value"] = json!("first\nsecond");
        decode::<SettingsList>(settings.clone())
            .unwrap()
            .validate("default")
            .unwrap();
        settings["settings"][0]["value"] = json!("first\u{0}second");
        assert!(decode::<SettingsList>(settings.clone())
            .unwrap()
            .validate("default")
            .is_err());
    }
    settings["settings"][0]["type"] = json!("string");
    settings["settings"][0]["value"] = json!("first\nsecond");
    assert!(decode::<SettingsList>(settings)
        .unwrap()
        .validate("default")
        .is_err());
}

#[test]
fn omitted_optional_owner_fields_and_empty_arrays_match_real_go_projection() {
    let mut settings = fixture("settings-list");
    let setting = settings["settings"][0].as_object_mut().unwrap();
    setting.remove("value");
    setting.remove("default");
    setting.insert("valueAvailable".into(), json!(false));
    setting.insert("aliases".into(), json!([]));
    setting.insert("enum".into(), json!([]));
    for entry in setting["provenance"].as_array_mut().unwrap() {
        entry.as_object_mut().unwrap().remove("value");
    }
    decode::<SettingsList>(settings)
        .unwrap()
        .validate("default")
        .unwrap();
    let mut profiles = fixture("profile-list");
    for profile in profiles["profiles"].as_array_mut().unwrap() {
        profile.as_object_mut().unwrap().remove("diagnostic");
        profile.as_object_mut().unwrap().remove("descriptorVersion");
        profile["resources"] = json!([]);
    }
    decode::<ProfileList>(profiles)
        .unwrap()
        .validate("default")
        .unwrap();
    let mut sync = fixture("host-sync-status");
    sync.as_object_mut().unwrap().remove("git");
    sync["credentials"]["peers"] = json!([]);
    decode::<HostSyncStatus>(sync)
        .unwrap()
        .validate("example-owner")
        .unwrap();
}

#[test]
fn pending_host_identity_is_still_bound_and_bounded() {
    let mut sync = fixture("host-sync-status");
    sync["hostIdPending"] = json!(true);
    decode::<HostSyncStatus>(sync.clone())
        .unwrap()
        .validate("example-owner")
        .unwrap();
    for host in [
        "different-owner".to_string(),
        "x".repeat(129),
        "private/path".to_string(),
        "".to_string(),
    ] {
        sync["hostId"] = json!(host);
        assert!(decode::<HostSyncStatus>(sync.clone())
            .unwrap()
            .validate("example-owner")
            .is_err());
    }
}

#[test]
fn unavailable_setting_values_cannot_leak_through_direct_or_provenance_fields() {
    let mut settings = fixture("settings-list");
    settings["settings"][0]["valueAvailable"] = json!(false);
    assert!(decode::<SettingsList>(settings.clone())
        .unwrap()
        .validate("default")
        .is_err());
    settings["settings"][0]
        .as_object_mut()
        .unwrap()
        .remove("value");
    assert!(decode::<SettingsList>(settings.clone())
        .unwrap()
        .validate("default")
        .is_err());
    for entry in settings["settings"][0]["provenance"]
        .as_array_mut()
        .unwrap()
    {
        entry.as_object_mut().unwrap().remove("value");
    }
    decode::<SettingsList>(settings)
        .unwrap()
        .validate("default")
        .unwrap();
}

#[test]
fn all_forwarded_setting_and_profile_metadata_remains_bounded() {
    for (field, invalid) in [
        ("aliases", json!(["bad/path"])),
        ("aliases", json!(vec!["alias"; MAX_ARRAY_ITEMS + 1])),
        ("scopes", json!(["bad\nvalue"])),
        ("merge", json!("x".repeat(8193))),
        ("application", json!("x".repeat(8193))),
        ("owner", json!("x".repeat(8193))),
    ] {
        let mut settings = fixture("settings-list");
        settings["settings"][0][field] = invalid;
        assert!(
            decode::<SettingsList>(settings)
                .unwrap()
                .validate("default")
                .is_err(),
            "{field}"
        );
    }
    let mut profiles = fixture("profile-list");
    profiles["profiles"][0]["diagnostic"] = json!("x".repeat(129));
    assert!(decode::<ProfileList>(profiles)
        .unwrap()
        .validate("default")
        .is_err());
}

#[test]
fn owner_expiry_format_is_validated_and_held_deadline_never_exceeds_five_minutes() {
    let mut exact = fixture("operation-exact");
    exact["expiresAt"] = json!("not-a-date");
    assert!(decode::<ExactPlan>(exact)
        .unwrap()
        .validate("selection-1", "config")
        .is_err());
    let fixture = ManagerFixture::new("manager-long-expiry");
    let started = Instant::now();
    let plan = fixture.plan();
    let expires = fixture.client.plans.lock().unwrap()[&plan.plan_id].expires;
    assert!(expires <= Instant::now() + Duration::from_secs(300));
    assert!(expires > started + Duration::from_secs(290));
    fixture.client.discard(&plan.plan_id).unwrap();
    assert_eq!(fixture.stats()["retained"], 0);
}

#[test]
fn a_long_planning_can_be_cancelled_and_holds_nothing_else_up() {
    let fixture = ManagerFixture::new("manager-holds-plan");
    let cancel = PlanCancel::default();
    let plan = |cancel: &PlanCancel| {
        let arguments = vec!["set".into(), "SSH_PORT".into(), "2223".into()];
        let planned =
            fixture
                .client
                .plan_until(None, None, ("config".into(), arguments, None), cancel);
        planned.err().unwrap().code
    };
    thread::scope(|scope| {
        let planning = scope.spawn(|| plan(&cancel));
        while !matches!(*cancel.state(), Planning::Waiting(Some(_))) {
            thread::sleep(Duration::from_millis(5));
        }
        let (done, waits) = mpsc::channel();
        let client = fixture.client.clone();
        thread::spawn(move || done.send(client.discard("other").is_err()));
        assert_eq!(waits.recv_timeout(Duration::from_secs(2)), Ok(true));
        assert!(!planning.is_finished());
        assert_eq!(fixture.stats()["retained"], 1);
        assert!(cancel.cancel());
        assert_eq!(planning.join().unwrap(), "cancelled");
    });
    // The owner was told and stopped as well.
    assert_eq!(fixture.stats()["retained"], 0);
    assert_eq!(plan(&cancel), "cancelled");
    assert!(fixture.client.plans.lock().unwrap().is_empty());
}

/// The execution of a plan has the operation of its planning.
#[test]
fn a_cancellation_after_the_planning_leaves_the_execution_alone() {
    let fixture = ManagerFixture::new("manager-cancel");
    let cancel = PlanCancel::default();
    let arguments = vec!["set".into(), "SSH_PORT".into(), "2223".into()];
    let plan = fixture
        .client
        .plan_until(None, None, ("config".into(), arguments, None), &cancel)
        .unwrap();
    let started = fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap();
    assert!(!cancel.cancel());
    // The owner has read everything that was sent before this.
    assert_eq!(fixture.stats()["executes"], 1);
    assert_eq!(outcome(&fixture, &started.operation_id), None);
    assert!(!fixture.client.running.lock().unwrap().is_empty());
    fixture.client.cancel(&started.operation_id).unwrap();
    let ended = fixture.events.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(ended.state, "cancelled");
    // Its session ends after that, or "reconnecting" could come before it.
    assert!(!fixture.ends_early.load(Ordering::Acquire));
    let stale = fixture.events.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_ne!(stale.state, "cancelled");
    assert!(fixture.client.outdated(&fixture.session));
}

#[test]
fn a_cancellation_ends_the_wait_even_if_the_owner_cannot_be_told() {
    let fixture = ManagerFixture::new("manager-deaf-plan");
    let cancel = PlanCancel::default();
    let rpc = &fixture.session.rpc;
    thread::scope(|scope| {
        let planning = scope.spawn(|| {
            let arguments = vec!["set".into(), "SSH_PORT".into(), "2223".into()];
            let client = &fixture.client;
            client.plan_until(None, None, ("config".into(), arguments, None), &cancel)
        });
        while !matches!(*cancel.state(), Planning::Waiting(Some(_))) {
            thread::sleep(Duration::from_millis(5));
        }
        // More than a pipe holds, so that the writer stands still and the queue fills up.
        let filler = json!({"filler": "x".repeat(400_000)});
        rpc.begin("synthetic.stats", "", filler).unwrap();
        let mut refused = 0;
        while refused < 20 {
            match rpc.cancel("operation-other") {
                Ok(()) => refused = 0,
                Err(error) => {
                    assert_eq!(error.code, "request_capacity");
                    refused += 1;
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        let asked = Instant::now();
        assert!(cancel.cancel());
        let error = planning.join().unwrap().err().unwrap();
        assert_eq!(error.code, "cancelled");
        assert!(asked.elapsed() < Duration::from_secs(2));
    });
    // The owner now answers the plan. Nobody can execute it, and the session goes on.
    fixture.owner.release();
    let deadline = Instant::now() + Duration::from_secs(5);
    while rpc
        .call("synthetic.stats", "", json!({}), Duration::from_secs(5))
        .is_err()
    {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(fixture.client.plans.lock().unwrap().is_empty());
}

#[test]
fn a_cancelled_planning_says_so_whatever_else_went_wrong() {
    let fault = || NativeError::new("plan_failed", "Fixed text.");
    let cancel = PlanCancel::default();
    assert!(cancel.cancel() && cancel.cancel());
    assert_eq!(cancel.failed(fault()).code, "cancelled");
    let ended = PlanCancel::default();
    assert_eq!(ended.failed(fault()).code, "plan_failed");
    assert!(!ended.cancel());
    assert_eq!(ended.failed(fault()).code, "plan_failed");
}

#[test]
fn every_planning_may_take_as_long_as_a_real_yard_needs() {
    assert!(transport::PLAN_LIMIT >= Duration::from_secs(90));
}

#[test]
fn outgoing_plan_arguments_keep_the_original_64_item_limit() {
    let fixture = ManagerFixture::new("manager");
    let error = fixture
        .client
        .plan(None, None, "config".into(), vec!["arg".into(); 65])
        .err()
        .unwrap();
    assert_eq!(error.code, "invalid_response");
    assert_eq!(
        fixture.stats(),
        json!({"executes":0,"discards":0,"retained":0})
    );
    let plan = fixture
        .client
        .plan(None, None, "config".into(), vec!["arg".into(); 64])
        .unwrap();
    fixture.client.discard(&plan.plan_id).unwrap();
}

#[test]
fn expired_and_malformed_owner_plans_are_discarded_without_native_capability_or_execution() {
    for (mode, code) in [
        ("manager-expired", "plan_stale"),
        ("manager-bad-expiry", "invalid_response"),
    ] {
        let fixture = ManagerFixture::new(mode);
        let error = fixture
            .client
            .plan(None, None, "config".into(), vec![])
            .err()
            .unwrap();
        assert_eq!(error.code, code);
        assert!(fixture.client.plans.lock().unwrap().is_empty());
        assert_eq!(
            fixture.stats(),
            json!({"executes":0,"discards":1,"retained":0})
        );
    }
}

#[test]
fn declining_execution_preserves_review_but_confirmed_attempt_is_single_use() {
    reviewed_execution_is_explicit_and_single_use("manager", "prompt-default-yes");
}

#[test]
fn owner_noop_execution_still_requires_explicit_confirmation_and_single_use_review() {
    reviewed_execution_is_explicit_and_single_use("manager-noop", "never");
}

fn reviewed_execution_is_explicit_and_single_use(mode: &str, confirmation: &str) {
    let fixture = ManagerFixture::new(mode);
    let plan = fixture.plan();
    assert_eq!(plan.confirmation, confirmation);
    assert_eq!(
        fixture.stats(),
        json!({"executes":0,"discards":0,"retained":1})
    );
    assert_eq!(
        fixture
            .client
            .execute(&plan.plan_id, &plan.digest, false)
            .err()
            .unwrap()
            .code,
        "confirmation_required"
    );
    assert!(fixture
        .client
        .plans
        .lock()
        .unwrap()
        .contains_key(&plan.plan_id));
    assert_eq!(fixture.stats()["executes"], 0);
    let started = fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap();
    assert_eq!(started.operation_id, plan.operation_id);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let event = fixture
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if event.operation_id.as_deref() == Some(&plan.operation_id) {
            assert_eq!(event.state, "completed");
            break;
        }
    }
    assert!(fixture.client.running.lock().unwrap().is_empty());
    assert!(fixture.client.snapshot(&fixture.session).is_ok());
    assert_eq!(
        fixture
            .client
            .execute(&plan.plan_id, &plan.digest, true)
            .err()
            .unwrap()
            .code,
        "plan_stale"
    );
    assert_eq!(fixture.stats()["executes"], 1);
}

#[test]
fn submission_errors_are_proven_before_any_execute_rpc_admission() {
    let fixture = ManagerFixture::new("manager");
    for index in 0..40 {
        let plan = fixture.plan();
        if index % 2 == 0 {
            fixture
                .client
                .plans
                .lock()
                .unwrap()
                .get_mut(&plan.plan_id)
                .unwrap()
                .expires = Instant::now() - Duration::from_secs(1);
        }
        let digest = if index % 2 == 0 {
            plan.digest.clone()
        } else {
            "b".repeat(64)
        };
        let proof = fixture
            .client
            .execute_with_submission(&plan.plan_id, &digest, true)
            .err()
            .unwrap();
        assert_eq!(proof.error().code, "plan_stale");
        assert_eq!(fixture.stats()["executes"], 0);
        assert!(fixture.client.running.lock().unwrap().is_empty());
    }
    let plan = fixture.plan();
    let proof = fixture
        .client
        .execute_with_submission(&plan.plan_id, &plan.digest, false)
        .err()
        .unwrap();
    assert_eq!(proof.error().code, "confirmation_required");
    assert_eq!(fixture.stats()["executes"], 0);
    fixture.client.discard(&plan.plan_id).unwrap();
}

#[test]
fn transport_loss_after_execute_admission_is_an_unknown_event() {
    let fixture = ManagerFixture::new("manager-transport-loss");
    let plan = fixture.plan();
    let started = fixture
        .client
        .execute_with_submission(&plan.plan_id, &plan.digest, true)
        .unwrap();
    assert_eq!(started.operation_id(), plan.operation_id);
    // The owned subprocess exits without a response after receiving execute.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let event = fixture
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if event.operation_id.as_deref() == Some(plan.operation_id.as_str()) {
            assert_eq!(event.state, "unknown");
            break;
        }
    }
    assert_eq!(
        std::fs::read_to_string(
            fixture
                .owner
                .store_root()
                .with_file_name("execute-admitted")
        )
        .unwrap(),
        "1"
    );
    assert!(fixture.client.running.lock().unwrap().is_empty());
}

#[test]
fn wrong_digest_consumes_review_and_discards_owner_plan_without_execution() {
    let fixture = ManagerFixture::new("manager");
    let plan = fixture.plan();
    let wrong = "b".repeat(64);
    assert_ne!(wrong, plan.digest);
    assert_eq!(
        fixture
            .client
            .execute(&plan.plan_id, &wrong, true)
            .err()
            .unwrap()
            .code,
        "plan_stale"
    );
    assert_eq!(
        fixture
            .client
            .execute(&plan.plan_id, &plan.digest, true)
            .err()
            .unwrap()
            .code,
        "plan_stale"
    );
    assert_eq!(
        fixture.stats(),
        json!({"executes":0,"discards":1,"retained":0})
    );
}

#[test]
fn cleared_stale_flag_cannot_make_an_old_epoch_plan_valid_again() {
    let fixture = ManagerFixture::new("manager");
    let plan = fixture.plan();
    fixture.session.epoch.fetch_add(1, Ordering::AcqRel);
    fixture.session.rpc.take_stale();
    assert_eq!(
        fixture
            .client
            .execute(&plan.plan_id, &plan.digest, true)
            .err()
            .unwrap()
            .code,
        "plan_stale"
    );
    assert_eq!(fixture.stats()["executes"], 0);
    assert_eq!(fixture.stats()["retained"], 0);
}

#[test]
fn gap_during_planning_discards_the_review_before_it_can_be_executed() {
    let fixture = ManagerFixture::new("manager-gap-plan");
    let error = fixture
        .client
        .plan(None, None, "config".into(), vec![])
        .err()
        .unwrap();
    assert_eq!(error.code, "plan_stale");
    assert!(fixture.client.plans.lock().unwrap().is_empty());
    assert_eq!(fixture.stats()["executes"], 0);
    assert_eq!(fixture.stats()["retained"], 0);
}

#[test]
fn gap_during_snapshot_is_not_erased_by_the_query_completion() {
    let fixture = ManagerFixture::new("manager-gap-snapshot");
    let _ = snapshot(&fixture.session, (0, 0));
    assert!(fixture.session.dirty.load(Ordering::Acquire));
    assert!(
        fixture.session.rpc.take_stale(),
        "a gap occurring during a snapshot still needs resync"
    );
}

#[test]
fn immediate_cancellation_cannot_overtake_the_execute_request() {
    for _ in 0..8 {
        let fixture = ManagerFixture::new("manager-cancel");
        let plan = fixture.plan();
        let started = fixture
            .client
            .execute(&plan.plan_id, &plan.digest, true)
            .unwrap();
        fixture.client.cancel(&started.operation_id).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let event = fixture
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            if event.operation_id.as_deref() == Some(&started.operation_id) {
                assert_eq!(event.state, "cancelled");
                break;
            }
        }
        assert!(fixture.client.running.lock().unwrap().is_empty());
        assert_eq!(fixture.stats()["executes"], 1);
    }
}
fn closes(session: &Session) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !session.rpc.is_closed() {
        assert!(Instant::now() < deadline, "the session was kept");
        thread::sleep(Duration::from_millis(5));
    }
}
/// Keeps the monitor from opening the local owner of this machine instead.
fn without_reopening(fixture: &ManagerFixture) {
    fixture.session.refreshing.store(true, Ordering::Release);
}

#[test]
fn a_refused_read_renews_a_young_session_at_its_age_limit() {
    for refused in ["profile.list", "yard.status"] {
        let fixture = ManagerFixture::new(&format!("manager-refuses-{refused}"));
        without_reopening(&fixture);
        let read = fixture.client.yard(None, "default".into()).unwrap();
        let refusal = match refused {
            "yard.status" => failure(&read.diagnostics),
            _ => failure(&read.profiles),
        };
        assert_eq!(refusal.unwrap().code, "owner_context_changed");
        assert!(read.settings.value().is_ok());
        closes(&fixture.session);
        assert!(fixture.session.opened.elapsed() >= RENEW_AGE, "{refused}");
    }
}

#[test]
fn an_outdated_session_ends_after_its_operation() {
    let fixture = ManagerFixture::new("manager-cancel");
    without_reopening(&fixture);
    let plan = fixture.plan();
    let started = fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap();
    fixture
        .client
        .renew(&fixture.session, Instant::now(), Duration::ZERO);
    thread::sleep(RENEW_RETRY * 3);
    assert!(!fixture.session.rpc.is_closed());
    fixture.client.cancel(&started.operation_id).unwrap();
    closes(&fixture.session);
    assert_eq!(
        outcome(&fixture, &started.operation_id).as_deref(),
        Some("cancelled")
    );
}

fn assert_renewed(mode: &str, command: &str, expected: &str) {
    let fixture = ManagerFixture::new(mode);
    without_reopening(&fixture);
    let client = &fixture.client;
    let plan = client.plan(None, None, command.into(), vec![]).unwrap();
    client.execute(&plan.plan_id, &plan.digest, true).unwrap();
    loop {
        let event = fixture.events.recv_timeout(Duration::from_secs(5)).unwrap();
        if event.operation_id.as_deref() == Some(&plan.operation_id) && event.answer.is_some() {
            assert_eq!(event.state, expected);
            if mode == "manager-stale-execution" {
                assert_eq!(event.error.unwrap().code, "plan_stale");
            }
            assert!(client.outdated(&fixture.session), "{mode}");
            break;
        }
    }
    closes(&fixture.session);
}

#[test]
fn settings_session_ends_after_a_failed_change() {
    assert_renewed("manager-refused-execution", "init", "failed");
}

#[test]
fn settings_session_ends_after_an_unknown_change() {
    assert_renewed("manager-follow-ups-failed", "init", "unknown");
}

#[test]
fn settings_session_ends_after_a_stale_execution_of_any_command() {
    assert_renewed("manager-stale-execution", "start", "failed");
}

#[test]
fn settings_session_ends_after_a_stale_execution_on_a_stream() {
    use protected::Kind;
    let fixture = ManagerFixture::new("manager");
    without_reopening(&fixture);
    let owner = StreamOwner::new(Kind::RootPassword, &["error:plan_stale"]);
    let plan = fixture
        .client
        .plan_on_stream(
            fixture.session.clone(),
            owner.command(),
            protected_request(&fixture, Kind::RootPassword),
            None,
            &Default::default(),
        )
        .unwrap();
    assert!(matches!(plan.outcome(None), protected::Outcome::Unknown(e) if e.code == "plan_stale"));
    assert!(fixture.client.outdated(&fixture.session));
    closes(&fixture.session);
}

#[test]
fn a_session_does_not_outlive_the_release_or_the_settings_that_it_opened_with() {
    for (command, ends) in [("update", true), ("config", true), ("start", false)] {
        // An older Subyard reports nothing that is still to do.
        let fixture = ManagerFixture::new("manager");
        without_reopening(&fixture);
        let client = &fixture.client;
        let plan = client.plan(None, None, command.into(), vec![]).unwrap();
        client.execute(&plan.plan_id, &plan.digest, true).unwrap();
        loop {
            let event = fixture.events.recv_timeout(Duration::from_secs(5)).unwrap();
            if event.operation_id.as_deref() == Some(&*plan.operation_id) && event.answer.is_some()
            {
                assert_eq!(event.state, "completed", "{command}");
                break;
            }
        }
        if ends {
            closes(&fixture.session);
        } else {
            thread::sleep(RENEW_RETRY * 3);
            assert!(!fixture.session.rpc.is_closed());
        }
    }
}

#[test]
fn a_session_that_opened_before_a_change_is_neither_kept_nor_used() {
    let fixture = ManagerFixture::new("manager-cancel");
    without_reopening(&fixture);
    let client = &fixture.client;
    let plan = fixture.plan();
    let started = client.execute(&plan.plan_id, &plan.digest, true).unwrap();
    // Another yard is being opened: its process has the old settings already.
    let key = SessionKey {
        connection: None,
        yard: Some("work".into()),
    };
    let open = |change: bool| {
        client.session_with_open(key.clone(), false, |_| {
            let session = named_session(&fixture, "manager", YardKey::Name("work".into()));
            client.sessions.lock().unwrap().remove(&key);
            if change {
                client.renew(&fixture.session, Instant::now(), Duration::ZERO);
            }
            Ok(session)
        })
    };
    let refused = open(true).err().unwrap();
    assert_eq!(refused.code, REPLACED);
    assert!(!client.sessions.lock().unwrap().contains_key(&key));
    assert!(client.backoff.lock().unwrap().is_empty(), "no failure");
    // The open session serves nobody any more, and its operation goes on.
    let owner = &fixture.session.key;
    assert!(client.cached_session(owner).unwrap().is_none());
    assert!(client
        .verify_in(Ok(fixture.session.clone()), false)
        .is_err());
    assert!(fixture.session.rpc.executing() && !fixture.session.rpc.is_closed());
    let next = open(false).unwrap();
    assert!(Arc::ptr_eq(
        &client.cached_session(&key).unwrap().unwrap(),
        &next
    ));
    let command = fixture.owner.command("manager");
    let fresh = client.launch_session(owner, None, command);
    let fresh = fresh.unwrap();
    // An answer that is not valid any more is asked for again, and not for ever.
    let asked = std::cell::Cell::new(0);
    let verified = client.verify_with(true, || {
        asked.set(asked.get() + 1);
        Ok(match asked.get() {
            1 => fixture.session.clone(),
            _ => fresh.clone(),
        })
    });
    assert!(verified.unwrap().release.is_some() && asked.get() == 2);
    asked.set(0);
    let verified = client.verify_with(false, || {
        asked.set(asked.get() + 1);
        Ok(fixture.session.clone())
    });
    assert!(verified.is_err() && asked.get() == ATTEMPTS);
    // Only the owner of that change is concerned.
    let elsewhere = ManagerFixture::with_registration("manager", true);
    elsewhere
        .client
        .renewals
        .lock()
        .unwrap()
        .insert(None, Instant::now());
    let there = &elsewhere.session.key;
    assert!(elsewhere.client.cached_session(there).unwrap().is_some());
    client.cancel(&started.operation_id).unwrap();
    closes(&fixture.session);
}

/// A session as the client opens it, so that its events are received.
fn opened(fixture: &ManagerFixture, mode: &str) -> Arc<Session> {
    let command = fixture.owner.command(mode);
    let key = &fixture.session.key;
    let session = fixture.client.launch_session(key, None, command).unwrap();
    session.refreshing.store(true, Ordering::Release);
    session
}

/// The project `shop` of the yard `default`.
fn chosen_shop() -> Chosen {
    Chosen {
        yard: YardKey::Name("default".into()),
        project: crate::local_fleet::LocalProject {
            id: "p-1".into(),
            name: "shop".into(),
            mode: Some(ProjectMode::Copied),
        },
    }
}
/// The list of a host whose project `shop` has this ID.
fn has(id: &str, mode: &str) -> Value {
    json!({"projects": [{"projectId": id, "name": "shop", "mode": mode, "target": "default"}]})
}

#[test]
fn a_removal_is_planned_and_executed_only_for_the_project_that_was_chosen() {
    let fixture = ManagerFixture::new("manager");
    without_reopening(&fixture);
    let (client, owner) = (&fixture.client, &fixture.owner);
    let session = opened(&fixture, "manager-scripted");
    let key = session.key.clone();
    client.sessions.lock().unwrap().insert(key, session.clone());
    let chosen = chosen_shop();
    let with = |mut line: Value, member: &str, value: Value| {
        line[member] = value;
        line
    };
    let (one, two) = (|| has("p-1", "sync"), || has("p-2", "sync"));
    let folder = |line, id: &str| with(line, "folder", json!(format!("/projects/{id}/src")));
    let event = |line| with(line, "event", json!(true));
    let plan = |chosen: &Chosen| {
        let asked = ("remove".into(), vec!["shop".into()], Some(chosen.clone()));
        client.plan_until(None, Some("default".into()), asked, &PlanCancel::default())
    };
    let stats = |member: &str| {
        let answer = session
            .rpc
            .call("synthetic.stats", "", json!({}), QUERY_TIMEOUT);
        answer.unwrap()[member].as_u64().unwrap()
    };
    // The list before the plan, the plan and the list after it.
    for (case, lines) in [
        ("replaced before it", vec![two()]),
        ("other files", vec![has("p-1", "bind")]),
        (
            "two of the name",
            vec![with(
                one(),
                "projects",
                json!([
                    one()["projects"][0], {"projectId": "p-2", "name": "Shop", "mode": "sync", "target": "default"}
                ]),
            )],
        ),
        (
            "replaced after it",
            vec![one(), folder(one(), "p-1"), two()],
        ),
        // It was there before and after, and the plan is for the other one.
        (
            "replaced for the plan",
            vec![one(), folder(one(), "p-2"), one()],
        ),
        (
            "a change at the first list",
            vec![event(one()), one(), one()],
        ),
        ("a change at the plan", vec![one(), event(one()), one()]),
        (
            "a change at the second list",
            vec![one(), one(), event(one())],
        ),
    ] {
        let kept = lines.len() == 1;
        owner.script(&lines);
        let discards = stats("discards");
        assert_eq!(plan(&chosen).err().unwrap().code, NOT_CHOSEN, "{case}");
        assert_eq!(stats("retained"), 0, "{case}");
        assert_eq!(stats("discards") == discards, kept, "{case}");
    }
    owner.script(&[one()]);
    let mut elsewhere = chosen.clone();
    elsewhere.yard = YardKey::Id("yard-2".into());
    assert_eq!(plan(&elsewhere).err().unwrap().code, NOT_CHOSEN);

    let reviewed = |id: &str| {
        owner.script(&[one(), folder(one(), id), one()]);
        plan(&chosen).unwrap()
    };
    // The same look once more before anything is carried out.
    for lines in [vec![two()], vec![event(one()); ATTEMPTS]] {
        let plan = reviewed("p-1");
        owner.script(&lines);
        let refused = client.execute(&plan.plan_id, &plan.digest, true).err();
        assert_eq!(refused.unwrap().code, NOT_CHOSEN);
        assert_eq!((stats("executes"), stats("retained")), (0, 0));
        assert!(client.execute(&plan.plan_id, &plan.digest, true).is_err());
    }
    let plan = reviewed("p-1");
    owner.script(&[event(one()), one()]);
    client.execute(&plan.plan_id, &plan.digest, true).unwrap();
    assert_eq!(stats("executes"), 1);
}

#[test]
fn a_change_of_the_owner_makes_a_read_after_an_operation_void() {
    let fixture = ManagerFixture::new("manager");
    without_reopening(&fixture);
    let (client, owner) = (&fixture.client, &fixture.owner);
    let session = opened(&fixture, "manager-scripted");
    let other = opened(&fixture, "manager-events");
    let changes = || {
        let burst = |rpc: &RpcClient| rpc.call("synthetic.burst", "", json!({}), QUERY_TIMEOUT);
        burst(&other.rpc).unwrap();
    };
    // Nor does the list count that the session opened with.
    let projects =
        json!([{"projectId": "new", "name": "new", "mode": "sync", "target": "default"}]);
    changes();
    owner.script(&[json!({"projects": projects})]);
    let read = client.snapshot(&session).unwrap();
    assert_eq!(read.owner.yards[0].projects[0].id, "new");

    let asked = AtomicU64::new(0);
    let verify = || {
        asked.store(0, Ordering::Release);
        client.verify_with(false, || {
            asked.fetch_add(1, Ordering::AcqRel);
            Ok(session.clone())
        })
    };
    let event = || json!({"event": true});
    for (lines, tries, valid) in [
        (vec![json!({})], 1, true),
        (vec![event(), json!({})], 2, true),
        (vec![event(); ATTEMPTS], ATTEMPTS, false),
    ] {
        owner.script(&lines);
        assert_eq!(verify().is_ok(), valid);
        assert_eq!(asked.load(Ordering::Acquire), tries as u64);
    }
    // Another session of the same host reports the change.
    owner.script(&[json!({"held": true}), json!({})]);
    thread::scope(|scope| {
        let read = scope.spawn(verify);
        while !owner.holds() {
            thread::sleep(Duration::from_millis(2));
        }
        changes();
        owner.release();
        assert!(read.join().unwrap().is_ok());
    });
    assert_eq!(asked.load(Ordering::Acquire), 2);
}

#[test]
fn a_read_goes_on_in_the_session_that_replaces_its_own() {
    for replaced in [true, false] {
        let fixture = ManagerFixture::new("manager");
        without_reopening(&fixture);
        let old = &fixture.session;
        old.initial_snapshot.lock().unwrap().take();
        old.retired.store(replaced, Ordering::Release);
        old.rpc.retire();
        let next = named_session(&fixture, "manager", YardKey::Name("work".into()));
        let read = fixture.client.read_through(old, || {
            assert!(replaced, "a lost connection is an error");
            Ok(next)
        });
        assert_eq!(read.is_ok(), replaced);
    }
}

#[test]
fn an_outdated_session_ends_after_an_answer_that_nobody_waits_for() {
    let fixture = ManagerFixture::new("manager-cancel");
    without_reopening(&fixture);
    let rpc = &fixture.session.rpc;
    let call = rpc
        .begin("operation.execute", "operation-late", json!({}))
        .unwrap();
    fixture
        .client
        .renew(&fixture.session, Instant::now(), Duration::ZERO);
    thread::sleep(RENEW_RETRY * 3);
    assert!(rpc.executing() && !rpc.is_closed());
    // The waiter gives up; only then does the owner answer.
    let error = rpc.wait(call, Duration::ZERO).unwrap_err();
    assert_eq!(error.code, "rpc_timeout");
    closes(&fixture.session);
}

#[test]
fn a_session_that_closes_while_it_is_looked_up_stays_for_the_monitor() {
    let fixture = ManagerFixture::with_registration("manager", true);
    without_reopening(&fixture);
    let (client, key) = (&fixture.client, &fixture.session.key);
    // The lookup holds the sessions and waits for the store to validate its session.
    let store = client.store.lock().unwrap();
    thread::scope(|scope| {
        let lookup = scope.spawn(|| client.cached_session(key).map(|found| found.is_some()));
        let mut waiting = 0;
        let started = Instant::now();
        while waiting < 20 {
            assert!(started.elapsed() < Duration::from_secs(10));
            waiting = if client.sessions.try_lock().is_err() {
                waiting + 1
            } else {
                0
            };
            thread::sleep(Duration::from_millis(2));
        }
        fixture.session.rpc.retire();
        drop(store);
        assert!(lookup.join().unwrap().unwrap());
    });
    let sessions = client.sessions.lock().unwrap();
    assert!(Arc::ptr_eq(&sessions[key], &fixture.session));
    assert!(fixture.session.rpc.is_closed());
}

#[test]
fn a_closed_reporter_renews_only_the_sessions_older_than_its_answer() {
    let fixture = ManagerFixture::new("manager");
    let open = |yard: &str| {
        let session = fixture
            .client
            .launch_session(
                &SessionKey {
                    connection: None,
                    yard: None,
                },
                None,
                fixture.owner.command("manager"),
            )
            .unwrap();
        // Keeps the monitor from opening the local owner of this machine instead.
        session.refreshing.store(true, Ordering::Release);
        let key = SessionKey {
            connection: None,
            yard: Some(yard.into()),
        };
        let mut sessions = fixture.client.sessions.lock().unwrap();
        sessions.insert(key, session.clone());
        session
    };
    without_reopening(&fixture);
    let older = open("older");
    let answered = Instant::now();
    fixture.session.retired.store(true, Ordering::Release);
    fixture.session.rpc.close();
    let newer = open("newer");
    fixture
        .client
        .renew(&fixture.session, answered, Duration::ZERO);
    closes(&older);
    thread::sleep(RENEW_RETRY * 3);
    assert!(!newer.rpc.is_closed() && newer.renew_at.lock().unwrap().is_none());
}

#[test]
fn a_held_plan_ends_with_its_renewed_session_and_says_so() {
    let fixture = ManagerFixture::new("manager");
    without_reopening(&fixture);
    let plan = fixture.plan();
    assert!(!plan.session_ended());
    fixture
        .client
        .renew(&fixture.session, Instant::now(), Duration::ZERO);
    let event = loop {
        let event = fixture.events.recv_timeout(Duration::from_secs(5)).unwrap();
        if event.operation_id.as_deref() == Some(&plan.operation_id) {
            break event;
        }
    };
    assert_eq!(event.state, "plan_dropped");
    assert!(plan.session_ended());
    assert!(fixture.client.plans.lock().unwrap().is_empty());
}

#[test]
fn what_an_operation_still_needs_comes_with_its_result() {
    let fixture = ManagerFixture::new("manager-follow-ups");
    let plan = fixture.plan();
    assert_eq!(plan.recovery(), Some(&PlanRecovery::Irreversible));
    let started = Instant::now();
    fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap();
    let event = loop {
        let event = fixture.events.recv_timeout(Duration::from_secs(5)).unwrap();
        if event.state == "completed" {
            break event;
        }
    };
    // Which host answered and when: only a session that began later has the new state.
    let answer = event.answer.unwrap();
    let read = fixture.client.fleet(None).unwrap();
    assert_eq!(answer.host_id, read.owner.id);
    assert!(answer.at > started && read.session_began.unwrap() < started);
    assert_eq!(
        event.follow_ups,
        [
            FollowUp::NewLogin,
            FollowUp::Unknown {
                code: Some("later".into()),
                text: Some("run yard later".into())
            }
        ]
    );
}

#[test]
fn a_plan_that_failed_has_a_plain_sentence_and_the_owner_text_only_in_the_details() {
    let fixture = ManagerFixture::new("manager-name-in-use");
    let planned = fixture
        .client
        .plan(None, None, "clone".into(), vec!["https://a.b/c".into()]);
    let error = planned.err().unwrap();
    assert_eq!(error.code, "plan_failed");
    assert!(error.message.contains("a name is already used"));
    let said = "project name \"c\" conflicts\nchoose another";
    assert!(!error.summary().contains("conflicts"));
    assert_eq!(error.advanced(), [said]);
}

/// The last event of an operation whose owner answers it in this mode.
fn ended(mode: &str) -> VerandaEvent {
    let fixture = ManagerFixture::new(mode);
    let plan = fixture.plan();
    fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap();
    loop {
        let event = fixture.events.recv_timeout(Duration::from_secs(5)).unwrap();
        if event.operation_id.as_deref() == Some(&plan.operation_id)
            && matches!(event.state.as_str(), "completed" | "failed" | "unknown")
        {
            return event;
        }
    }
}

#[test]
fn a_result_that_is_not_accepted_asks_for_nothing() {
    let event = ended("manager-follow-ups-failed");
    assert_eq!(event.state, "unknown");
    assert_eq!(event.follow_ups, []);
}

#[test]
fn a_failed_operation_keeps_its_refusals_and_their_repair() {
    let event = ended("manager-refused-execution");
    assert_eq!(event.state, "failed");
    let error = event.error.unwrap();
    let refusal = &error.refusals.as_ref().unwrap().items[0];
    assert_eq!(refusal.code, "yard-ssh-active");
    assert!(refusal.repair.is_some());
    assert_eq!(event.message, Some(error.detail()));
}

#[test]
fn an_admitted_owner_can_plan_to_finish_an_update() {
    let owner = ManagerFixture::new("manager-revision-7-complete");
    let plan = owner.client.plan(None, None, "migrate".into(), vec![]);
    assert!(plan.is_ok(), "{:?}", plan.err());
}

#[test]
fn a_closed_yard_session_that_the_owner_session_replaces_is_forgotten() {
    let fixture = ManagerFixture::new("manager");
    let key = SessionKey {
        connection: None,
        yard: Some("default".into()),
    };
    let yard = fixture
        .client
        .launch_session(&key, None, fixture.owner.command("manager"))
        .unwrap();
    yard.retired.store(true, Ordering::Release);
    yard.rpc.close();
    fixture
        .client
        .sessions
        .lock()
        .unwrap()
        .insert(key.clone(), yard);
    let _ = fixture.client.wake.try_send(());
    let deadline = Instant::now() + Duration::from_millis(600);
    let mut reconnects = 0;
    while let Ok(event) = fixture
        .events
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
    {
        reconnects += usize::from(event.state == "reconnecting");
    }
    assert_eq!(reconnects, 1);
    let sessions = fixture.client.sessions.lock().unwrap();
    assert!(!sessions.contains_key(&key) && sessions.len() == 1);
}
#[test]
fn shutdown_closes_cached_children_and_rejects_new_native_work() {
    let fixture = ManagerFixture::new("manager");
    let _ = fixture.plan();
    fixture.client.shutdown();
    assert!(fixture.client.sessions.lock().unwrap().is_empty());
    assert!(fixture.client.plans.lock().unwrap().is_empty());
    assert!(fixture.session.rpc.is_closed());
    assert_eq!(
        fixture.client.fleet(None).err().unwrap().code,
        "native_unavailable"
    );
    assert_eq!(
        fixture
            .client
            .connect("invalid", true, "invalid")
            .err()
            .unwrap()
            .code,
        "native_unavailable"
    );
    assert!(!fixture.owner.store_root().exists());
}

fn execute_until_held(fixture: &ManagerFixture) -> String {
    let plan = fixture.plan();
    let started = fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap();
    // A later answer proves the owner already accepted the execute request.
    fixture.stats();
    started.operation_id
}
fn outcome(fixture: &ManagerFixture, id: &str) -> Option<String> {
    fixture
        .events
        .try_iter()
        .find(|event| event.operation_id.as_deref() == Some(id))
        .map(|event| event.state)
}

#[test]
fn shutdown_waits_for_a_running_operation_and_reports_its_outcome_first() {
    let fixture = ManagerFixture::new("manager-slow-unwind");
    let id = execute_until_held(&fixture);
    fixture.client.shutdown();
    assert_eq!(fixture.owner.unwound(), "cancel eof finished");
    assert_eq!(outcome(&fixture, &id).as_deref(), Some("cancelled"));
}

#[test]
fn removing_a_connection_returns_at_once_while_its_operation_unwinds() {
    let fixture = ManagerFixture::with_registration("manager-gated-slow-unwind", true);
    let plan = fixture
        .client
        .plan(
            fixture.session.key.connection.clone(),
            None,
            "config".into(),
            vec![],
        )
        .unwrap();
    let id = fixture
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap()
        .operation_id;
    fixture.stats();
    let removal = fixture
        .client
        .assess_removal(fixture.session.key.connection.as_deref().unwrap())
        .unwrap();
    fixture.client.remove(removal.id(), true).unwrap();
    // The owner unwinds until it is released, and the client knows.
    assert!(!fixture.owner.unwound().contains("finished"));
    assert!(fixture.client.executing());
    assert!(fixture.session.rpc.is_closed());
    assert!(fixture.client.connections().unwrap().is_empty());
    // Shutdown still waits for the operation that the removal left unwinding.
    fixture.owner.release();
    fixture.client.shutdown();
    assert!(!fixture.client.executing());
    assert_eq!(fixture.owner.unwound(), "cancel eof finished");
    assert_eq!(outcome(&fixture, &id).as_deref(), Some("cancelled"));
}

/// Waits until a second caller holds the opening besides the map and its opener.
fn wait_for_joined_opening(client: &Client, key: &SessionKey) {
    let end = Instant::now() + Duration::from_secs(30);
    while Arc::strong_count(&client.opening.lock().unwrap()[key]) < 3 {
        assert!(Instant::now() < end, "a second read did not wait");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_refresh_that_joined_a_failing_attempt_tries_once_itself() {
    let owner = OwnerFixture::new();
    let client = Client::new(owner.store_root(), Arc::new(|_| {}));
    let key = SessionKey {
        connection: None,
        yard: None,
    };
    let (opened, opening) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (monitor, user) = (client.clone(), client.clone());
    let (monitor_key, user_key) = (key.clone(), key.clone());
    let command = owner.command("manager");
    let monitor = thread::spawn(move || {
        monitor.session_with_open(monitor_key, false, |_| {
            opened.send(()).unwrap();
            released.recv().unwrap();
            Err(NativeError::new("ssh_authentication_failed", "Synthetic."))
        })
    });
    opening.recv().unwrap();
    let user = thread::spawn(move || {
        user.session_with_open(user_key, true, |key| {
            // The shared failure no longer stops the automatic reconnects.
            assert!(user.reconnect_at(&key.connection).is_some());
            user.launch_session(key, None, command)
        })
    });
    wait_for_joined_opening(&client, &key);
    release.send(()).unwrap();
    assert!(monitor.join().unwrap().is_err());
    assert!(user.join().unwrap().is_ok());
    assert!(client.backoff.lock().unwrap().is_empty());
    client.shutdown();
}

#[test]
fn a_read_during_another_opening_waits_and_shares_its_result() {
    let owner = OwnerFixture::new();
    let client = Client::new(owner.store_root(), Arc::new(|_| {}));
    let key = SessionKey {
        connection: None,
        yard: None,
    };
    let failure = NativeError::new("ssh_unreachable", "Synthetic.");
    for error in [Some(failure), None] {
        let (opened, opening) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let (first, other) = (client.clone(), client.clone());
        let (first_key, other_key) = (key.clone(), key.clone());
        let expected = error.clone();
        let command = owner.command("manager");
        let first = thread::spawn(move || {
            first.session_with_open(first_key, false, |key| {
                opened.send(()).unwrap();
                released.recv().unwrap();
                match error {
                    Some(error) => Err(error),
                    None => first.launch_session(key, None, command),
                }
            })
        });
        opening.recv().unwrap();
        let other = thread::spawn(move || {
            other.session_with_open(other_key, false, |_| panic!("the same scope opened twice"))
        });
        wait_for_joined_opening(&client, &key);
        release.send(()).unwrap();
        let (first, other) = (first.join().unwrap(), other.join().unwrap());
        match expected {
            Some(error) => {
                assert_eq!(first.err().unwrap(), error);
                assert_eq!(other.err().unwrap(), error);
            }
            None => assert!(Arc::ptr_eq(&first.unwrap(), &other.unwrap())),
        }
    }
    assert!(client.opening.lock().unwrap().is_empty());
    client.shutdown();
}

#[test]
fn reconnects_back_off_to_minutes_stop_for_the_user_and_restart_on_refresh() {
    let owner = OwnerFixture::new();
    let client = Client::new(owner.store_root(), Arc::new(|_| {}));
    let connection = Some("remote".to_string());
    let fail = |code: &str| client.opened(&connection, Some(&NativeError::new(code, "")));
    let wait = || {
        client
            .reconnect_at(&connection)
            .map(|next| (next - Instant::now()).as_secs_f64().ceil() as u64)
    };
    let expire = || {
        client
            .backoff
            .lock()
            .unwrap()
            .get_mut(&connection)
            .unwrap()
            .next = Some(Instant::now())
    };
    for expected in [2, 4, 8, 16, 32, 64, 128, 256, 300, 300] {
        fail("ssh_unreachable");
        assert_eq!(wait(), Some(expected));
        // Another scope failing in the same window is not another failure.
        fail("disconnected");
        assert_eq!(wait(), Some(expected));
        expire();
    }
    for code in ["ssh_authentication_failed", "ssh_host_key_changed"] {
        client.reset_reconnect(&connection);
        fail(code);
        assert_eq!(wait(), None, "{code}");
    }
    client.reset_reconnect(&connection);
    fail("ssh_unreachable");
    assert_eq!(wait(), Some(2));
    client.opened(&connection, None);
    assert!(client.backoff.lock().unwrap().is_empty());
    client.shutdown();
}

struct SmokeShutdown(Arc<Client>);
impl Drop for SmokeShutdown {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

#[test]
fn a_peek_reads_a_host_without_keeping_a_session() {
    let fixture = ManagerFixture::with_registration("manager", true);
    let connection = fixture.session.key.connection.clone();
    let cached = || fixture.client.sessions.lock().unwrap().len();
    let never = |_: &SessionKey| -> Result<Arc<Session>, NativeError> { panic!("opened") };
    let peek = |open| fixture.client.peek_with(connection.clone(), open, never);
    // The open session serves it.
    let read = peek(true).unwrap().unwrap();
    assert_eq!(read.connection_id, connection);
    assert!(fixture.client.has_session(&connection));

    fixture.client.sessions.lock().unwrap().clear();
    assert!(peek(false).unwrap().is_none(), "an event opens nothing");
    while fixture.events.try_recv().is_ok() {}
    let owner = OwnerFixture::new();
    let opens = |key: &SessionKey| {
        let store = fixture.client.store.lock().unwrap();
        let pin = store.registered_ssh_command(key.connection.as_deref().unwrap())?;
        drop(store);
        fixture
            .client
            .launch_session(key, Some(pin), owner.command("manager-events"))
    };
    let read = fixture
        .client
        .peek_with(connection.clone(), true, opens)
        .unwrap()
        .unwrap();
    assert_eq!(read.connection_id, connection);
    assert_eq!(cached(), 0);
    assert!(!fixture.client.has_session(&connection));
    #[cfg(unix)]
    owner.assert_child_reaped();
    let lost = fixture
        .events
        .try_iter()
        .any(|event| event.state == "disconnected");
    assert!(!lost, "its end is not a lost connection");

    // The connection is removed while it is read.
    let owner = OwnerFixture::new();
    let opens = |key: &SessionKey| {
        let id = key.connection.as_deref().unwrap();
        let pin = fixture
            .client
            .store
            .lock()
            .unwrap()
            .registered_ssh_command(id)?;
        let session =
            fixture
                .client
                .launch_session(key, Some(pin), owner.command("manager-events"))?;
        let review = fixture.client.assess_removal(id)?;
        fixture.client.remove(review.id(), true)?;
        Ok(session)
    };
    let refused = fixture.client.peek_with(connection.clone(), true, opens);
    assert!(refused.is_err());
    #[cfg(unix)]
    owner.assert_child_reaped();
    fixture.client.shutdown();
    assert!(peek(true).is_err());
}

#[test]
fn a_yard_that_takes_over_a_name_gets_neither_the_old_session_nor_the_old_editor_profile() {
    let id = |digit: &str| format!("{}-0000-4000-8000-000000000000", digit.repeat(8));
    let manager = ManagerFixture::new("manager-yard-id");
    let current = manager.owner.store_root().with_file_name("yard-id");
    manager.client.fleet(None).unwrap();
    assert_eq!(manager.client.sessions.lock().unwrap().len(), 1);

    let profiles = HashSet::from([
        editor_id(None, &YardKey::Name("default".into())),
        editor_id(None, &YardKey::Id(id("a"))),
        editor_id(None, &YardKey::Id(id("b"))),
        editor_id(None, &YardKey::Name(id("a"))),
    ]);
    assert_eq!(profiles.len(), 4);

    std::fs::write(&current, id("b")).unwrap();
    let plan = manager.plan();
    let snapshot = manager.client.fleet(None).unwrap();
    assert_eq!(snapshot.owner.yards[0].id, Some(id("b")));
    assert!(manager.client.sessions.lock().unwrap().is_empty());
    assert_eq!(
        manager
            .client
            .execute(&plan.plan_id, &plan.digest, true)
            .err()
            .unwrap()
            .code,
        "plan_stale"
    );
}

#[test]
fn only_a_remote_editor_launch_has_a_profile_and_it_belongs_to_the_session_yard() {
    let local = ManagerFixture::new("manager");
    assert_eq!(editor_profile(&local.session, "vscode").unwrap(), None);
    let remote = ManagerFixture::with_registration("manager", true);
    assert_eq!(editor_profile(&remote.session, "shell").unwrap(), None);
    let connection = remote.session.key.connection.as_deref();
    assert!(connection.is_some());
    assert_eq!(
        editor_profile(&remote.session, "vscode").unwrap(),
        Some(editor_id(connection, &YardKey::Name("default".into())))
    );
}

#[test]
fn a_renamed_yard_retires_its_cached_session_but_not_its_running_operation() {
    for shutdown in [false, true] {
        rename_during_an_operation(shutdown);
    }
}

fn rename_during_an_operation(shutdown: bool) {
    const ID: &str = "aaaaaaaa-0000-4000-8000-000000000000";
    let manager = ManagerFixture::new("manager-yard-id");
    let yard = manager.owner.store_root().with_file_name("yard-id");
    std::fs::write(&yard, format!("{ID} work")).unwrap();
    let session = named_session(&manager, "manager-cancel", YardKey::Id(ID.into()));
    let key = session.key.clone();
    let cached = &manager.client.sessions;
    let plan = manager
        .client
        .plan(
            None,
            key.yard.clone(),
            "config".into(),
            vec!["set".into(), "SSH_PORT".into(), "2223".into()],
        )
        .unwrap();
    let started = manager
        .client
        .execute(&plan.plan_id, &plan.digest, true)
        .unwrap();
    manager.client.refresh(None).unwrap();
    assert!(cached.lock().unwrap().contains_key(&key));

    std::fs::write(&yard, format!("{ID} lab")).unwrap();
    let snapshot = manager.client.refresh(None).unwrap();
    assert_eq!(snapshot.owner.yards[1].name, "lab");
    assert!(!cached.lock().unwrap().contains_key(&key));
    let session = {
        let retired = Arc::downgrade(&session);
        drop(session);
        retired
    };
    assert!(!session.upgrade().unwrap().rpc.is_closed());

    assert!(manager.client.executing());

    if shutdown {
        manager.client.shutdown();
    } else {
        manager.client.cancel(&started.operation_id).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    let event = loop {
        let event = manager
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if event.operation_id.as_deref() == Some(&started.operation_id) {
            break event;
        }
    };
    assert_eq!(event.state, "cancelled");
    assert_eq!(event.yard.as_deref(), Some("work"));
    assert!(!manager.client.executing());
}

#[test]
fn cancelled_connection_consumes_review_and_prevents_registration() {
    let owner = OwnerFixture::new();
    let client = Client::new(owner.store_root(), Arc::new(|_| {}));
    let mut store = client.store.lock().unwrap();
    let review = store
        .assess_test_key(
            "user@example.test",
            crate::ssh::HostKey {
                key: "ssh-ed25519 AAAA".into(),
                fingerprint: format!("SHA256:{}", "A".repeat(43)),
            },
            None,
        )
        .unwrap();
    drop(store);
    let attempt = ConnectionAttempt::default();
    attempt.cancel();
    assert_eq!(
        client
            .connect_attempt(&review.token, true, &review.fingerprint, &attempt)
            .unwrap_err()
            .code,
        "cancelled"
    );
    assert!(client.connections().unwrap().is_empty());
    assert!(client
        .store
        .lock()
        .unwrap()
        .consented_ssh_command(&review.token, true, &review.fingerprint)
        .is_err());
    assert!(!owner.store_root().exists());
    let pin = synthetic_trust(&mut client.store.lock().unwrap(), None);
    let attempt = ConnectionAttempt::default();
    attempt.cancel();
    assert_eq!(
        attempt
            .publish(|| client.commit_trust(|store| {
                let record = store.finalize_registration(pin, "example-owner")?;
                Ok((record.clone(), record.id))
            }))
            .unwrap_err()
            .code,
        "cancelled"
    );
    assert!(client.connections().unwrap().is_empty());
    assert!(!std::fs::read_dir(owner.store_root())
        .unwrap()
        .any(|entry| entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".known_hosts")));
}

#[test]
fn provisional_cancellation_reaps_negotiation_without_stopping_saved_sessions() {
    let fixture = ManagerFixture::new("manager");
    let attempt = Arc::new(ConnectionAttempt::default());
    let opening_attempt = attempt.clone();
    let command = fixture.owner.command("negotiation-blocked");
    let opening = thread::spawn(move || {
        RpcClient::open_tracked_attempt(
            command,
            product_version(),
            Arc::new(|_| {}),
            None,
            Some(&opening_attempt.processes),
            None,
        )
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while attempt.processes.tracked_count_for_test() == 0 {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    attempt.cancel();
    assert!(opening.join().unwrap().is_err());
    assert!(Instant::now() < deadline);
    assert!(!fixture.session.rpc.is_closed());
    assert_eq!(attempt.processes.tracked_count_for_test(), 0);
    assert!(fixture.client.fleet(None).is_ok());
}

#[test]
fn registration_winning_cancel_race_returns_its_committed_outcome_once() {
    let attempt = ConnectionAttempt::default();
    assert_eq!(attempt.publish(|| Ok(7)).unwrap(), 7);
    attempt.cancel();
    assert!(!attempt.is_cancelled());
    assert_eq!(attempt.publish(|| Ok(8)).unwrap_err().code, "cancelled");
}

#[test]
fn profile_intent_metadata_is_required_and_nullable_lists_are_real_owner_values() {
    let wire = fixture("profile-list");
    let decoded = decode::<ProfileList>(wire.clone()).unwrap();
    let selection = serde_json::to_value(&decoded.selection).unwrap();
    for field in ["requested", "effective", "present"] {
        assert_eq!(
            selection.get(field),
            wire["selection"].get(field),
            "lost {field}"
        );
    }
    for field in ["requested", "effective", "present", "provenance"] {
        let mut missing = wire.clone();
        missing["selection"].as_object_mut().unwrap().remove(field);
        assert!(decode::<ProfileList>(missing).is_err(), "missing {field}");
    }
    for field in ["requested", "effective", "reason", "sourceGroup"] {
        let mut missing = wire.clone();
        missing["profiles"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(
            decode::<ProfileList>(missing).is_err(),
            "missing row {field}"
        );
    }
    for value in [json!(null), json!([])] {
        let mut nullable = wire.clone();
        for field in ["requested", "effective", "provenance"] {
            nullable["selection"][field] = value.clone();
        }
        nullable["profiles"][0]["resources"] = value;
        decode::<ProfileList>(nullable)
            .unwrap()
            .validate("default")
            .unwrap();
    }
}

#[test]
fn profile_metadata_is_generic_bounded_and_value_keeps_owner_whitespace() {
    let mut wire = fixture("profile-list");
    wire["selection"]["value"] = json!("  owner  supplied\tvalue ");
    wire["profiles"][0]["reason"] = json!("future owner reason");
    wire["profiles"][0]["sourceGroup"] = json!("future owner source");
    let decoded = decode::<ProfileList>(wire.clone()).unwrap();
    decoded.validate("default").unwrap();
    assert_eq!(decoded.selection.value(), "  owner  supplied\tvalue ");
    assert_eq!(decoded.profiles[0].reason(), "future owner reason");
    assert_eq!(decoded.profiles[0].source_group(), "future owner source");
    for field in ["reason", "sourceGroup"] {
        let mut bad = wire.clone();
        bad["profiles"][0][field] = json!("x".repeat(8193));
        assert!(decode::<ProfileList>(bad)
            .unwrap()
            .validate("default")
            .is_err());
    }
    wire["selection"]["requested"] = json!(vec!["a"; 4097]);
    assert!(decode::<ProfileList>(wire)
        .unwrap()
        .validate("default")
        .is_err());
}

#[test]
fn profile_intent_duplicate_lists_obey_contract_item_and_owner_byte_bounds() {
    let mut wire = fixture("profile-list");
    let names = vec!["a"; MAX_ARRAY_ITEMS];
    wire["selection"]["value"] = json!(names.join(" "));
    wire["selection"]["requested"] = json!(names);
    wire["selection"]["effective"] = wire["selection"]["requested"].clone();
    decode::<ProfileList>(wire.clone())
        .unwrap()
        .validate("default")
        .unwrap();
    for names in [
        vec!["a"; MAX_ARRAY_ITEMS + 1],
        vec!["long-name"; MAX_ARRAY_ITEMS],
    ] {
        wire["selection"]["requested"] = json!(names);
        assert!(decode::<ProfileList>(wire.clone())
            .unwrap()
            .validate("default")
            .is_err());
    }
}

/// Uses the production callback, throttle, monitor, cache and authoritative query path.
fn event_manager() -> (
    OwnerFixture,
    Arc<Client>,
    Arc<Session>,
    mpsc::Receiver<VerandaEvent>,
) {
    let owner = OwnerFixture::new();
    let (sender, receiver) = mpsc::channel();
    let client = Client::new(
        owner.store_root(),
        Arc::new(move |event| {
            let _ = sender.send(event);
        }),
    );
    let session = client
        .session_with_open(
            SessionKey {
                connection: None,
                yard: None,
            },
            false,
            |key| client.launch_session(key, None, owner.command("manager-events")),
        )
        .unwrap();
    // The first read is answered from the snapshot the session opened with.
    client.fleet(None).unwrap();
    while receiver.try_recv().is_ok() {}
    (owner, client, session, receiver)
}
/// The states emitted up to the monitor's authoritative read.
fn states_until_snapshot(events: &mpsc::Receiver<VerandaEvent>) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(3);
    let mut states = vec![];
    loop {
        let event = events
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .unwrap();
        states.push(event.state);
        if event.snapshot.is_some() {
            return states;
        }
    }
}
fn synthetic(session: &Session, method: &str) {
    session
        .rpc
        .call(method, "", json!({}), QUERY_TIMEOUT)
        .unwrap();
}

#[test]
fn a_burst_of_owner_events_gives_one_notice_and_one_monitor_read() {
    let (_owner, client, session, events) = event_manager();
    let _shutdown = SmokeShutdown(client.clone());
    synthetic(&session, "synthetic.burst");
    assert_eq!(
        states_until_snapshot(&events),
        ["running", "connected"],
        "three events inside one 100 ms throttle interval"
    );
}

/// What Incus reports of one command in a yard, as recorded with Subyard 0.42.1 and Incus 6.0.7.
fn command_in_a_yard() -> Vec<Value> {
    let operation = || {
        json!(["incus.operation", {
            "operationId": "f49fd976-0f48-4d5f-af4e-3532361e3cef", "sequence": 1, "revision": 1,
            "kind": "operation", "at": "2026-01-01T00:00:00.692186981Z",
            "data": {"id": "f49fd976-0f48-4d5f-af4e-3532361e3cef", "location": "none"}
        }])
    };
    vec![
        operation(),
        operation(),
        lifecycle("instance-exec"),
        operation(),
        operation(),
    ]
}
fn lifecycle(action: &str) -> Value {
    json!(["incus.lifecycle", {
        "operationId": "", "sequence": 1, "revision": 1, "kind": "lifecycle",
        "at": "2026-01-01T00:00:00.7690189Z",
        "data": {"action": action, "project": "subyard", "source": "/1.0/instances/yard?project=subyard",
            "requestor": {"address": "@", "protocol": "unix", "username": "tester"}}
    }])
}

#[test]
fn only_a_change_of_a_yard_is_read_again_and_no_command_that_a_read_runs_in_it() {
    let (_owner, client, session, events) = event_manager();
    let _shutdown = SmokeShutdown(client.clone());
    let send = |sent: Vec<Value>| {
        let sent = json!({ "events": sent });
        let rpc = &session.rpc;
        rpc.call("synthetic.events", "", sent, QUERY_TIMEOUT)
            .unwrap();
    };
    let quiet = || {
        assert!(!session.dirty.load(Ordering::Acquire));
        let told = events.recv_timeout(Duration::from_millis(200));
        assert_eq!(told.map(|event| event.state).ok(), None);
    };
    // A page of a running yard asks for its state and its environments: five commands.
    send((0..5).flat_map(|_| command_in_a_yard()).collect());
    for action in ["instance-file-retrieved", "instance-log-retrieved"] {
        send(vec![lifecycle(action)]);
    }
    send(vec![json!(["incus.logging", {}])]);
    quiet();
    // All that Incus 6.0.7 reported when a yard was changed from outside, and what is not known.
    let mut without = lifecycle("");
    without[1]["data"] = json!({});
    let mut unnamed = lifecycle("");
    unnamed[1].as_object_mut().unwrap().remove("data");
    let changes = [
        "instance-started",
        "instance-stopped",
        "instance-updated",
        "instance-created",
        "instance-renamed",
        "instance-deleted",
        "profile-created",
        "a-later-action",
    ];
    let changes = changes.into_iter().map(lifecycle);
    for change in changes.chain([without, unnamed, json!(["incus.network-acl", {}])]) {
        // One notice for each 100 ms.
        thread::sleep(Duration::from_millis(110));
        send(vec![change.clone()]);
        assert_eq!(
            states_until_snapshot(&events),
            ["running", "connected"],
            "{change}"
        );
    }
}

#[test]
fn an_event_during_a_read_leads_to_another_read_and_a_gap_also_refuses_the_first() {
    for gap in [false, true] {
        let (_owner, client, session, events) = event_manager();
        let _shutdown = SmokeShutdown(client.clone());
        synthetic(
            &session,
            if gap {
                "synthetic.arm-gap"
            } else {
                "synthetic.arm-late"
            },
        );
        let result = client.fleet(None);
        if gap {
            assert_eq!(result.err().unwrap().code, "plan_stale");
        } else {
            result.unwrap();
        }
        states_until_snapshot(&events);
        client.fleet(None).unwrap();
    }
}

#[test]
fn a_gapped_operation_event_retires_held_plans_and_leads_to_a_monitor_read() {
    let (_owner, client, session, events) = event_manager();
    let _shutdown = SmokeShutdown(client.clone());
    // Hold the monitor to see the dirty and epoch effects before it reads.
    session.refreshing.store(true, Ordering::Release);
    let epoch = session.epoch.load(Ordering::Acquire);
    synthetic(&session, "synthetic.gapped-mixed");
    assert_eq!(session.epoch.load(Ordering::Acquire), epoch + 1);
    assert!(session.dirty.load(Ordering::Acquire));
    client.fleet(None).unwrap();
    session.refreshing.store(false, Ordering::Release);
    let _ = client.wake.try_send(());
    states_until_snapshot(&events);
}

fn failure<T>(part: &Part<T>) -> Option<&NativeError> {
    match part {
        Part::Failed(error) => Some(error),
        _ => None,
    }
}
/// The parts of a yard page and of a host page in reading order: empty if read, or the text shown,
/// with the code of an error.
fn page_parts(client: &Arc<Client>) -> [(&'static str, String); 15] {
    fn shown<T>(part: &Part<T>) -> String {
        failure(part)
            .map_or_else(|| part.value().err(), |error| Some(error.summary()))
            .unwrap_or_default()
    }
    let yard = client.yard(None, "default".into()).unwrap();
    let apps = client.apps(None, "default".into()).unwrap();
    let default = YardKey::Name("default".into());
    assert_eq!((&apps.connection, &apps.yard), (&None, &Some(default)));
    let host = client.host(None).unwrap();
    let yard_slow = client.slow_parts(None, Some("default".into())).unwrap();
    let host_slow = client.slow_parts(None, None).unwrap();
    [
        ("yard profiles", shown(&yard.profiles)),
        ("yard settings", shown(&yard.settings)),
        ("yard status", shown(&yard.diagnostics)),
        ("yard problems", shown(&yard_slow.readiness.unwrap())),
        ("yard network", shown(&yard_slow.network)),
        ("yard apps", shown(&apps.resources)),
        ("yard tools", shown(&apps.tools)),
        ("yard access", shown(&apps.access)),
        ("host settings", shown(&host.settings)),
        ("host sync", shown(&host.sync)),
        ("host presets", shown(&host.profiles)),
        ("host network", shown(&host_slow.network)),
        ("host servers", shown(&host_slow.known_hosts.unwrap())),
        ("host history", shown(&host_slow.history.unwrap())),
        ("host release", shown(&host_slow.release.unwrap())),
    ]
}

#[test]
fn a_missing_capability_explains_the_gap_and_leaves_the_other_parts() {
    for (revision, text) in [
        (CONTRACT_REVISION, "This server does not offer this."),
        (
            CONTRACT_REVISION + 1,
            "This server has a newer Subyard that works differently. Update Veranda.",
        ),
    ] {
        for (capability, affected) in [
            ("profile-list-v1", &["yard profiles", "host presets"][..]),
            ("settings-list-v1", &["yard settings", "host settings"]),
            ("yard-status", &["yard status"]),
            ("host-sync-status-v1", &["host sync"]),
            ("yard-readiness-detail-v1", &["yard problems"]),
            ("resource-list-v1", &["yard apps"]),
            ("yard-access-v1", &["yard access"]),
            ("network-status-v1", &["yard network", "host network"]),
            ("host-list-v1", &["host servers"]),
            ("host-sync-history-v1", &["host history"]),
            ("release-readiness-v1", &["host release"]),
            ("complete", &[]),
        ] {
            let manager = ManagerFixture::new(&format!("manager-revision-{revision}-{capability}"));
            for (part, shown) in page_parts(&manager.client) {
                let expected = if affected.contains(&part) { text } else { "" };
                assert_eq!(shown, expected, "{revision} {capability} {part}");
            }
            manager.plan();
        }
    }
}

/// Reads whose answer names the yard or host that it is about.
const NAMED: [&str; 8] = [
    "profile.list",
    "settings.list",
    "yard.status",
    "host.sync.status",
    "host.list",
    "resource.list",
    "integration.status",
    "access.list",
];

#[test]
fn a_failed_read_stays_in_its_part_unless_the_session_ended() {
    for (method, affected) in [
        ("profile.list", &["yard profiles", "host presets"][..]),
        ("settings.list", &["yard settings", "host settings"]),
        ("yard.status", &["yard status"]),
        ("host.sync.status", &["host sync"]),
        ("yard.readiness", &["yard problems"]),
        ("resource.list", &["yard apps"]),
        ("integration.status", &["yard tools"]),
        ("access.list", &["yard access"]),
        ("network.status", &["yard network", "host network"]),
        ("host.list", &["host servers"]),
        ("host.sync.history", &["host history"]),
        ("release.readiness", &["host release"]),
    ] {
        let manager = ManagerFixture::new(&format!("manager-fails-{method}"));
        for (part, shown) in page_parts(&manager.client) {
            assert_eq!(!shown.is_empty(), affected.contains(&part), "{part}");
        }
        for (cause, code) in [
            ("exits", "disconnected"),
            // An answer for another yard or host is no answer for this page, readable or not.
            ("foreign", "invalid_response"),
            ("unreadable-foreign", "invalid_response"),
        ] {
            if cause != "exits" && !NAMED.contains(&method) {
                continue; // Its answer names no yard and no host.
            }
            let manager = ManagerFixture::new(&format!("manager-{cause}-{method}"));
            without_reopening(&manager);
            let yard = || Some("default".to_owned());
            let error = match method {
                "host.sync.status" => manager.client.host(None).err(),
                "host.list" | "host.sync.history" | "release.readiness" => {
                    manager.client.slow_parts(None, None).err()
                }
                "yard.readiness" | "network.status" => {
                    manager.client.slow_parts(None, yard()).err()
                }
                "resource.list" | "integration.status" | "access.list" => {
                    manager.client.apps(None, "default".into()).err()
                }
                _ => manager.client.yard(None, "default".into()).err(),
            };
            assert_eq!(error.unwrap().code, code, "{cause} {method}");
        }
    }
}

#[test]
fn what_takes_the_owner_long_is_asked_for_once_more() {
    for (late, failed) in [(1, false), (2, true)] {
        for (method, affected) in [
            ("profile.list", "yard profiles"),
            ("release.readiness", "host release"),
        ] {
            let manager = ManagerFixture::new(&format!("manager-late-{late}-{method}"));
            let shown = if affected == "yard profiles" {
                let yard = manager.client.yard(None, "default".into()).unwrap();
                failure(&yard.profiles).cloned()
            } else {
                let host = manager.client.slow_parts(None, None).unwrap();
                failure(&host.release.unwrap()).cloned()
            };
            assert_eq!(shown.is_some(), failed, "{late} {method}");
            if let Some(error) = shown {
                assert_eq!(error.code, "rpc_timeout");
                assert!(error.plain().contains("Refresh to read this again."));
            }
        }
    }
}

#[test]
fn only_an_explicit_look_asks_the_git_server_and_only_for_what_it_has() {
    let manager = ManagerFixture::new("manager-history");
    let parts = manager.client.slow_parts(None, None).unwrap();
    let look = manager.client.look_at_repository(None).unwrap();
    for (history, fetch, asked) in [
        (parts.history.unwrap(), "Failed(Network)", "False"),
        (look, "Fresh", "True"),
    ] {
        let history = history.value().unwrap();
        assert_eq!(format!("{:?}", history.fetch), fetch);
        assert_eq!(history.incoming[0].subject, format!("incoming {asked}"));
        assert_eq!(history.outgoing[0].subject, format!("outgoing {asked}"));
        assert_eq!(history.saved[0].subject, "history False");
    }
}

#[test]
fn an_inventory_that_fails_names_the_yards_whose_settings_do_not_load() {
    for (mode, expected) in [
        ("manager-unloaded", &["lab", "research", "work"][..]),
        ("manager-unloaded-silent", &[]),
    ] {
        let error = ManagerFixture::new(mode).client.fleet(None).unwrap_err();
        assert_eq!(error.code, "owner_inventory_failed");
        let yards: Vec<_> = error.yards().iter().map(|yard| &*yard.yard).collect();
        assert_eq!(yards, expected);
    }
}

#[test]
fn only_an_answer_in_another_form_of_a_newer_owner_asks_to_update_veranda() {
    let new = "This server has a newer Subyard that works differently. Update Veranda.";
    for (method, affected) in [
        ("profile.list", &["yard profiles", "host presets"][..]),
        ("settings.list", &["yard settings", "host settings"]),
        ("yard.status", &["yard status"]),
        ("host.sync.status", &["host sync"]),
        ("yard.readiness", &["yard problems"]),
        ("resource.list", &["yard apps"]),
        ("integration.status", &["yard tools"]),
        ("access.list", &["yard access"]),
        ("network.status", &["yard network", "host network"]),
        ("host.list", &["host servers"]),
        ("host.sync.history", &["host history"]),
        ("release.readiness", &["host release"]),
    ] {
        for (answer, unreadable) in [("schema", true), ("shape", true), ("value", false)] {
            if answer == "schema"
                && ["yard.status", "release.readiness", "integration.status"].contains(&method)
            {
                continue; // It has no schema version.
            }
            for newer in [true, false] {
                let revision = CONTRACT_REVISION + u32::from(newer);
                let manager =
                    ManagerFixture::new(&format!("manager-answers-{revision}-{answer}-{method}"));
                for (part, shown) in page_parts(&manager.client) {
                    let case = format!("{revision} {answer} {method} {part}");
                    if !affected.contains(&part) {
                        assert_eq!(shown, "", "{case}");
                    } else if unreadable && newer {
                        assert_eq!(shown, new, "{case}");
                    } else {
                        assert!(shown.starts_with("invalid_response: "), "{case}: {shown}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_plan_or_session_that_the_owner_does_not_offer_is_never_requested() {
    let config = |arguments: &[&str]| {
        let arguments = arguments.iter().map(|value| (*value).into()).collect();
        ("config", None, arguments)
    };
    let create = || {
        let arguments: Vec<String> = vec!["--profile".into(), "sample".into()];
        ("init", Some("new".to_owned()), arguments)
    };
    let set = || config(&["set", "SSH_PORT", "2223"]);
    let pull = || config(&["sync", "pull"]);
    let receive_and_save = || {
        config(&[
            "set", "SSH_PORT", "2223", "--scope", "shared", "--git", "--pull",
        ])
    };
    let take_shared = || config(&["sync", "pull", "--set-aside"]);
    let keys = || ("keys", None, vec!["sync".into(), "--all".into()]);
    // A profile can have the name of a command.
    let provision = || ("provision", None, vec!["sync".into()]);
    for (capability, refused, accepted) in [
        ("operation-steps-v1", vec![set(), pull(), create()], vec![]),
        ("yard-bootstrap-v1", vec![create()], vec![set(), pull()]),
        (
            "config-set-pull-v1",
            vec![receive_and_save()],
            vec![take_shared()],
        ),
        (
            "yard-readiness-detail-v1",
            vec![take_shared()],
            vec![receive_and_save()],
        ),
        (
            "host-sync-status-v1",
            vec![pull(), keys()],
            vec![set(), create(), provision()],
        ),
    ] {
        let manager = ManagerFixture::new(&format!(
            "manager-revision-{CONTRACT_REVISION}-{capability}"
        ));
        for (plans, offered) in [(refused, false), (accepted, true)] {
            for (command, yard, arguments) in plans {
                let plan = manager.client.plan(None, yard, command.into(), arguments);
                match plan {
                    Ok(_) => assert!(offered, "{capability} {command}"),
                    Err(error) => {
                        assert!(!offered, "{capability} {command}: {error:?}");
                        assert_eq!(error.code, "capability_missing");
                        assert!(error.message.contains("This server does not offer this."));
                    }
                }
            }
        }
        let held = manager.client.plans.lock().unwrap().len();
        assert_eq!(manager.stats()["retained"], held);
    }
    let manager = ManagerFixture::new("manager-revision-7-session-prepare-v1");
    let launch = manager.client.launch(None, None, None, "shell".into());
    assert_eq!(launch.err().unwrap().code, "capability_missing");
}

#[test]
fn shared_host_says_when_settings_history_and_applied_settings_are_unavailable() {
    use crate::shared::state::{AppliedRead, Link, Server};

    let manager = ManagerFixture::new("manager-shared-without-history-or-applied");
    let read = manager
        .client
        .shared_host(
            None,
            AlsoAsk {
                server: true,
                applied: true,
                unsent: false,
            },
        )
        .unwrap();
    assert!(matches!(read.link, Ok(Link::Connected(_))));
    let unavailable = "This server does not offer this.";
    assert!(matches!(read.server, Server::Unavailable(why) if why == unavailable));
    assert!(matches!(read.applied, AppliedRead::Unavailable(why) if why == unavailable));
}

/// A session of its own for a named yard, which nothing tells about changes.
fn named_session(manager: &ManagerFixture, mode: &str, yard_key: YardKey) -> Arc<Session> {
    let rpc = RpcClient::open_tracked(
        manager.owner.command(mode),
        product_version(),
        Arc::new(|_| {}),
        Some(&manager.client.processes),
    )
    .unwrap();
    let key = SessionKey {
        connection: None,
        yard: Some("work".into()),
    };
    let session = Arc::new(Session {
        rpc,
        _pin: None,
        key: key.clone(),
        host_id: "example-owner".into(),
        current_yard: "work".into(),
        yard_key: Some(yard_key),
        initial_snapshot: Mutex::new(None),
        dirty: Arc::new(AtomicBool::new(false)),
        epoch: Arc::new(AtomicU64::new(0)),
        retired: Arc::new(AtomicBool::new(false)),
        last_used: Mutex::new(Instant::now()),
        renew_at: Mutex::new(None),
        opened: Instant::now(),
        refreshing: AtomicBool::new(false),
    });
    let mut sessions = manager.client.sessions.lock().unwrap();
    sessions.insert(key, session.clone());
    session
}
fn start(manager: &ManagerFixture, yard: Option<String>) -> String {
    let plan = manager.client.plan(None, yard, "start".into(), vec![]);
    let plan = plan.unwrap();
    let started = manager.client.execute(&plan.plan_id, &plan.digest, true);
    started.unwrap().operation_id
}

#[test]
fn a_finished_operation_invalidates_its_owner_after_its_yard_session_left_the_cache() {
    let manager = ManagerFixture::new("manager");
    let mut kept = manager.client.fleet(None).unwrap();
    kept.observed_at = "before the operation".into();
    keep_initial(&manager.session, &kept);
    let named = YardKey::Name("work".into());
    let key = named_session(&manager, "manager-cancel", named).key.clone();
    let operation = start(&manager, key.yard.clone());
    manager.client.retain_read_scope(None, None).unwrap();
    manager.client.cancel(&operation).unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    let mut finished = false;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let event = manager.events.recv_timeout(left).unwrap();
        if event.operation_id.as_ref() == Some(&operation) {
            finished = event.state == "cancelled";
        } else if finished && event.operation_id.is_none() {
            assert_eq!(event.connection_id, None);
            break;
        }
    }
    while manager.client.sessions.lock().unwrap().contains_key(&key) {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(1));
    }
    // Not the inventory that another session of the owner read before.
    let read = manager.client.fleet(None).unwrap();
    assert_ne!(read.observed_at, kept.observed_at);
}

#[test]
fn an_owner_without_cancellation_gets_no_cancel_frame() {
    for (missing, offered) in [("complete", true), ("cancellation", false)] {
        let mode = format!("manager-revision-{CONTRACT_REVISION}-{missing}-slow-unwind");
        let manager = ManagerFixture::new(&mode);
        assert_eq!(manager.plan().cancellation().is_none(), offered);
        let operation = start(&manager, None);
        match manager.client.cancel(&operation) {
            Ok(()) => assert!(offered),
            Err(error) => {
                assert!(!offered);
                assert_eq!(error.code, "capability_missing");
                assert!(error.message.contains("This server does not offer this."));
            }
        }
        // Neither does a session that ends: the end of input cancels its operation.
        manager.client.shutdown();
        let unwound = manager.owner.store_root().with_file_name("unwound");
        let unwound = std::fs::read_to_string(unwound).unwrap();
        assert_eq!(unwound.contains("cancel"), offered, "{unwound}");
        assert!(unwound.contains("eof"));
    }
}

#[test]
fn the_judgement_of_a_plan_is_kept_and_its_words_are_bounded_like_those_of_a_step() {
    let exact = |assessment: Value, request: Value| {
        let mut exact = fixture("operation-exact");
        exact["plan"]["assessment"] = assessment;
        exact["plan"]["confirmationRequest"] = request;
        let exact = decode::<ExactPlan>(exact).unwrap();
        let valid = exact.validate("selection-1", "config").is_ok();
        (valid, exact.plan)
    };
    let assessment = json!({"action": "stop", "effect": "mutation", "changed": false,
        "recovery": "reversible", "impacts": ["yard-runtime"], "consequences": ["Work ends."]});
    let request = json!({"summary": "Stop it", "consequences": ["Sessions end."], "default": "no"});
    let (valid, plan) = exact(assessment.clone(), request.clone());
    assert!(valid);
    let kept = plan.assessment().unwrap();
    assert!(!kept.changed && kept.consequences.unwrap() == ["Work ends."]);
    assert_eq!(plan.confirmation_request.unwrap().default, "no");

    for (field, value) in [
        ("effect", json!("a\u{1b}b")),
        ("effect", json!(" ")),
        ("recovery", json!("later\n")),
        ("impacts", json!(["x".repeat(8193)])),
        ("consequences", json!(["a\u{7}"])),
    ] {
        let mut wrong = assessment.clone();
        wrong[field] = value;
        assert!(!exact(wrong, request.clone()).0, "{field}");
    }
    let wrong = json!({"summary": "a\u{0}", "default": "no"});
    assert!(!exact(assessment, wrong).0);
    // A form that is not known says nothing.
    let (valid, plan) = exact(json!({"effect": "mutation"}), json!("later"));
    assert!(valid && plan.assessment().is_none() && plan.confirmation_request.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn only_a_session_of_this_computer_names_the_helper() {
    let owner = OwnerFixture::new();
    let client = Client::new(owner.store_root(), Arc::new(|_| {}));
    client.ask_passwords(Ok("/invented/helper".into()), Arc::new(|_| {}));
    let named = |connection: Option<&str>| {
        let key = SessionKey {
            connection: connection.map(Into::into),
            yard: None,
        };
        let mut command = Command::new("yard");
        let ticket = client.name_helper(&key, &mut command);
        assert_eq!(ticket.is_some(), connection.is_none());
        command
            .get_envs()
            .filter(|(_, value)| value.is_some())
            .count()
    };
    assert_eq!(named(None), 3);
    assert_eq!(named(Some("server")), 0);
    client.shutdown();
}

fn protected_request(fixture: &ManagerFixture, kind: protected::Kind) -> protected::Request {
    protected::Request {
        kind,
        connection: fixture.session.key.connection.clone(),
        yard: None,
        command: "keys".into(),
        arguments: vec!["add".into(), "invented".into()],
        chosen: None,
    }
}

#[test]
fn a_protected_stream_starts_only_for_an_owner_that_offers_it() {
    use protected::Kind;
    let fixture = ManagerFixture::new(&format!("manager-revision-{CONTRACT_REVISION}-complete"));
    for (kind, name) in [
        (Kind::Credential, "New credentials"),
        (Kind::ProfileSetup, "Profile connection"),
        (Kind::PairingLink, "Pairing links"),
        (Kind::RootPassword, "Administrator password"),
    ] {
        let refused = fixture
            .client
            .plan_protected(protected_request(&fixture, kind), &Default::default())
            .err()
            .unwrap();
        assert_eq!(refused.code, "capability_missing");
        assert_eq!(
            refused.message,
            format!("{name}: This server does not offer this.")
        );
    }
    assert_eq!(fixture.client.processes.tracked_count_for_test(), 1);
}

#[test]
fn a_protected_plan_is_bound_to_the_registration_that_was_reviewed() {
    use protected::{Kind, Outcome, Secret};
    for change in [None, Some("unrelated"), Some("repair"), Some("remove")] {
        let fixture = ManagerFixture::with_registration("manager", true);
        let owner = StreamOwner::new(Kind::Credential, &["ready", "take", "ok"]);
        let plan = fixture
            .client
            .plan_on_stream(
                fixture.session.clone(),
                owner.command(),
                protected_request(&fixture, Kind::Credential),
                None,
                &Default::default(),
            )
            .unwrap();
        fixture.session.dirty.store(false, Ordering::Release);
        if let Some(change) = change {
            external_trust_change(&fixture, change);
        }
        let (mut outcome, mut event) = (None, None);
        plan.confirm(Some(Secret::new(b"INVENTED-value".to_vec())), |end| {
            outcome = Some(end.outcome);
            event = end.event;
        });
        let outcome = outcome.unwrap();
        owner.assert_ends();
        assert_eq!(
            event.is_some_and(|event| event.answer.is_some()),
            matches!(outcome, Outcome::Done(_)),
            "only an owner that ran it has answered"
        );
        if matches!(change, None | Some("unrelated")) {
            assert!(matches!(outcome, Outcome::Done(None)), "{change:?}");
            assert_eq!(owner.file("received"), b"INVENTED-value");
            assert_eq!(fixture.client.outcomes.load(Ordering::Acquire), 1);
            let told = || {
                fixture
                    .events
                    .try_iter()
                    .any(|event| event.state == "stale")
            };
            assert!(told(), "the owner is read again");
        } else {
            let Outcome::Unchanged(error) = outcome else {
                panic!("{change:?}");
            };
            assert_eq!(error.code, "connection_changed");
            assert_eq!(owner.frames().len(), 1, "only the plan was sent");
            assert_eq!(fixture.client.outcomes.load(Ordering::Acquire), 0);
        }
    }
}

#[test]
fn a_removal_on_a_stream_is_only_for_the_project_that_was_chosen() {
    use protected::{Kind, Outcome};
    let fixture = ManagerFixture::new("manager");
    without_reopening(&fixture);
    let session = opened(&fixture, "manager-scripted");
    let exact = include_str!("../../contract/yard-rpc/v1/fixtures/operation-exact.json");
    let exact: Value = serde_json::from_str(exact).unwrap();
    let plan = |id: &str, lines: &[Value]| {
        let mut step = exact["result"]["plan"]["steps"][0].clone();
        step["id"] = "project.remove.state".into();
        step["target"] = format!("subyard/yard:/projects/{id}/src").into();
        let privilege = json!({"root": "conditional", "steps": []});
        let planned = json!({"steps": [step], "privilege": privilege});
        let owner = StreamOwner::new(Kind::RootPassword, &["ok"]).with("planned", planned);
        fixture.owner.script(lines);
        let request = protected::Request {
            yard: Some("default".into()),
            command: "remove".into(),
            arguments: vec!["shop".into()],
            chosen: Some(chosen_shop()),
            ..protected_request(&fixture, Kind::RootPassword)
        };
        let command = owner.command();
        let plan = fixture.client.plan_on_stream(
            session.clone(),
            command,
            request,
            None,
            &Default::default(),
        );
        (owner, plan)
    };
    let (one, two) = (|| has("p-1", "sync"), || has("p-2", "sync"));
    let event = || {
        let mut line = one();
        line["event"] = true.into();
        line
    };
    // The list before the plan and the one after it.
    for (case, id, lines) in [
        ("replaced before it", "p-1", vec![two()]),
        ("other files", "p-1", vec![has("p-1", "bind")]),
        ("replaced after it", "p-1", vec![one(), two()]),
        ("replaced for the plan", "p-2", vec![one(), one()]),
        ("a change at the first", "p-1", vec![event(), one()]),
        ("a change at the second", "p-1", vec![one(), event()]),
    ] {
        let (owner, plan) = plan(id, &lines);
        assert_eq!(plan.err().unwrap().code, NOT_CHOSEN, "{case}");
        let asked = usize::from(lines.len() > 1);
        assert_eq!(owner.frames().len(), asked, "{case}");
        if asked > 0 {
            owner.assert_ends();
        }
    }
    // The same look once more before anything is carried out.
    for (lines, sent) in [
        (vec![two()], false),
        (vec![event(); ATTEMPTS], false),
        (vec![event(), one()], true),
    ] {
        let (owner, plan) = plan("p-1", &[one(), one()]);
        let plan = plan.unwrap();
        fixture.owner.script(&lines);
        match plan.outcome(None) {
            Outcome::Done(None) => assert!(sent),
            Outcome::Unchanged(error) => assert!(!sent && error.code == NOT_CHOSEN),
            _ => panic!("nobody knows how it ended"),
        }
        assert_eq!(owner.frames().len(), 1 + usize::from(sent));
    }
}

#[test]
fn the_end_of_a_stream_is_told_before_a_new_connection_with_what_is_left_to_do() {
    use protected::{Kind, Outcome};
    let fixture = ManagerFixture::with_registration("manager", true);
    without_reopening(&fixture);
    let owner = StreamOwner::new(Kind::RootPassword, &["ok"]).with(
        "followUps",
        json!([{"code": "reconnect-required", "text": "another release is active"}]),
    );
    let request = protected::Request {
        command: "update".into(),
        arguments: vec![],
        ..protected_request(&fixture, Kind::RootPassword)
    };
    let (client, session) = (&fixture.client, &fixture.session);
    let plan = client.plan_on_stream(
        session.clone(),
        owner.command(),
        request,
        None,
        &Default::default(),
    );
    let plan = plan.unwrap();
    while fixture.events.try_recv().is_ok() {}
    let due = || session.renew_at.lock().unwrap().is_some();
    let mut told = false;
    plan.confirm(None, |end| {
        told = true;
        assert!(matches!(end.outcome, Outcome::Done(None)));
        let event = end.event.unwrap();
        assert_eq!(event.follow_ups, [FollowUp::Reconnect]);
        assert_eq!(event.connection_id, session.key.connection);
        assert_eq!(event.answer.unwrap().host_id, session.host_id);
        // Whoever asks for the result now gets no session from before it.
        assert!(client.outdated(session) && !due());
        assert!(fixture.events.try_recv().is_err(), "nothing else is told");
    });
    assert!(told && due());
    let after = fixture.events.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!((&*after.state, after.follow_ups.len()), ("stale", 0));
}

#[test]
fn a_stream_plans_nothing_that_a_session_of_the_same_host_must_not() {
    let owner = root_owner(true, BOTH, json!({}));
    let arguments = ["set", "SSH_PORT", "2223", "--pull"].map(String::from);
    let session = owner.client.plan(
        owner.session.key.connection.clone(),
        None,
        "config".into(),
        arguments.to_vec(),
    );
    let request = protected::Request {
        command: "config".into(),
        arguments: arguments.into(),
        ..protected_request(&owner, protected::Kind::RootPassword)
    };
    let stream = owner.client.plan_protected(request, &Default::default());
    let (session, stream) = (session.err().unwrap(), stream.err().unwrap());
    assert_eq!(session.code, "capability_missing");
    assert_eq!(
        (stream.code, stream.message),
        (session.code, session.message)
    );
}

#[test]
fn a_protected_plan_does_not_outlive_the_session_that_it_was_reviewed_with() {
    use crate::protected::protected_tests::StreamOwner;
    use protected::{Kind, Outcome, Secret};
    for change in ["disconnected", "stale", "epoch", "stopped"] {
        let fixture = ManagerFixture::with_registration("manager", true);
        let owner = StreamOwner::new(Kind::Credential, &["ready", "take", "ok"]);
        let plan = fixture
            .client
            .plan_on_stream(
                fixture.session.clone(),
                owner.command(),
                protected_request(&fixture, Kind::Credential),
                None,
                &Default::default(),
            )
            .unwrap();
        match change {
            // The process of the stream stays alive.
            "disconnected" => {
                let epoch = fixture.session.epoch.load(Ordering::Acquire);
                fixture.session.rpc.close();
                // The end alone decides, also before its event has arrived.
                fixture.session.epoch.store(epoch, Ordering::Release);
            }
            "stale" => fixture.session.rpc.mark_stale_for_test(),
            "epoch" => {
                fixture.session.epoch.fetch_add(1, Ordering::AcqRel);
            }
            _ => fixture.client.stopped.store(true, Ordering::Release),
        }
        let outcome = plan.outcome(Some(Secret::new(b"INVENTED-value".to_vec())));
        owner.assert_ends();
        let Outcome::Unchanged(error) = outcome else {
            panic!("{change}");
        };
        assert_eq!(error.code, "plan_stale", "{change}");
        assert_eq!(owner.frames().len(), 1, "{change}: only the plan was sent");
    }
}

#[test]
fn a_new_yard_is_planned_through_the_owner_session_on_a_stream_too() {
    let arguments = ["--profile".to_string(), "sample".to_string()];
    assert_eq!(
        plan_target("init", &arguments, Some("new-yard")).unwrap(),
        Some("new-yard".into())
    );
    assert_eq!(plan_target("init", &[], Some("new-yard")).unwrap(), None);
    assert_eq!(plan_target("init", &arguments, None).unwrap(), None);
    assert!(plan_target("init", &arguments, Some("default")).is_err());
    assert_eq!(
        plan_parameters("init", &arguments, Some("new-yard"))["targetYard"],
        "new-yard"
    );
}

/// An owner whose plans say this about root.
fn root_owner(registered: bool, capabilities: &[&str], script: Value) -> ManagerFixture {
    let mut script = script;
    script["capabilities"] = json!(capabilities);
    ManagerFixture::with_registration(&format!("manager-root-{script}"), registered)
}
fn root_plan(manager: &ManagerFixture) -> OperationPlan {
    let connection = manager.session.key.connection.clone();
    let plan = manager.client.plan(connection, None, "init".into(), vec![]);
    plan.unwrap()
}

#[test]
fn a_plan_tells_about_root_only_for_an_owner_that_offers_the_notice() {
    let script = json!({"privilege":{"root":"required","authorization":"prompt","steps":[]}});
    let notice = "root-authorization-v1";
    let input = "root-password-input-v1";
    for (registered, capabilities, told, possible) in [
        (false, &[notice][..], true, true),
        (false, &[input], false, false),
        (true, &[notice], true, false),
        (true, &[notice, input], true, true),
    ] {
        let plan = root_plan(&root_owner(registered, capabilities, script.clone()));
        assert_eq!(plan.privilege().is_some(), told, "{capabilities:?}");
        let refused = plan.no_password().map(|answer| answer.text.as_str());
        let text = "This server does not offer this.";
        assert_eq!(refused, (!possible).then_some(text), "{capabilities:?}");
    }
}

#[test]
fn a_failed_operation_tells_its_typed_refusal() {
    use crate::refusals::RootRefusal;
    let notice = &["root-authorization-v1"][..];
    let refusal = json!({"refusal":"root-authorization-failed"});
    for (script, state, expected) in [
        (refusal, "failed", Some(RootRefusal::Failed)),
        (json!({}), "completed", None),
    ] {
        let manager = root_owner(false, notice, script);
        let operation = start(&manager, None);
        let event = loop {
            let event = manager.events.recv_timeout(Duration::from_secs(3)).unwrap();
            if event.operation_id.as_ref() == Some(&operation) {
                break event;
            }
        };
        assert_eq!(event.state, state);
        let refusals = event.error.and_then(|error| error.refusals);
        assert_eq!(refusals.and_then(|refusals| refusals.root()), expected);
    }
}

/// Plans on a server whose stream is this scripted owner.
fn planned(manager: &ManagerFixture, owner: &StreamOwner) -> Planned {
    let request = protected::Request {
        command: "init".into(),
        arguments: vec![],
        ..protected_request(manager, protected::Kind::RootPassword)
    };
    let plan = manager
        .client
        .plan_or_stream(request, &PlanCancel::default(), |request| {
            manager.client.plan_on_stream(
                manager.session.clone(),
                owner.command(),
                request,
                None,
                &Default::default(),
            )
        });
    plan.unwrap_or_else(|error| panic!("{}", error.summary()))
}
const BOTH: &[&str] = &["root-authorization-v1", "root-password-input-v1"];
fn told_to_ask() -> Value {
    json!({"privilege":{"root":"required","authorization":"unavailable","reason":"no-helper","steps":[]}})
}
fn root_stream(then: &[&str]) -> StreamOwner {
    StreamOwner::new(protected::Kind::RootPassword, then).with("planned", told_to_ask())
}

#[test]
fn only_a_server_that_lacks_the_rights_is_planned_again_on_a_stream() {
    let privilege = |root: &str, authorization: &str| json!({"privilege":{"root":root,"authorization":authorization,"steps":[]}});
    for (registered, capabilities, script, streams) in [
        (true, BOTH, told_to_ask(), true),
        (true, BOTH, privilege("conditional", "prompt"), true),
        // Values of a newer Subyard: its stream says whether it asks.
        (true, BOTH, privilege("later", "later"), true),
        (true, BOTH, privilege("required", "ready"), false),
        (true, BOTH, privilege("none", "prompt"), false),
        (true, BOTH, json!({}), false),
        (true, &BOTH[..1], told_to_ask(), false),
        (false, BOTH, told_to_ask(), false),
    ] {
        let manager = root_owner(registered, capabilities, script.clone());
        let owner = root_stream(&["ready", "take", "ok"]);
        let plan = planned(&manager, &owner);
        assert_eq!(matches!(plan, Planned::Stream(_)), streams, "{script}");
        assert_eq!(owner.frames().len(), usize::from(streams));
        // The plan of the session does not wait for a confirmation beside the other one.
        let held = manager.client.plans.lock().unwrap().len();
        assert_eq!(held, usize::from(!streams), "{script}");
        assert_eq!(manager.stats()["discards"], u64::from(streams), "{script}");
    }
}

/// Ends the scripted owner as a lost connection would.
fn end_process(process: i32) {
    #[cfg(unix)]
    // SAFETY: the process is the scripted owner of this test.
    unsafe {
        libc::kill(process, libc::SIGKILL)
    };
    #[cfg(windows)]
    Command::new("taskkill")
        .args(["/F", "/PID", &process.to_string()])
        .status()
        .unwrap();
}

/// The host has answered, and the window is still being told when it closes.
#[test]
fn a_shutdown_waits_until_the_end_of_a_stream_was_told() {
    use crate::askpass::for_stream;
    use protected::{Outcome, Secret};
    for password in [true, false] {
        let manager = root_owner(true, BOTH, told_to_ask());
        let owner = root_stream(if password {
            &["ready", "take", "ok"]
        } else {
            &["ok"]
        });
        let owner = if password {
            owner
        } else {
            owner.with("terms", json!({}))
        };
        let Planned::Stream(plan) = planned(&manager, &owner) else {
            panic!("no stream");
        };
        let (telling, told) = mpsc::channel();
        let (closing, closed) = mpsc::channel();
        let (saying, said) = mpsc::channel();
        let hears = move |outcome: Outcome| {
            assert!(matches!(outcome, Outcome::Done(None)));
            telling.send(()).unwrap();
            // Held for as long as a shutdown that does not wait for it needs, and longer.
            let early = closed.recv_timeout(QUERY_TIMEOUT / 2);
            saying.send(early).unwrap();
        };
        if password {
            let reply = for_stream(
                &manager.client,
                plan,
                || {},
                move |end| hears(end.unwrap().outcome),
            );
            let reply = reply.unwrap_or_else(|_| panic!("the plan takes no password"));
            let value = Secret::new(b"INVENTED-password-32".to_vec());
            assert!(reply.send(value).is_ok());
        } else {
            manager
                .client
                .confirm(plan, None, move |end| hears(end.outcome));
        }
        told.recv_timeout(Duration::from_secs(10)).unwrap();
        manager.client.shutdown();
        let said = said.try_recv();
        let _ = closing.send(());
        assert_eq!(said, Ok(Err(mpsc::RecvTimeoutError::Timeout)), "{password}");
    }
}

#[test]
fn a_password_for_a_server_is_sent_once_and_only_after_an_answer() {
    use crate::askpass::for_stream;
    use protected::{Outcome, Secret};
    const VALUE: &str = "INVENTED-password-31";
    let ask = |then: &[&str]| {
        let manager = root_owner(true, BOTH, told_to_ask());
        let owner = root_stream(then);
        let Planned::Stream(plan) = planned(&manager, &owner) else {
            panic!("no stream");
        };
        assert!(plan.expires() > Instant::now());
        let (sender, ended) = mpsc::channel();
        let (losing, lost) = mpsc::channel();
        let losing = move || losing.send(()).unwrap();
        let reply = for_stream(&manager.client, plan, losing, move |end| {
            let told = end.map(|end| match end.outcome {
                Outcome::Done(_) => "done".to_string(),
                Outcome::Unchanged(error) => format!("unchanged {}", error.code),
                Outcome::Unknown(error) => format!("unknown {}", error.code),
            });
            sender.send((told, thread::current().id())).unwrap();
        });
        let reply = reply.unwrap_or_else(|_| panic!("the plan takes no password"));
        (manager, owner, reply, ended, lost)
    };
    let secret = |value: &str| Secret::new(value.as_bytes().to_vec());
    for (then, expected) in [
        (&["ready", "take", "ok"][..], "done"),
        (
            &["ready", "take", "refusal:root-authorization-failed"],
            "unchanged owner_request_failed",
        ),
        (&["ready", "take", "exit"], "unknown disconnected"),
        (&["exit"], "unknown disconnected"),
    ] {
        let (_manager, owner, reply, ended, _lost) = ask(then);
        // An unfit value is not sent and does not use the only try up.
        let (reply, _) = reply.send(secret("two\nlines")).err().unwrap();
        let (reply, _) = reply.send(secret(&"x".repeat(1025))).err().unwrap();
        assert_eq!(owner.frames().len(), 1);
        assert!(reply.send(secret(VALUE)).is_ok());
        let (told, _) = ended.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(told.as_deref(), Some(expected), "{then:?}");
        owner.assert_ends();
        assert!(ended.recv().is_err(), "it ends once");
        let executions = owner.frames().len() - 1;
        assert_eq!(executions, 1, "{then:?}");
        let received = owner.file("received");
        assert_eq!(received == VALUE.as_bytes(), then.contains(&"take"));
    }
    let (_manager, owner, reply, ended, _lost) = ask(&["ready", "take", "ok"]);
    drop(reply);
    let (told, from) = ended.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(told, None);
    assert_ne!(from, thread::current().id(), "no call back into the queue");
    owner.assert_ends();
    assert_eq!(owner.frames().len(), 1, "only the plan");

    // The owner dies while the dialog waits.
    let (_manager, owner, reply, ended, lost) = ask(&["ready", "take", "ok"]);
    assert_eq!(lost.try_recv(), Err(mpsc::TryRecvError::Empty));
    let process: i32 = String::from_utf8(owner.file("child.pid"))
        .unwrap()
        .parse()
        .unwrap();
    end_process(process);
    lost.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(reply.send(secret(VALUE)).is_ok());
    let (told, _) = ended.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(told.unwrap().starts_with("unchanged"));
    assert_eq!(owner.file("received"), b"");

    // Without a request for it the plan comes back to be confirmed as it is.
    let manager = root_owner(true, BOTH, told_to_ask());
    let owner = root_stream(&["ok"]).with("terms", json!({}));
    let Planned::Stream(plan) = planned(&manager, &owner) else {
        panic!("no stream");
    };
    let plan = for_stream(
        &manager.client,
        plan,
        || {},
        |_| panic!("nothing was asked"),
    )
    .err();
    assert!(matches!(plan.unwrap().outcome(None), Outcome::Done(None)));
}

#[test]
fn a_computer_is_let_in_and_out_by_the_published_plans() {
    let golden = |name: &str| {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../contract/yard-rpc/v1/fixtures/request-plan-{name}.json"
        ));
        let golden: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        golden["params"].clone()
    };
    let fixture = ManagerFixture::new("manager-apps");
    let connection = with_yard(&fixture);
    let public = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f";
    let fingerprint = "SHA256:ZkAslGjFiUHdGf/WUL8rQvkib4PTvQatUV0OUQSncCA";
    let yard = || "default".to_owned();
    fixture
        .client
        .plan_access_add(connection.clone(), yard(), public, "work-laptop")
        .unwrap();
    fixture
        .client
        .plan_access_revoke(connection, yard(), fingerprint)
        .unwrap();
    // What the owner got.
    assert_eq!(
        fixture.owner.planned(),
        [golden("access-add"), golden("access-revoke")]
    );
}

/// The fixture's session, also for its yard.
fn with_yard(fixture: &ManagerFixture) -> Option<String> {
    let connection = fixture.session.key.connection.clone();
    fixture.client.sessions.lock().unwrap().insert(
        SessionKey {
            connection: connection.clone(),
            yard: Some("default".into()),
        },
        fixture.session.clone(),
    );
    connection
}

#[cfg(unix)]
#[test]
fn a_route_goes_through_the_registered_host_to_the_yard_that_it_reports() {
    use crate::connect::keys::Holder;
    let public = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFNjq/M43XXNjEd85hzUhKYHHWFifIjMPICWzp++Ciy4";
    let key = ComputerKey {
        public: public.into(),
        fingerprint: "SHA256:TxZK+ksH4eweEfOgYqfGycNVLmMqGVADtutL+em5rYg".into(),
        holder: Holder::Agent,
        in_agent: true,
    };
    let fixture = ManagerFixture::with_registration("manager-apps", true);
    let connection = with_yard(&fixture);
    let prepare = |yard: &str| {
        fixture
            .client
            .prepare_route(connection.clone(), yard.into(), &key)
    };
    let route = prepare("default").unwrap();
    let apps = fixture.owner.store_root().join("apps");
    let config = {
        let file = route.via().split(' ').nth(2).unwrap();
        assert!(std::path::Path::new(file).starts_with(&apps));
        std::fs::read_to_string(file).unwrap()
    };
    let id = connection.as_deref().unwrap();
    let proxy = config
        .lines()
        .find(|line| line.trim_start().starts_with("ProxyCommand "))
        .unwrap();
    for part in [
        format!("veranda-stored-{id}.known_hosts"),
        format!("HostKeyAlias=veranda-stored-{id}"),
        "'StrictHostKeyChecking=yes'".into(),
        "'-W' '127.0.0.1:2222'".into(),
    ] {
        assert!(proxy.contains(&part), "{part}");
    }
    let device = fixture
        .client
        .other_device(connection.clone(), "default".into())
        .unwrap();
    assert_eq!(device.endpoint.port, 2222);
    assert_eq!(
        device.through,
        Some(fixture.client.connections().unwrap()[0].destination.clone())
    );
    let plan = fixture
        .client
        .plan_access_add(connection.clone(), "default".into(), public, "laptop")
        .unwrap();
    assert_eq!(plan.summary, "access");
    for (public, label) in [
        ("ssh-ed25519 !", "laptop"),
        (public, "two words"),
        (public, ""),
    ] {
        assert!(fixture
            .client
            .plan_access_add(connection.clone(), "default".into(), public, label)
            .is_err());
    }
    assert!(fixture
        .client
        .plan_access_revoke(connection.clone(), "default".into(), "SHA256:x")
        .is_err());
    // Another registration of this connection ends the way that was prepared with it.
    external_trust_change(&fixture, "remove");
    assert_eq!(prepare("default").unwrap_err().code, "connection_changed");
    assert!(!fixture
        .owner
        .store_root()
        .join(format!("veranda-stored-{id}.known_hosts"))
        .exists());
    let same = fixture.client.routes().unwrap();
    assert!(!same.directory().join("key").exists());
}

#[test]
fn a_host_that_cannot_connect_an_app_says_so() {
    let fixture = ManagerFixture::new("manager-revision-7-yard-access-v1");
    with_yard(&fixture);
    let fingerprint = "SHA256:ZkAslGjFiUHdGf/WUL8rQvkib4PTvQatUV0OUQSncCA";
    let connection = || fixture.session.key.connection.clone();
    let revoked = fixture
        .client
        .plan_access_revoke(connection(), "default".into(), fingerprint);
    // The published golden answer does not name the SSH address of a yard.
    let device = fixture.client.other_device(connection(), "default".into());
    for error in [revoked.err(), device.err()] {
        let error = error.unwrap();
        assert_eq!(error.code, "capability_missing");
        assert!(error.message.contains("This server does not offer this."));
    }
    assert!(fixture.owner.planned().is_empty());
}
