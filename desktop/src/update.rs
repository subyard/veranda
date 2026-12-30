//! Release lookup and the daily check. Called off the main thread.
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use veranda_lib::client::product_version;
use veranda_lib::download::{Proxy, Version};
use veranda_lib::install::Failure;
use veranda_lib::update::{Offer, Releases};

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub disabled: bool,
    pub attempted: i64,
    pub checked: i64,
    pub skipped: Option<String>,
    pub pending: Option<(String, String)>,
}

impl Preferences {
    pub fn empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn due(&self, now: i64) -> bool {
        !self.disabled && (self.attempted == 0 || now.saturating_sub(self.attempted) >= 86400)
    }
}

fn running() -> Version {
    Version::parse(product_version().split(['-', '+']).next().unwrap()).unwrap()
}

fn source<'a>(proxy: &'a Proxy, cancel: &'a AtomicBool) -> Releases<'a> {
    let source = Releases::new(proxy, cancel);
    #[cfg(feature = "test-origin")]
    {
        static URL: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        if let Some(url) = URL.get_or_init(|| std::env::var("VERANDA_TEST_RELEASES").ok()) {
            return source.local(url);
        }
    }
    source
}

pub fn check(
    proxy: &Proxy,
    skipped: Option<String>,
    cancel: &AtomicBool,
) -> Result<Option<Offer>, Failure> {
    let source = source(proxy, cancel);
    let version = source.newest()?;
    if version <= running() || skipped == Some(version.to_string()) {
        return Ok(None);
    }
    offer(&source, version).map(Some)
}
pub fn again(proxy: &Proxy, version: &str) -> Result<Offer, Failure> {
    let cancel = AtomicBool::new(false);
    offer(&source(proxy, &cancel), Version::parse(version).unwrap())
}
fn offer(source: &Releases<'_>, version: Version) -> Result<Offer, Failure> {
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    source.offer(version, arch)
}

#[test]
fn even_an_offline_attempt_waits_a_day() {
    let mut prefs = Preferences::default();
    assert!(prefs.due(100));
    prefs.attempted = 100;
    assert!(!prefs.due(86499));
    assert!(prefs.due(86500));
    prefs.disabled = true;
    assert!(!prefs.due(86500));
}
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;
use veranda_lib::update::{authorization, Code, Frame};

pub const PROGRAM: &str = "/usr/bin/subyard-veranda";
const HELPER: &str = "/usr/libexec/subyard-veranda/update";
const AUTH: &str = "/usr/bin/pkexec";

pub fn fetch(
    proxy: &Proxy,
    cancel: &AtomicBool,
    offer: Offer,
    old: Option<String>,
    mut progress: impl FnMut(u64),
) -> Result<Frame, Failure> {
    source(proxy, cancel).fetch(
        offer,
        old.and_then(|s| Version::parse(&s)).unwrap_or_else(running),
        &mut |n, _| progress(n),
    )
}

pub struct ResultLine {
    pub code: Code,
    pub installed: String,
    pub detail: String,
}

pub fn install(frame: Option<Frame>, stage: impl Fn(&str)) -> ResultLine {
    let mut result = ResultLine {
        code: Code::System,
        installed: String::new(),
        detail: String::new(),
    };
    let word = if frame.is_some() {
        "install"
    } else {
        "previous"
    };
    let Ok(mut child) = Command::new(AUTH)
        .args(["--disable-internal-agent", HELPER, word])
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        result.code = Code::NoAgent;
        return result;
    };
    let stdout = child.stdout.take().unwrap();
    let input = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        if let Some(frame) = frame {
            let _ = frame.write(input);
        }
    });
    let wait = std::thread::spawn(move || child.wait_with_output());
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let fields: Vec<_> = line.split_whitespace().collect();
        match fields.as_slice() {
            ["stage", name] => stage(name),
            ["result", code, version, state] => {
                result.code =
                    serde_json::from_value(serde_json::json!(code)).unwrap_or(Code::System);
                result.installed = format!("{version} ({state})");
            }
            _ => {}
        }
    }
    let _ = writer.join();
    if let Ok(Ok(out)) = wait.join() {
        result.detail =
            String::from_utf8_lossy(&out.stderr[out.stderr.len().saturating_sub(2048)..])
                .into_owned();
        if let Some(code) = authorization(Ok(out.status)) {
            result.code = if code == Code::Unauthorized
                && result.detail.contains("No authentication agent found")
            {
                Code::NoAgent
            } else {
                code
            };
        } else if !out.status.success() && result.code == Code::Ok {
            result.code = Code::System;
        }
    }
    result
}

/// Only the replacement writes this line, once its first window is mapped.
pub fn restart(version: &str) -> bool {
    let Ok(mut child) = Command::new(PROGRAM)
        .arg("--gapplication-replace")
        .stdout(Stdio::piped())
        .spawn()
    else {
        return false;
    };
    let pipe = child.stdout.take().unwrap();
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(pipe).read_line(&mut line);
        let _ = send.send(line);
    });
    if recv
        .recv_timeout(Duration::from_secs(30))
        .is_ok_and(|line| line == format!("started {version}\n"))
    {
        return true;
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

pub fn installed(version: &str) -> bool {
    Command::new("/usr/bin/dpkg-query")
        .env_clear()
        .args(["-W", "-f=${Version} ${db:Status-Status}", "subyard-veranda"])
        .output()
        .is_ok_and(|out| {
            out.status.success() && out.stdout == format!("{version} installed").as_bytes()
        })
}

impl ResultLine {
    pub fn unchanged(&self) -> bool {
        if self.installed.is_empty() {
            return matches!(
                self.code,
                Code::Dismissed | Code::Unauthorized | Code::NoAgent
            );
        }
        self.code != Code::Interrupted
            && self.installed == format!("{} (installed)", product_version())
    }
    pub fn reason(&self, previous: bool) -> String {
        let running = format!("Veranda {} keeps running.", product_version());
        match self.code {
            Code::Backup if previous => {
                "The previous version is no longer on this computer.".into()
            }
            Code::NoAgent => "No program can ask for the administrator password.".into(),
            Code::Busy => "The system installs other software. Try again.".into(),
            Code::CannotCheck => "This Veranda cannot check the new release.".into(),
            Code::NotNewer => "This version or a newer one is already installed.".into(),
            Code::NotOriginal | Code::Input => "This is not the original release.".into(),
            Code::Backup => "Could not save the current version. Nothing was installed.".into(),
            Code::Dismissed | Code::Unauthorized if previous => "Veranda was not put back.".into(),
            Code::Dismissed | Code::Unauthorized => format!("Nothing was installed. {running}"),
            _ => {
                let what = if previous && self.code == Code::Space {
                    "Veranda was not put back. Not enough space in /var/cache or on the system disk."
                } else if previous {
                    "Veranda was not put back."
                } else if self.code == Code::Space {
                    "Not enough space in /var/cache or on the system disk."
                } else {
                    "The installation did not finish."
                };
                let status = match self.installed.split_once(' ') {
                    _ if !previous && self.unchanged() => running,
                    Some((v, "(installed)")) => format!("Veranda {v} is installed."),
                    Some((v, _)) if v != "-" => format!("Veranda {v} is not fully installed."),
                    _ => "The installed version is unknown.".into(),
                };
                format!(
                    "{what} {status}\n{}",
                    veranda_lib::words::visible(&self.detail)
                )
                .trim_end()
                .into()
            }
        }
    }
}

#[test]
fn the_reason_depends_on_what_was_attempted() {
    use Code::*;
    for (code, previous, part) in [
        (Dismissed, false, "Nothing was installed"),
        (Unauthorized, true, "not put back"),
        (Backup, false, "save the current"),
        (Backup, true, "no longer"),
        (NotNewer, false, "already installed"),
        (NoAgent, false, "administrator password"),
        (Busy, false, "other software"),
        (Space, false, "/var/cache"),
        (System, false, "did not finish"),
        (Space, true, "/var/cache"),
        (System, true, "is installed"),
        (Interrupted, false, "did not finish"),
        (NotOriginal, false, "original release"),
        (CannotCheck, false, "cannot check"),
    ] {
        let mut line = ResultLine {
            code,
            installed: String::new(),
            detail: String::new(),
        };
        assert_eq!(
            line.unchanged(),
            matches!(code, Dismissed | Unauthorized | NoAgent)
        );
        line.installed = format!("{} (installed)", product_version());
        line.detail = "package output".into();
        let message = line.reason(previous);
        if previous && matches!(code, Space | System) {
            assert!(
                message.starts_with("Veranda was not put back.")
                    && message.ends_with("package output")
            );
        }
        assert!(
            message.contains(part) && !message.contains("(installed)"),
            "{message}"
        );
    }
}

pub fn restore(
    copy: &veranda_lib::connections::BeforeRestart,
    root: std::path::PathBuf,
    failed: &str,
    old: &str,
) -> Result<(), veranda_lib::local_fleet::NativeError> {
    use crate::state::AppState;
    copy.restore()?;
    let store = veranda_lib::connections::ConnectionStore::new(root);
    let bytes = store.desktop_document()?;
    let mut state = AppState::decode(&bytes)?;
    state.update.skipped = Some(failed.into());
    state.update.pending = Some((failed.into(), old.into()));
    store.save_desktop_document(&bytes, &state.encode()?)
}

#[cfg(target_os = "linux")]
pub fn packaged() -> bool {
    use std::os::unix::fs::MetadataExt;
    std::env::current_exe().is_ok_and(|path| path == std::path::Path::new(PROGRAM))
        && [
            (PROGRAM, 0o111),
            (AUTH, 0o4111),
            (HELPER, 0o111),
            (
                "/usr/share/polkit-1/actions/org.subyard.Veranda.policy",
                0o444,
            ),
        ]
        .iter()
        .all(|(path, bits)| {
            std::fs::symlink_metadata(path).is_ok_and(|m| {
                m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0 && m.mode() & bits == *bits
            })
        })
}
#[cfg(not(target_os = "linux"))]
pub fn packaged() -> bool {
    false
}

#[test]
fn the_test_executable_cannot_install_updates() {
    assert!(!packaged());
}
