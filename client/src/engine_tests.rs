//! Real starts of stand-in engines from a temporary home, here and through a login shell.
use super::*;
use crate::client::Client;
use crate::ssh::{rpc_command, shell_quote, Endpoint, RpcMode};
use crate::transport::transport_tests::{write_script, OwnerFixture};
use crate::transport::RpcClient;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

/// Has no yard and all the tools that the stand-ins need.
const SYSTEM_PATH: &str = "/usr/bin:/bin";

/// An engine that serves a session, whatever words follow it.
fn engine(fixture: &OwnerFixture) -> String {
    let command = fixture.command("manager");
    let words: Vec<_> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|word| shell_quote(word.to_str().unwrap()))
        .collect();
    format!("#!/bin/sh\nexec {}\n", words.join(" "))
}
fn install(home: &Path, script: &str) -> PathBuf {
    let directory = home.join(".local/bin");
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("yard");
    write_script(&file, script);
    file
}
fn home(fixture: &OwnerFixture) -> PathBuf {
    // The space and the quote must not end a word of the remote command.
    let home = fixture.store_root().with_file_name("a user's home");
    std::fs::create_dir(&home).unwrap();
    home
}

#[test]
fn the_ssh_fixtures_accept_this_lookup() {
    let command = remote("yard rpc --stdio");
    let script = command
        .strip_prefix("exec sh -c '")
        .and_then(|rest| rest.strip_suffix("' yard rpc --stdio"))
        .unwrap();
    assert!(include_str!("../../desktop/ssh-fixture.py")
        .contains(&format!("ENGINE_LOOKUP = \"\"\"{script}\"\"\"\n")));
}

#[test]
fn an_engine_installed_later_is_found_by_the_next_read_without_a_restart() {
    let fixture = OwnerFixture::new();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "engine::engine_tests::local_actor"])
        .args(["--ignored", "--nocapture"])
        .env("HOME", home(&fixture))
        .env("PATH", SYSTEM_PATH)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}

// Changes its environment, so it runs only as the child of the test above.
#[test]
#[ignore = "started by its parent with a temporary home"]
fn local_actor() {
    let fixture = OwnerFixture::new();
    let home = std::env::home_dir().unwrap();
    assert!(home.ends_with("a user's home"));
    let client = Client::new(fixture.store_root(), Arc::new(|_| {}));
    let fails = |case: &str| (client.fleet(None).unwrap_err().code, case.to_string());
    let code = |code: &str, case: &str| (code.to_string(), case.to_string());

    assert_eq!(fails("empty"), code("yard_not_found", "empty"));
    let file = home.join(".local/bin/yard");
    std::fs::create_dir_all(&file).unwrap();
    assert_eq!(fails("directory"), code("yard_not_found", "directory"));
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, engine(&fixture)).unwrap();
    assert_eq!(fails("plain file"), code("yard_not_found", "plain file"));

    // Found, but it does not start or does not serve.
    install(&home, "#!/nonexistent-interpreter\n");
    assert_eq!(fails("start"), code("transport_unavailable", "start"));
    install(&home, "#!/bin/sh\nexit 3\n");
    assert_eq!(fails("exit"), code("disconnected", "exit"));

    std::fs::remove_file(&file).unwrap();
    let release = home.join("release-yard");
    write_script(&release, &engine(&fixture));
    std::os::unix::fs::symlink(&release, &file).unwrap();
    client.fleet(None).unwrap();
    client.shutdown();

    // Every other local start uses the same lookup.
    let stream = crate::client::local_command(Some("work"), RpcMode::RootPassword).unwrap();
    assert_eq!(stream.get_program(), file.as_os_str());
    let words: Vec<_> = stream.get_args().collect();
    assert_eq!(words, ["-Y", "work", "rpc", "--root-password"]);
    let shell: serde_json::Value = serde_json::from_str(include_str!(
        "../../contract/yard-rpc/v1/fixtures/session-shell.json"
    ))
    .unwrap();
    let shell: crate::sessions::Descriptor =
        serde_json::from_value(shell["result"].clone()).unwrap();
    shell
        .validate("shell", "default", false, Some("Demo"))
        .unwrap();
    // The copied command is the engine's own, without a terminal.
    let shell = crate::sessions::shell_command(shell, None).unwrap();
    let words = format!(
        "{} '-Y' 'default' 'shell' 'Demo'",
        shell_quote(file.to_str().unwrap())
    );
    assert_eq!(shell.command(), words);

    // PATH comes first, but only with a file that can be started.
    let chosen = home.join("chosen");
    std::fs::create_dir(&chosen).unwrap();
    let path = format!("{}:{SYSTEM_PATH}", chosen.display());
    std::env::set_var("PATH", path);
    std::fs::write(chosen.join("yard"), "").unwrap();
    assert_eq!(local().unwrap(), file);
    write_script(&chosen.join("yard"), "#!/bin/sh\n");
    assert_eq!(local().unwrap(), chosen.join("yard"));
    std::env::set_current_dir(&chosen).unwrap();
    std::env::set_var("PATH", ".:");
    assert_eq!(local().unwrap(), file);
}

/// The real SSH command, with a stand-in for `ssh` that does what sshd does: it gives the
/// remote command to the login shell of the account.
fn over_ssh(
    fixture: &OwnerFixture,
    shell: &str,
    home: &Path,
    path: &str,
    mode: RpcMode,
) -> Command {
    let ssh = fixture.store_root().with_file_name("ssh");
    write_script(
        &ssh,
        "#!/bin/sh\nfor word; do :; done\nexec \"$LOGIN_SHELL\" -c \"$word\"\n",
    );
    let real = rpc_command(
        &Endpoint::parse("user@host").unwrap(),
        Path::new("/synthetic"),
        "alias",
        "ssh-ed25519 AAAA",
        Some("work"),
        mode,
    )
    .unwrap();
    let mut command = Command::new(ssh);
    command
        .args(real.get_args())
        .env("LOGIN_SHELL", shell)
        .env("HOME", home)
        .env("PATH", path);
    command
}
fn open(command: Command) -> Result<RpcClient, NativeError> {
    RpcClient::open(command, "0.1.0", Arc::new(|_| {}))
}

#[test]
fn a_remote_engine_outside_path_is_found_through_each_login_shell() {
    let shells: Vec<_> = ["sh", "bash", "dash", "zsh", "fish", "tcsh", "ksh"]
        .into_iter()
        .filter(|shell| Path::new("/usr/bin").join(shell).exists())
        .collect();
    assert!(shells.contains(&"sh"));
    for shell in shells {
        let fixture = OwnerFixture::new();
        let home = home(&fixture);
        let start = |mode| over_ssh(&fixture, shell, &home, SYSTEM_PATH, mode);
        let fails = || open(start(RpcMode::Session)).err().unwrap().code;

        assert_eq!(fails(), "yard_not_installed", "{shell}");
        install(&home, "#!/nonexistent-interpreter\n");
        assert_eq!(fails(), "transport_unavailable", "{shell}");
        // An engine may itself end with the code of a shell that found nothing.
        install(&home, "#!/bin/sh\nexit 127\n");
        assert_eq!(fails(), "transport_unavailable", "{shell}");
        install(&home, &engine(&fixture));
        open(start(RpcMode::Session)).unwrap();

        // Every byte of a protected input reaches the engine, and its exit code comes back.
        install(&home, "#!/bin/sh\necho \"$*\"\ncat\nexit 7\n");
        let mut child = start(RpcMode::ProtectedInput)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let secret = b"\0\x04\x1b'\"$(id)\\\n\xff";
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), secret).unwrap();
        let output = child.wait_with_output().unwrap();
        let words = b"-Y work rpc --protected-input\n";
        assert_eq!(output.stdout, [&words[..], secret].concat(), "{shell}");
        assert_eq!(output.status.code(), Some(7), "{shell}");

        // The PATH of the account comes first here too.
        let chosen = home.join("chosen");
        std::fs::create_dir(&chosen).unwrap();
        write_script(&chosen.join("yard"), "#!/bin/sh\necho chosen\n");
        let path = format!("{}:{SYSTEM_PATH}", chosen.display());
        let output = over_ssh(&fixture, shell, &home, &path, RpcMode::Session)
            .output()
            .unwrap();
        assert_eq!(output.stdout, b"chosen\n", "{shell}");
    }
}
