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
    let mut command = Command::new("sh");
    command
        .args(["-c", &format!("echo $$ > pid; {script}")])
        .current_dir(&directory.0);
    let result = capture_with_timeout(&mut command, None, timeout);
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

/// Ignoring SIGCHLD lets the kernel discard every exit status. It applies to the whole
/// process, so the check runs in one of its own.
#[test]
fn output_of_a_tool_whose_exit_status_is_lost_is_refused() {
    const TEST: &str = "ssh::child_tests::output_of_a_tool_whose_exit_status_is_lost_is_refused";
    if std::env::var_os("VERANDA_TEST_LOST_STATUS").is_some() {
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
        let error = bounded_output(Command::new("echo").arg("complete"), None).unwrap_err();
        assert_eq!(error.code, "ssh_probe_failed");
        return;
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([TEST, "--exact"])
        .env("VERANDA_TEST_LOST_STATUS", "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}"
    );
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
