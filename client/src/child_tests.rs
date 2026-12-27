//! Real children at the one place that ends and reaps them.
use super::*;
use std::os::unix::process::{CommandExt, ExitStatusExt};

struct Guard(OwnedChild);
impl Drop for Guard {
    fn drop(&mut self) {
        // Do not signal a numeric PID/group after an earlier successful reap.
        if owned_by_us(self.0.id()) {
            stop_child(&mut self.0);
        }
    }
}
/// Whether the child is running or waits to be reaped.
fn owned_by_us(pid: u32) -> bool {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::waitid(
            libc::P_PID,
            pid,
            &mut info,
            libc::WEXITED | libc::WNOWAIT | libc::WNOHANG,
        ) == 0
    }
}
fn owned(code: &str) -> Guard {
    let python = std::env::var_os("VERANDA_TEST_PYTHON").unwrap_or_else(|| "python3".into());
    let mut command = Command::new(python);
    command
        .args(["-c", code])
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Guard(OwnedChild::spawn(&mut command).unwrap())
}

#[test]
fn an_exited_child_keeps_its_pid_until_the_wait_that_returns_its_status() {
    let mut child = owned("import signal; signal.pause()");
    let pid = child.0.id();
    assert!(!child.0.exited());
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while !child.0.exited() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert!(owned_by_us(pid), "asking for the state reaped the child");
    assert_eq!(child.0.exit_code(), None, "a signal is not an exit code");
    assert_eq!(child.0.wait().unwrap().signal(), Some(libc::SIGTERM));
    assert!(!owned_by_us(pid));

    let mut child = owned("raise SystemExit(7)");
    while !child.0.exited() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert_eq!(child.0.exit_code(), Some(7));
    let status = child.0.wait().unwrap();
    assert_eq!(status.code(), Some(7));
    assert_eq!(child.0.wait().unwrap(), status);
}

#[test]
fn a_status_that_was_taken_elsewhere_is_an_error_and_the_child_counts_as_exited() {
    let mut child = owned("raise SystemExit(7)");
    let pid = child.0.id() as i32;
    let mut status = 0;
    assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
    assert!(child.0.exited(), "cleanup would wait for it in vain");
    assert_eq!(child.0.exit_code(), None);
    let error = child.0.wait().unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::ECHILD));
}

#[test]
fn concurrent_close_and_two_registries_reap_once_and_spare_other_children() {
    let fixture = transport_tests::OwnerFixture::new();
    let registry = Arc::new(Processes::default());
    let attempt = Arc::new(Processes::default());
    let client = Arc::new(
        RpcClient::open_tracked(
            fixture.command("unresponsive"),
            "0.1.0-dev",
            Arc::new(|_| {}),
            Some(&registry),
        )
        .unwrap(),
    );
    attempt.track(&client.engine).unwrap();
    let mut canary = owned("import signal; signal.pause()");
    let closing = client.clone();
    let shutdown = registry.clone();
    let second = attempt.clone();
    let a = thread::spawn(move || closing.close());
    let b = thread::spawn(move || shutdown.shutdown());
    let c = thread::spawn(move || second.shutdown());
    a.join().unwrap();
    b.join().unwrap();
    c.join().unwrap();
    client.close();
    assert_eq!(registry.tracked_count_for_test(), 0);
    assert_eq!(attempt.tracked_count_for_test(), 0);
    assert!(!canary.0.exited());
    fixture.assert_child_reaped();
}

#[test]
fn refused_owners_are_reaped_and_keep_their_errors() {
    let open = |command, registry: Option<&Processes>| {
        RpcClient::open_tracked(command, "0.1.0-dev", Arc::new(|_| {}), registry)
            .err()
            .unwrap()
            .code
    };
    let fixture = transport_tests::OwnerFixture::new();
    assert_eq!(
        open(fixture.command("revision-missing"), None),
        "incompatible_engine"
    );
    fixture.assert_child_reaped();
    assert_eq!(
        open(Command::new("/nonexistent-veranda-command"), None),
        "transport_unavailable"
    );
    let stopped = Processes::default();
    stopped.stop_accepting();
    assert_eq!(
        open(fixture.command("normal"), Some(&stopped)),
        "disconnected"
    );
    assert_eq!(stopped.tracked_count_for_test(), 0);
}
