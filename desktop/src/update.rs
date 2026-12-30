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

pub fn check(proxy: &Proxy, skipped: Option<String>) -> Result<Option<Offer>, Failure> {
    let cancel = AtomicBool::new(false);
    let source = source(proxy, &cancel);
    let version = source.newest()?;
    if version <= running() || skipped == Some(version.to_string()) {
        return Ok(None);
    }
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    source.offer(version, arch).map(Some)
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
    mut progress: impl FnMut(u64),
) -> Result<Frame, Failure> {
    source(proxy, cancel).fetch(offer, running(), &mut |n, _| progress(n))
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
            result.code = code;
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
