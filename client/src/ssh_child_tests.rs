//! The SSH and editor tools as real children, without SSH, an editor or a network.
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;

struct Canary(std::process::Child);
impl Drop for Canary {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "veranda-tools-{:032x}",
            u128::from_ne_bytes(random)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn tool(&self, name: &str, script: &str) {
        let path = self.0.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(script: &str, directory: &Directory, timeout: Duration) -> Result<Vec<u8>, NativeError> {
    run_with(script, None, directory, timeout)
}
fn run_with(
    script: &str,
    input: Option<&[u8]>,
    directory: &Directory,
    timeout: Duration,
) -> Result<Vec<u8>, NativeError> {
    let mut command = Command::new("sh");
    command
        .args(["-c", &format!("echo $$ > pid; {script}")])
        .current_dir(&directory.0);
    let result = capture_with_timeout(&mut command, input, timeout);
    // Our own child would still be known here, alive or as a zombie.
    let pid: i32 = std::fs::read_to_string(directory.0.join("pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let mut status = 0;
    assert_eq!(
        unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) },
        -1
    );
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ECHILD)
    );
    result
}

/// The tools are found through PATH, so the check runs in a process of its own.
#[test]
fn key_assessment_agent_and_editor_checks_use_the_output_of_the_tools() {
    const TEST: &str =
        "ssh::child_tests::key_assessment_agent_and_editor_checks_use_the_output_of_the_tools";
    if std::env::var_os("VERANDA_TEST_TOOLS").is_some() {
        let key = assess_host_key(&Endpoint::parse("synthetic-host").unwrap()).unwrap();
        assert_eq!(key.key, "ssh-ed25519 AAAA");
        assert_eq!(
            key.fingerprint,
            "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        );
        require_agent().unwrap();
        crate::sessions::require_remote_ssh().unwrap();
        return;
    }
    let tools = Directory::new();
    tools.tool("ssh-keyscan", "echo synthetic-host ssh-ed25519 AAAA");
    tools.tool(
        "ssh-keygen",
        "cat > /dev/null; echo 256 SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA synthetic",
    );
    tools.tool("ssh-add", "echo 256 synthetic-public-agent-listing");
    tools.tool("code", "echo ms-vscode-remote.remote-ssh");
    let path = std::env::join_paths(
        std::iter::once(tools.0.clone()).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )),
    )
    .unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([TEST, "--exact"])
        .env("PATH", path)
        .env("VERANDA_TEST_TOOLS", "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}"
    );
}

#[test]
fn failing_tools_are_reaped_and_report_one_error() {
    let directory = Directory::new();
    for script in ["echo retained; exit 7", "kill -TERM $$"] {
        assert_eq!(
            run(script, &directory, Duration::from_secs(2))
                .unwrap_err()
                .code,
            "ssh_probe_failed"
        );
    }
    assert_eq!(
        capture_with_timeout(
            &mut Command::new("/nonexistent-veranda-tool"),
            None,
            Duration::from_secs(1)
        )
        .unwrap_err()
        .code,
        "ssh_tool_unavailable"
    );
}

#[test]
fn output_is_refused_without_a_successful_exit_status() {
    use std::os::unix::process::ExitStatusExt;
    let output = || Some(b"complete".to_vec());
    let status = |raw| Ok(std::process::ExitStatus::from_raw(raw));
    assert_eq!(accepted(true, status(0), output()).unwrap(), b"complete");
    let lost = Err(std::io::Error::from_raw_os_error(libc::ECHILD));
    for (exited, status) in [(true, lost), (true, status(7 << 8)), (false, status(0))] {
        assert_eq!(
            accepted(exited, status, output()).unwrap_err().code,
            "ssh_probe_failed"
        );
    }
}

#[test]
fn timeout_output_limit_and_inherited_pipes_reap_the_tool_and_spare_other_children() {
    let directory = Directory::new();
    let mut canary = Canary(
        Command::new("sleep")
            .arg("60")
            .process_group(0)
            .spawn()
            .unwrap(),
    );
    assert_eq!(
        run("sleep 60", &directory, Duration::from_millis(300))
            .unwrap_err()
            .code,
        "ssh_timeout"
    );
    assert_eq!(
        run(
            "head -c 70000 /dev/zero",
            &directory,
            Duration::from_secs(2)
        )
        .unwrap_err()
        .code,
        "ssh_output_limit"
    );
    assert_eq!(
        run(
            "sleep 60 & echo complete",
            &directory,
            Duration::from_secs(2)
        )
        .unwrap(),
        b"complete\n"
    );
    assert!(canary.0.try_wait().unwrap().is_none());
}

/// A tool that ends at once and leaves a helper outside its group, with its input and output. The helper
/// goes on for `tenths` of a second, or until the test makes `go` or ends, and then runs `last`.
fn leaves(tenths: u32, last: &str) -> String {
    format!(
        "exec 3<&0; setsid sh -c 'i=0; : > apart; \
           while [ -e apart ] && [ ! -e go ] && [ $i -lt {tenths} ]; do sleep 0.1; i=$((i+1)); done; \
           [ ! -e apart ] || {{ {last}; }}' <&3 & \
         while [ ! -e apart ]; do sleep 0.01; done; echo complete"
    )
}
/// Lets the helper go on, and waits for the file that it writes at its end.
fn last(directory: &Directory) -> String {
    std::fs::write(directory.0.join("go"), "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match std::fs::read_to_string(directory.0.join("last")) {
            Ok(text) if text.ends_with('\n') => return text,
            _ => assert!(Instant::now() < deadline, "the helper does not end"),
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn output_that_ends_later_than_the_tool_is_read() {
    let directory = Directory::new();
    let output = run(&leaves(10, ":"), &directory, Duration::from_secs(8));
    assert_eq!(output.unwrap(), b"complete\n");
}

#[test]
fn a_helper_that_keeps_the_output_exceeds_no_limit_and_keeps_no_pipe() {
    let directory = Directory::new();
    let started = Instant::now();
    let more = "trap \"\" PIPE; if echo more; then echo open > last; else echo closed > last; fi";
    let helper = leaves(200, more);
    let output = run(&helper, &directory, Duration::from_secs(1));
    assert_eq!(output.unwrap_err().code, "ssh_io_failed");
    assert!(started.elapsed() < Duration::from_secs(5));
    // The reader looks every 200 ms whether it is still needed.
    thread::sleep(Duration::from_secs(1));
    assert_eq!(last(&directory), "closed\n");
}

#[test]
fn a_helper_that_keeps_the_input_exceeds_no_limit_and_keeps_no_pipe() {
    let directory = Directory::new();
    let started = Instant::now();
    let input = vec![b'x'; 1024 * 1024];
    let helper = leaves(200, "wc -c > last").replace("<&3 &", "<&3 >/dev/null &");
    let output = run_with(&helper, Some(&input), &directory, Duration::from_secs(2));
    assert_eq!(output.unwrap(), b"complete\n");
    assert!(started.elapsed() < Duration::from_secs(5));
    thread::sleep(Duration::from_secs(1));
    let taken: usize = last(&directory).trim().parse().unwrap();
    assert!(taken < input.len(), "only what the pipe held");
}
