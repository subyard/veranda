//! Installs and updates Subyard by one fixed action, on this computer and on a server.
//!
//! `Client::review_installation` changes nothing and gives a `Review`. `Client::install` takes that
//! review and carries out exactly what it shows. Both block, so they run off the UI thread.
use crate::child::{self, Input};
use crate::client::Client;
use crate::connections::ConsentedConnection;
use crate::download::{self, Arch, Proxy, Release, Source, Version, INSTALLER};
use crate::local_fleet::NativeError;
use crate::provenance::{sha256, Refused};
use crate::ssh::{InstallStep, INSTALL_END};
use serde::Deserialize;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
/// Delivery included. The installation itself goes on after it.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const REPORT_LIMIT: usize = 64 * 1024;
const TEXT_LIMIT: usize = 500;
const LIST_LIMIT: usize = 32;
const DETAIL_LINES: usize = 20;
/// The only sign of it: the exit code is that of every error. It chooses a text and nothing else.
const NO_TERMINAL: &str = "authorization is required for root steps in update";
const BEGUN: &[u8] = b"installing\n";
/// `sshd` and `ssh` use it for their own failures.
const SSH_FAILED: i32 = 255;

/// Where to install. The window has no other say in what is done.
#[derive(Clone, Copy, Debug)]
pub enum Target<'a> {
    ThisComputer,
    Saved(&'a str),
    /// A server that is not saved, because it has no Subyard yet: an assessment of its key, with
    /// the fingerprint that the user accepted.
    New {
        assessment: &'a str,
        fingerprint: &'a str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Looking,
    Downloading {
        received: u64,
        size: Option<u64>,
    },
    Delivering,
    /// The only stage that changes the computer. It goes on when Veranda stops waiting.
    Installing,
}

/// Why GitHub gave no release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Name,
    Connection,
    Proxy,
    Certificate,
    Slow,
    /// The file is not there.
    Missing,
    /// Something else answered than expected.
    Answer,
    /// `curl` did not start.
    Tool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Cancelled,
    Unreachable(Cause),
    /// GitHub answers no more requests from this network, until this Unix time if it said so.
    Limited {
        until: Option<u64>,
    },
    /// The newest release is older than the first one that Veranda can install.
    NoRelease,
    /// The download is not the original release. The text is for diagnostics.
    NotOriginal(String),
    /// Signed in a way that this Veranda does not know. The text is for diagnostics.
    CannotCheck(String),
    /// This computer has no `curl`.
    NoCurl,
    /// SSH, or the saved connection.
    Connection(NativeError),
    /// The computer did not answer the check as expected, with its last lines.
    NoReport(Vec<String>),
    MissingTools(Vec<String>),
    Refused(Vec<Refusal>),
    /// The installed version is newer than the newest release.
    Newer(String),
    /// The installed version is too old for a direct update.
    TooOld(String),
    /// The computer is no longer as the user saw it. It needs a new review.
    Changed,
    /// The files did not arrive; nothing was installed.
    NotDelivered(Vec<String>),
    /// Another installation is running.
    Busy,
    /// The update has steps for the administrator, and the installer cannot ask for the password
    /// without a terminal. The installed version stays in use.
    NeedsAdministrator,
    /// The installer ended with an error, with its last lines.
    Installer(Vec<String>),
    /// The result is not known. Only a new review shows what was done.
    Unknown,
}

impl Failure {
    /// What the user reads. Only names and versions come from the other computer.
    pub fn message(&self) -> String {
        let text = match self {
            Self::Cancelled => "Stopped. Nothing was installed.",
            Self::Unreachable(cause) => {
                return format!(
                    "GitHub could not be reached: {}. Nothing was installed.",
                    cause.text()
                )
            }
            Self::Limited { .. } => "GitHub limits requests from this network. Try again later.",
            Self::NoRelease => "There is no newer Subyard that Veranda can install.",
            Self::NotOriginal(_) => {
                "This download is not the original Subyard release. Nothing was installed."
            }
            Self::CannotCheck(_) => "This Veranda cannot check the new release. Update Veranda.",
            Self::NoCurl => "Veranda needs the program curl on this computer.",
            Self::Connection(error) => return error.message.clone(),
            Self::NoReport(_) => {
                "The computer did not say what an installation would do. Nothing was installed."
            }
            Self::MissingTools(tools) => {
                return format!(
                    "Its administrator must first add these programs: {}.",
                    tools.join(", ")
                )
            }
            Self::Refused(refusals) => {
                let texts: Vec<_> = refusals.iter().map(Refusal::message).collect();
                return texts.join("\n");
            }
            Self::Newer(version) => {
                return format!(
                    "Subyard {version} is installed. It is newer than the newest release."
                )
            }
            Self::TooOld(version) => {
                return format!("Subyard {version} is too old for a direct update.")
            }
            Self::Changed => "The computer changed since you saw the list. Look at it again.",
            Self::NotDelivered(_) => "The files did not arrive. Nothing was installed.",
            Self::Busy => "Another installation is running there. Try again when it has ended.",
            Self::NeedsAdministrator => {
                "This update needs the administrator password. The installed version stays in use. \
                 To update, run this in a terminal on that computer: yard update"
            }
            Self::Installer(_) => {
                "The installer stopped with an error. Check again what is installed."
            }
            Self::Unknown => {
                "Veranda did not see how the installation ended. Check again what is installed."
            }
        };
        text.into()
    }

    /// Lines for a place where details are shown as they are.
    pub fn details(&self) -> Vec<String> {
        match self {
            Self::NotOriginal(detail) | Self::CannotCheck(detail) => vec![shown(detail)],
            Self::NoReport(lines) | Self::NotDelivered(lines) | Self::Installer(lines) => {
                lines.clone()
            }
            Self::Refused(refusals) => refusals
                .iter()
                .map(|refusal| refusal.text.clone())
                .collect(),
            _ => Vec::new(),
        }
    }
}
impl Cause {
    fn text(self) -> &'static str {
        match self {
            Self::Name => "its name was not found",
            Self::Connection => "the connection failed",
            Self::Proxy => "the proxy did not answer",
            Self::Certificate => "the secure connection failed",
            Self::Slow => "it did not answer in time",
            Self::Missing => "the file is not there",
            Self::Answer => "it gave an unexpected answer",
            Self::Tool => "curl did not start",
        }
    }
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::NotOriginal(detail) => Self::NotOriginal(detail),
            Refused::CannotCheck(detail) => Self::CannotCheck(detail),
        }
    }
}
impl From<NativeError> for Failure {
    fn from(error: NativeError) -> Self {
        // The registration that the user saw is gone, with its key.
        if error.code == "connection_changed" {
            return Self::Changed;
        }
        Self::Connection(error)
    }
}

/// What the installer refuses. The text comes from that computer and is only shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub text: String,
}

impl Refusal {
    fn message(&self) -> &'static str {
        match self.code.as_str() {
            "unsupported-platform" => "Subyard does not run on this kind of computer.",
            "unsafe-data-directory" | "unsafe-runtime-root" | "unsafe-release-cache" => {
                "Others may change the folders in which Subyard is installed, or they belong to somebody else."
            }
            "other-runtime" => "This account starts a different installation of Subyard.",
            "checkout-entrypoints" => "This account starts Subyard from its source folder.",
            "source-recovery-invalid" => "An earlier move from a source installation is damaged.",
            "unsupported-source" => "The installed Subyard is too old for an update.",
            _ => "The installer of Subyard refuses this computer.",
        }
    }
}

/// How the account gets administrator rights, which an update can need.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Administrator {
    Ready,
    Password,
    Unavailable,
    Unknown,
}

/// What an installation would do. It holds for this version, these files and this answer of the
/// computer, and for one installation. All its texts come from that computer and are only shown.
pub struct Review {
    place: Box<dyn Place + Send>,
    release: Release,
    arch: Arch,
    /// The SHA-256 of the answer as it was read. The installation needs the same answer again.
    answer: String,
    report: Report,
}
impl Review {
    pub fn version(&self) -> Version {
        self.release.version
    }
    /// The installed version, or none for a first installation.
    pub fn installed(&self) -> Option<&str> {
        self.report
            .existing_runtime
            .as_ref()
            .map(|runtime| &*runtime.version)
    }
    pub fn changes(&self) -> &[String] {
        &self.report.changes
    }
    /// The files that a shell reads at its start and that get lines for Subyard.
    pub fn startup_files(&self) -> &[String] {
        &self.report.paths.shell_files
    }
    pub fn administrator(&self) -> Administrator {
        match self.report.root.as_str() {
            "ready" => Administrator::Ready,
            "password" => Administrator::Password,
            "unavailable" => Administrator::Unavailable,
            _ => Administrator::Unknown,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    schema_version: u32,
    version: String,
    platform: Platform,
    paths: Paths,
    changes: Vec<String>,
    existing_runtime: Option<Runtime>,
    missing_tools: Vec<String>,
    root: String,
    refusals: Vec<RawRefusal>,
}
#[derive(Deserialize)]
struct Platform {
    os: String,
    arch: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Paths {
    shell_files: Vec<String>,
}
#[derive(Deserialize)]
struct Runtime {
    version: String,
}
#[derive(Deserialize)]
struct RawRefusal {
    code: String,
    text: String,
}

/// Starts a step on this computer or on a server.
trait Place {
    fn command(&self, step: InstallStep, version: Version) -> Result<Command, NativeError>;
    /// An `ssh` can be ended at any time, because the installation on the server does not need it.
    /// Here the command is the installation itself.
    fn is_remote(&self) -> bool {
        true
    }
}
struct ThisComputer;
impl Place for ThisComputer {
    fn command(&self, step: InstallStep, version: Version) -> Result<Command, NativeError> {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", step.script()]);
        command.args(step.words(version));
        Ok(command)
    }
    fn is_remote(&self) -> bool {
        false
    }
}
impl Place for ConsentedConnection {
    fn command(&self, step: InstallStep, version: Version) -> Result<Command, NativeError> {
        self.install_command(step, version)
    }
}

/// How to reach GitHub, and how to stop.
pub struct Context<'a> {
    pub proxy: &'a Proxy,
    /// Stops the work. Once the installation can have begun it only stops waiting for it.
    pub cancel: &'a AtomicBool,
    pub stage: &'a dyn Fn(Stage),
}
impl Context<'_> {
    fn source(&self) -> Source<'_> {
        Source {
            curl: Path::new("curl"),
            cache: download::cache(),
            proxy: self.proxy,
            cancel: self.cancel,
        }
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
}

impl Client {
    /// Finds the newest release, verifies it and asks the computer what an installation would do.
    pub fn review_installation(
        &self,
        target: Target,
        context: &Context,
    ) -> Result<Review, Failure> {
        let place: Box<dyn Place + Send> = match target {
            Target::ThisComputer if cfg!(target_os = "linux") => Box::new(ThisComputer),
            Target::ThisComputer => {
                return Err(Failure::Connection(NativeError::new(
                    "remote_only",
                    "Subyard runs on Linux. Install it on a server.",
                )))
            }
            Target::Saved(id) => {
                crate::ssh::require_agent()?;
                Box::new(self.with_store(|store| store.registered_installation(id))?)
            }
            Target::New {
                assessment,
                fingerprint,
            } => {
                crate::ssh::require_agent()?;
                Box::new(
                    self.with_store(|store| store.consented_installation(assessment, fingerprint))?,
                )
            }
        };
        review(place, &context.source(), context)
    }

    /// Installs what the review shows. After `Failure::Unknown`, review again.
    pub fn install(&self, review: Review, context: &Context) -> Result<Version, Failure> {
        install(review, &context.source(), context, INSTALL_TIMEOUT)
    }
}

fn review(
    place: Box<dyn Place + Send>,
    source: &Source,
    context: &Context,
) -> Result<Review, Failure> {
    (context.stage)(Stage::Looking);
    let version = source.newest()?;
    let release = source.open(version)?;
    let answer = check(&*place, &release, context)?;
    let report = read_report(&answer, version)?;
    let arch = admit(&report, version)?;
    Ok(Review {
        place,
        release,
        arch,
        answer: sha256(&answer),
        report,
    })
}

/// Runs the installer so that it only reports.
fn check(place: &dyn Place, release: &Release, context: &Context) -> Result<Vec<u8>, Failure> {
    let mut command = place.command(InstallStep::Check, release.version)?;
    release.digests.check(INSTALLER, &release.installer)?;
    let deadline = Instant::now() + CHECK_TIMEOUT;
    let mut answer = Vec::new();
    let mut output = |piece: &[u8]| {
        answer.extend_from_slice(piece);
        answer.len() <= REPORT_LIMIT
    };
    let input = Input {
        body: release.installer.clone(),
        end: b"",
    };
    let stop = || context.cancelled() || Instant::now() > deadline;
    let ended = child::run(&mut command, input, false, &mut output, &stop)
        .map_err(|_| Failure::Connection(no_tool()))?;
    if context.cancelled() {
        return Err(Failure::Cancelled);
    }
    match ended.code {
        Some(0) => Ok(answer),
        // `env` found no `bash`.
        Some(127) => Err(Failure::MissingTools(vec!["bash".into()])),
        Some(SSH_FAILED) => Err(ssh_failed(&ended.stderr)),
        _ => Err(Failure::NoReport(lines(&ended.stderr))),
    }
}

fn read_report(answer: &[u8], version: Version) -> Result<Report, Failure> {
    let mut report: Report = serde_json::from_slice(answer)
        .ok()
        .filter(|report: &Report| {
            report.schema_version == 1
                && report.version == version.to_string()
                && [
                    report.changes.len(),
                    report.paths.shell_files.len(),
                    report.missing_tools.len(),
                    report.refusals.len(),
                ]
                .iter()
                .all(|length| *length <= LIST_LIMIT)
        })
        .ok_or_else(|| Failure::NoReport(lines(answer)))?;
    for text in report
        .changes
        .iter_mut()
        .chain(&mut report.paths.shell_files)
        .chain(&mut report.missing_tools)
        .chain(
            report
                .refusals
                .iter_mut()
                .flat_map(|refusal| [&mut refusal.code, &mut refusal.text]),
        )
        .chain(
            report
                .existing_runtime
                .iter_mut()
                .map(|runtime| &mut runtime.version),
        )
    {
        *text = shown(text);
    }
    Ok(report)
}

/// What stands against the installation, before the user is asked.
fn admit(report: &Report, version: Version) -> Result<Arch, Failure> {
    if !report.refusals.is_empty() {
        let refusals = report.refusals.iter().map(|refusal| Refusal {
            code: refusal.code.clone(),
            text: refusal.text.clone(),
        });
        return Err(Failure::Refused(refusals.collect()));
    }
    let tool = |name: &String| {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte);
        (1..=32).contains(&name.len()) && name.bytes().all(plain)
    };
    if !report.missing_tools.iter().all(tool) {
        return Err(Failure::NoReport(report.missing_tools.clone()));
    }
    if !report.missing_tools.is_empty() {
        return Err(Failure::MissingTools(report.missing_tools.clone()));
    }
    let arch = Arch::parse(&report.platform.arch)
        .filter(|_| report.platform.os == "linux")
        .ok_or_else(|| Failure::NoReport(vec![shown(&report.platform.arch)]))?;
    if let Some(runtime) = &report.existing_runtime {
        let installed = Version::core(&runtime.version)
            .ok_or_else(|| Failure::NoReport(vec![runtime.version.clone()]))?;
        // The installer does not compare: Veranda names the version.
        if installed > version {
            return Err(Failure::Newer(runtime.version.clone()));
        }
        if installed < download::OLDEST_UPDATED {
            return Err(Failure::TooOld(runtime.version.clone()));
        }
    }
    Ok(arch)
}

fn install(
    review: Review,
    source: &Source,
    context: &Context,
    limit: Duration,
) -> Result<Version, Failure> {
    let Review {
        place,
        release,
        arch,
        answer,
        report,
    } = review;
    let update = report.existing_runtime.is_some();
    let step = InstallStep::Install { report: &answer };
    // A review that is no longer valid ends here, before the download, and again after it.
    place.command(step, release.version)?;
    let mut files = source.files(&release, arch, &mut |received, size| {
        (context.stage)(Stage::Downloading { received, size });
    })?;
    (context.stage)(Stage::Delivering);
    files.push((INSTALLER.into(), release.installer.clone()));
    let input = Input {
        body: archive(&release, &files)?,
        end: INSTALL_END,
    };
    drop(files);
    let mut command = place.command(step, release.version)?;

    let deadline = Instant::now() + limit;
    let stop = || context.cancelled() || Instant::now() > deadline;
    let left = !place.is_remote();
    let mut output = Vec::new();
    let mut begun = false;
    let mut read = |piece: &[u8]| {
        output.extend_from_slice(piece);
        if !begun && output.starts_with(BEGUN) {
            begun = true;
            (context.stage)(Stage::Installing);
        }
        output.len() <= REPORT_LIMIT
    };
    let ended = child::run(&mut command, input, left, &mut read, &stop)
        .map_err(|_| Failure::Connection(no_tool()))?;
    // "Nothing was installed" needs the word of the command, or an end mark that was never sent.
    match output.as_slice() {
        b"nothing busy\n" => return Err(Failure::Busy),
        b"nothing changed\n" => return Err(Failure::Changed),
        b"nothing incomplete\n" | b"nothing directory\n" => {
            return Err(Failure::NotDelivered(lines(&ended.stderr)))
        }
        _ => {}
    }
    match ended.code {
        _ if !ended.sent && context.cancelled() => Err(Failure::Cancelled),
        Some(SSH_FAILED) if !ended.sent => Err(ssh_failed(&ended.stderr)),
        _ if !ended.sent => Err(Failure::NotDelivered(lines(&ended.stderr))),
        Some(0) if begun => Ok(release.version),
        // The codes of the installer itself.
        Some(75) if begun => Err(Failure::Busy),
        Some(code) if begun && code < 128 => {
            if update && contains(&output, NO_TERMINAL) {
                Err(Failure::NeedsAdministrator)
            } else {
                Err(Failure::Installer(lines(&output[BEGUN.len()..])))
            }
        }
        _ => Err(Failure::Unknown),
    }
}

/// The files with their signed digests, each compared once more as it goes in.
fn archive(release: &Release, files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, Failure> {
    let size = files
        .iter()
        .map(|(_, bytes)| bytes.len() + 1024)
        .sum::<usize>();
    let mut archive = Vec::with_capacity(size + 20 * 1024);
    let mut sums = String::new();
    for (name, bytes) in files {
        release.digests.check(name, bytes)?;
        sums += &format!("{}  {name}\n", release.digests.of(name)?);
        entry(&mut archive, name, bytes);
    }
    entry(&mut archive, "SHA256SUMS", sums.as_bytes());
    // The end is two empty blocks; `tar` reads records of 20.
    archive.resize((archive.len() + 1024).next_multiple_of(10 * 1024), 0);
    Ok(archive)
}

/// A plain file that only the account can read, as a `ustar` entry.
fn entry(archive: &mut Vec<u8>, name: &str, bytes: &[u8]) {
    let mut header = [0; 512];
    let mut put =
        |at: usize, text: &str| header[at..at + text.len()].copy_from_slice(text.as_bytes());
    put(0, name);
    put(100, "0000600\0");
    put(108, "0000000\0");
    put(116, "0000000\0");
    put(124, &format!("{:011o}\0", bytes.len()));
    put(136, "00000000000\0");
    put(148, "        ");
    put(156, "0");
    put(257, "ustar\x0000");
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    archive.extend_from_slice(&header);
    archive.extend_from_slice(bytes);
    archive.resize(archive.len().next_multiple_of(512), 0);
}

fn contains(output: &[u8], text: &str) -> bool {
    String::from_utf8_lossy(output).contains(text)
}
fn ssh_failed(stderr: &[u8]) -> Failure {
    Failure::Connection(
        crate::transport::ssh_exit(SSH_FAILED, stderr).unwrap_or_else(|| {
            NativeError::new(
                "ssh_unreachable",
                "The SSH connection ended. Check the network, then try again.",
            )
        }),
    )
}
fn no_tool() -> NativeError {
    NativeError::new(
        "ssh_tool_unavailable",
        "Veranda could not start the installation. Check that the OpenSSH client is installed.",
    )
}

/// The last lines of an output, to be shown as they are.
fn lines(output: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(output);
    let lines: Vec<_> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(DETAIL_LINES)..]
        .iter()
        .map(|line| shown(line))
        .collect()
}
/// Text of another computer: short, on one line and in its written order.
fn shown(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    text.chars()
        .take(TEXT_LIMIT)
        .map(|c| if hidden(c) { '\u{fffd}' } else { c })
        .collect()
}

#[cfg(all(test, target_os = "linux"))]
#[path = "install_tests.rs"]
mod install_tests;
