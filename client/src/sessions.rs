//! Typed owner launch descriptors become fixed native invocations, never frontend paths.
use crate::connections::{ConnectionStore, ConsentedConnection, SessionScript};
use crate::local_fleet::{safe_id, safe_name, NativeError, MAX_TEXT};
use crate::protocol::{DesktopAuthentication, SessionKind, SessionScope};
use crate::{ssh, transport};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::thread;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Descriptor {
    schema_version: u32,
    kind: SessionKind,
    scope: SessionScope,
    yard_name: String,
    project_id: Option<String>,
    owner_arguments: Option<Vec<String>>,
    local_arguments: Option<Vec<String>>,
    vscode: Option<CodeTarget>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodeTarget {
    ssh_alias: String,
    dev_user: String,
    address: String,
    port: u16,
    folder_path: String,
    host_key: String,
    host_key_fingerprint: String,
    remote_authentication: DesktopAuthentication,
}
impl Descriptor {
    pub fn validate(
        &self,
        kind: &str,
        yard: &str,
        host_scope: bool,
        project: Option<&str>,
    ) -> Result<(), NativeError> {
        if self.schema_version != 1 {
            return Err(transport::invalid());
        }
        if matches!(self.kind, SessionKind::Unknown(_))
            || matches!(self.scope, SessionScope::Unknown(_))
        {
            return Err(NativeError::new("session_unsupported", "This Veranda does not know the kind of session that the host offers. Update Veranda."));
        }
        if self.kind.as_str() != kind
            || self.yard_name != yard
            || self.scope.as_str() != if host_scope { "host" } else { "yard" }
            || self.project_id.as_deref() != project
            || !safe_name(yard)
            || project.is_some_and(|id| !safe_id(id, MAX_TEXT))
        {
            return Err(transport::invalid());
        }
        let mut expected = if host_scope {
            if kind == "resources" {
                vec!["htop".into()]
            } else {
                vec!["bash".into(), "-l".into()]
            }
        } else {
            vec![
                "yard".into(),
                "-Y".into(),
                yard.into(),
                if kind == "vscode" {
                    "code".into()
                } else {
                    "shell".into()
                },
            ]
        };
        if let Some(project) = project {
            expected.push(project.into());
        }
        if !host_scope && kind == "resources" {
            expected.extend(["--".into(), "htop".into()]);
        }
        if kind == "vscode" {
            let target = self.vscode.as_ref().ok_or_else(transport::invalid)?;
            if matches!(
                target.remote_authentication,
                DesktopAuthentication::Unknown(_)
            ) {
                return Err(NativeError::new("session_unsupported", "This Veranda does not know the way to sign in that the host asks for. Update Veranda."));
            }
            if host_scope
                || self.local_arguments.as_ref() != Some(&expected)
                || self.owner_arguments.is_some()
                || !transport::identity(&target.ssh_alias)
                || !safe_name(&target.dev_user)
                || target.address != "127.0.0.1"
                || target.port == 0
                || !target.folder_path.starts_with('/')
                || target.folder_path.len() > 4096
                || target
                    .folder_path
                    .chars()
                    .any(|character| character.is_control())
                || !target.host_key.starts_with("ssh-ed25519 ")
                || !ssh::valid_fingerprint(&target.host_key_fingerprint)
            {
                return Err(transport::invalid());
            }
            ssh::validate_key(&target.host_key)?;
        } else if !matches!(kind, "shell" | "resources")
            || self.owner_arguments.as_ref() != Some(&expected)
            || self.local_arguments.is_some()
            || self.vscode.is_some()
        {
            return Err(transport::invalid());
        }
        Ok(())
    }
}
#[derive(Serialize)]
pub struct Launch {
    command: String,
}

impl Launch {
    pub fn command(&self) -> &str {
        &self.command
    }
}

fn owner_command(
    descriptor: &Descriptor,
    pin: Option<&ConsentedConnection>,
) -> Result<Command, NativeError> {
    let arguments = descriptor
        .owner_arguments
        .as_deref()
        .ok_or_else(transport::invalid)?;
    if let Some(pin) = pin {
        pin.owner_command(arguments, true)
    } else {
        from_arguments(arguments)
    }
}

pub fn shell_command(
    descriptor: Descriptor,
    pin: Option<ConsentedConnection>,
) -> Result<Launch, NativeError> {
    if descriptor.kind.as_str() != "shell" {
        return Err(transport::invalid());
    }
    Ok(Launch {
        command: display_command(&owner_command(&descriptor, pin.as_ref())?)?,
    })
}

pub fn launch(
    descriptor: Descriptor,
    pin: Option<ConsentedConnection>,
    store: &mut ConnectionStore,
    count: Arc<AtomicUsize>,
    editor_id: &str,
) -> Result<Launch, NativeError> {
    if count.fetch_add(1, Ordering::AcqRel) >= 16 {
        count.fetch_sub(1, Ordering::AcqRel);
        return Err(NativeError::new(
            "session_capacity",
            "Close a terminal or editor window that Veranda opened before you open another one.",
        ));
    }
    let result = (|| {
        let mut command = if descriptor.kind.as_str() == "vscode" {
            if let Some(pin) = &pin {
                require_remote_ssh()?;
                let target = descriptor.vscode.as_ref().ok_or_else(transport::invalid)?;
                let owner_pin = pin.public_pin();
                let guest_pin = format!("veranda-guest-{editor_id} {}\n", target.host_key);
                let root = store.prepare_editor_profile(editor_id)?;
                store.write_editor_profile(
                    &root,
                    &[
                        ("owner-known-hosts", &owner_pin),
                        ("guest-known-hosts", &guest_pin),
                    ],
                )?;
                let proxy =
                    pin.proxy_command_with_pin(target.port, &root.join("owner-known-hosts"))?;
                let config = format!(
                    "Host veranda-{editor_id}\n HostName 127.0.0.1\n User {}\n Port {}\n HostKeyAlias veranda-guest-{editor_id}\n UserKnownHostsFile {}\n GlobalKnownHostsFile none\n StrictHostKeyChecking yes\n UpdateHostKeys no\n VerifyHostKeyDNS no\n BatchMode yes\n IdentityFile none\n IdentitiesOnly no\n ForwardAgent no\n ProxyCommand {}\n",
                    target.dev_user,
                    target.port,
                    ssh_config_path(&root.join("guest-known-hosts"))?,
                    display_command(&proxy)?.replace('%', "%%")
                );
                // VS Code's dedicated app-local user data keeps global SSH/Code settings untouched.
                let settings = serde_json::to_string(&serde_json::json!({"remote.SSH.configFile":root.join("ssh-config"),"remote.SSH.showLoginTerminal":false})).map_err(|_| transport::invalid())?;
                store.write_editor_profile(
                    &root,
                    &[
                        ("ssh-config", &config),
                        ("userdata/User/settings.json", &settings),
                    ],
                )?;
                open_folder(&root, editor_id, target)
            } else {
                from_arguments(
                    descriptor
                        .local_arguments
                        .as_deref()
                        .ok_or_else(transport::invalid)?,
                )?
            }
        } else {
            owner_command(&descriptor, pin.as_ref())?
        };
        let display = display_command(&command)?;
        let mut script = None;
        if descriptor.kind.as_str() != "vscode" {
            (command, script) = terminal(command, store)?;
        }
        // A Windows SSH child owns its new console. Explicit NUL handles would
        // override its keyboard and screen and immediately end an interactive shell.
        if !cfg!(windows) || descriptor.kind.as_str() == "vscode" {
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        }
        let mut child = command.spawn().map_err(|_| NativeError::new(
            "session_tool_missing", "The program for this did not start. A shell needs a terminal on this computer, and a project in the editor needs VS Code with its Remote - SSH extension."))?;
        let count = count.clone();
        thread::spawn(move || {
            let _ = child.wait();
            drop(script);
            drop(pin);
            count.fetch_sub(1, Ordering::AcqRel);
        });
        Ok(Launch { command: display })
    })();
    if result.is_err() {
        count.fetch_sub(1, Ordering::AcqRel);
    }
    result
}
fn open_folder(root: &Path, editor_id: &str, target: &CodeTarget) -> Command {
    let mut command = Command::new(code_program());
    command
        .args(["--wait", "--new-window", "--user-data-dir"])
        .arg(root.join("userdata"))
        .args(["--remote", &format!("ssh-remote+veranda-{editor_id}")])
        .arg(&target.folder_path);
    command
}
fn from_arguments(arguments: &[String]) -> Result<Command, NativeError> {
    let (program, arguments) = arguments.split_first().ok_or_else(transport::invalid)?;
    let mut command = if program == "yard" {
        Command::new(crate::engine::local()?)
    } else {
        Command::new(program)
    };
    command.args(arguments);
    Ok(command)
}
pub(crate) fn code_program() -> &'static str {
    if cfg!(windows) {
        "code.cmd"
    } else {
        "code"
    }
}
pub(crate) fn require_remote_ssh() -> Result<(), NativeError> {
    let mut command = Command::new(code_program());
    command.arg("--list-extensions");
    let extensions = ssh::bounded_output(&mut command, None).map_err(|_| {
        NativeError::new(
            "editor_unavailable",
            "Veranda could not find VS Code with its command-line tool on this computer. Install both, then try again.",
        )
    })?;
    if lists_remote_ssh(&extensions) {
        Ok(())
    } else {
        Err(NativeError::new(
            "remote_ssh_missing",
            "Install the Remote - SSH extension in VS Code, then open the project again.",
        ))
    }
}
pub(crate) fn lists_remote_ssh(extensions: &[u8]) -> bool {
    std::str::from_utf8(extensions).is_ok_and(|output| {
        output.lines().any(|line| {
            line.trim()
                .eq_ignore_ascii_case("ms-vscode-remote.remote-ssh")
        })
    })
}
/// The command that opens a terminal, and the file that it needs until it ends.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn terminal(
    command: Command,
    store: &ConnectionStore,
) -> Result<(Command, Option<SessionScript>), NativeError> {
    #[cfg(target_os = "linux")]
    {
        for (program, prefix) in [
            ("xterm", &["-e"][..]),
            ("gnome-terminal", &["--wait", "--"][..]),
            ("konsole", &["--nofork", "-e"][..]),
            ("xfce4-terminal", &["--disable-server", "-x"][..]),
        ] {
            if available(program) {
                let mut terminal = Command::new(program);
                terminal
                    .args(prefix)
                    .arg(command.get_program())
                    .args(command.get_args());
                return Ok((terminal, None));
            }
        }
        Err(NativeError::new(
            "terminal_missing",
            "Install xterm, GNOME Terminal, Konsole or XFCE Terminal on this computer, then try again.",
        ))
    }
    #[cfg(target_os = "macos")]
    {
        let script = store.write_session_script(&session_script(&command)?)?;
        let mut typed = Command::new("/bin/sh");
        typed.arg(script.path());
        let source = format!(
            "tell application \"Terminal\"\nactivate\nset sessionTab to do script {}\ndelay 1\nrepeat while busy of sessionTab\ndelay 1\nend repeat\nend tell",
            serde_json::to_string(&display_command(&typed)?).map_err(|_| transport::invalid())?
        );
        let mut terminal = Command::new("osascript");
        terminal.args(["-e", &source]);
        Ok((terminal, Some(script)))
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut command = command;
        command.creation_flags(0x00000010);
        Ok((command, None))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = command;
        Err(transport::invalid())
    }
}
/// Terminal of macOS types a command into the shell, and a terminal cuts a typed line after 1024
/// bytes. The command therefore goes into a file, and only the short start of it is typed.
/// The shell has the file open, so its first line can delete it.
#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
fn session_script(command: &Command) -> Result<String, NativeError> {
    Ok(format!(
        "rm -f -- \"$0\"\nexec {}\n",
        display_command(command)?
    ))
}
#[cfg(target_os = "linux")]
fn available(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| directory.join(program).is_file())
    })
}
pub fn display_command(command: &Command) -> Result<String, NativeError> {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|value| {
            let value = value
                .to_str()
                .filter(|value| {
                    value.len() < 16384 && !value.chars().any(|character| character.is_control())
                })
                .ok_or_else(transport::invalid)?;
            #[cfg(windows)]
            {
                Ok(format!("\"{}\"", value.replace('"', "\"\"")))
            }
            #[cfg(not(windows))]
            {
                Ok(format!("'{}'", value.replace('\'', "'\\''")))
            }
        })
        .collect::<Result<Vec<_>, NativeError>>()
        .map(|arguments| arguments.join(" "))
}
pub(crate) fn ssh_config_path(path: &Path) -> Result<String, NativeError> {
    let value = path
        .to_str()
        .filter(|value| !value.chars().any(|character| character.is_control()))
        .ok_or_else(transport::invalid)?;
    Ok(format!(
        "\"{}\"",
        value
            .replace('\\', "/")
            .replace('"', "\\\"")
            .replace('%', "%%")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(target_os = "linux")]
    fn a_long_command_reaches_a_terminal_whole() {
        let root = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let root = root.join(format!("veranda-session-{}", std::process::id()));
        let store = ConnectionStore::new(root.clone());
        let long = "a 'quoted' $word ".repeat(400);
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "printf %s \"$1\"", "sh", &long]);
        let script = store
            .write_session_script(&session_script(&command).unwrap())
            .unwrap();
        let other = store.write_session_script("").unwrap();
        assert_ne!(script.path(), other.path());
        let mut typed = Command::new("/bin/sh");
        typed.arg(script.path());
        assert!(display_command(&typed).unwrap().len() < 1024);
        let output = typed.output().unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), long);
        // It deleted itself. The other one goes although nothing ran it.
        assert!(!script.path().exists());
        let path = other.path().to_owned();
        assert!(path.exists());
        drop(other);
        assert!(!path.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn shared_launch_descriptors_bind_exact_context() {
        let current =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../contract/yard-rpc/v1");
        for kind in ["shell", "vscode"] {
            let bytes =
                std::fs::read(current.join(format!("fixtures/session-{kind}.json"))).unwrap();
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let descriptor: Descriptor = serde_json::from_value(value["result"].clone()).unwrap();
            descriptor
                .validate(kind, "default", false, Some("Demo"))
                .unwrap();
            assert!(descriptor
                .validate(kind, "another", false, Some("Demo"))
                .is_err());
        }
    }
    #[test]
    fn the_folder_is_opened_exactly_as_the_host_names_it() {
        let folder = "/projects/a\u{200c}b\u{202e}/src";
        let fixture = include_str!("../../contract/yard-rpc/v1/fixtures/session-vscode.json");
        let mut answer: serde_json::Value = serde_json::from_str(fixture).unwrap();
        answer["result"]["vscode"]["folderPath"] = serde_json::json!(folder);
        // As it comes from the host.
        let mut frame = vec![];
        crate::local_fleet::write_frame(&mut frame, &answer).unwrap();
        let answer: serde_json::Value =
            crate::local_fleet::read_frame(&mut frame.as_slice()).unwrap();
        let descriptor: Descriptor = serde_json::from_value(answer["result"].clone()).unwrap();
        descriptor
            .validate("vscode", "default", false, Some("Demo"))
            .unwrap();
        let target = descriptor.vscode.unwrap();
        let command = open_folder(Path::new("/profile"), "one", &target);
        assert_eq!(command.get_args().last().unwrap(), folder);
    }
    #[test]
    fn unknown_session_kind_and_scope_decode_but_cannot_launch() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../contract/yard-rpc/v1/fixtures/session-shell.json"
        ))
        .unwrap();
        for field in ["kind", "scope"] {
            let mut value = fixture["result"].clone();
            value[field] = serde_json::json!("future-value");
            value["futureMember"] = serde_json::json!(true);
            let descriptor: Descriptor = serde_json::from_value(value).unwrap();
            let label = if field == "kind" {
                assert!(matches!(descriptor.kind, SessionKind::Unknown(_)));
                descriptor.kind.label()
            } else {
                assert!(matches!(descriptor.scope, SessionScope::Unknown(_)));
                descriptor.scope.label()
            };
            assert_eq!(label, "unknown");
            let error = descriptor
                .validate("shell", "default", false, Some("Demo"))
                .unwrap_err();
            assert_eq!(error.code, "session_unsupported");
            assert!(error.message.contains("kind of session"));
        }
        let mut value = fixture["result"].clone();
        value["schemaVersion"] = serde_json::json!(2);
        let descriptor: Descriptor = serde_json::from_value(value).unwrap();
        assert_eq!(
            descriptor
                .validate("shell", "default", false, Some("Demo"))
                .unwrap_err()
                .code,
            "invalid_response"
        );
    }
    #[test]
    fn unknown_desktop_authentication_decodes_without_authorizing_a_launch() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../contract/yard-rpc/v1/fixtures/session-vscode.json"
        ))
        .unwrap();
        let mut value = fixture["result"].clone();
        value["vscode"]["remoteAuthentication"] = serde_json::json!("future-authentication");
        let descriptor: Descriptor = serde_json::from_value(value).unwrap();
        let authentication = &descriptor.vscode.as_ref().unwrap().remote_authentication;
        assert_eq!(
            authentication,
            &DesktopAuthentication::Unknown("future-authentication".into())
        );
        assert_eq!(authentication.label(), "unknown");
        let error = descriptor
            .validate("vscode", "default", false, Some("Demo"))
            .unwrap_err();
        assert_eq!(error.code, "session_unsupported");
        assert!(error.message.contains("way to sign in"));
    }
    #[test]
    fn owner_arguments_cannot_request_arbitrary_execution() {
        let descriptor: Descriptor = serde_json::from_value(serde_json::json!({"schemaVersion":1,"kind":"shell","scope":"host","yardName":"default","ownerArguments":["sh","-c","anything"]})).unwrap();
        assert!(descriptor.validate("shell", "default", true, None).is_err());
    }
}
