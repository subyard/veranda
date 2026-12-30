//! The files of a Subyard release: from GitHub or the cache, and only after they were verified.
//!
//! The addresses are fixed. `curl` downloads, so the system decides about certificates.
use crate::child::{self, Input};
use crate::compatibility::MINIMUM_RELEASE;
use crate::connections::{atomic_private_replace, ensure_private_root, read_private_store_file};
use crate::install::{Cause, Failure};
use crate::provenance::{self, Digests, Refused};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const RELEASES: &str = "https://github.com/subyard/subyard/releases";
const ATTESTATIONS: &str = "https://api.github.com/repos/subyard/subyard/attestations/sha256:";
pub(crate) const INSTALLER: &str = "subyard-install.sh";
const RUNTIME_INSTALLER: &str = "subyard-install-runtime-release.sh";
const ARCHIVE_LIMIT: u64 = 64 * 1024 * 1024;
const ATTESTATION_LIMIT: u64 = 4 * 1024 * 1024;
const FILE_LIMIT: u64 = 1024 * 1024;
const HEAD_LIMIT: usize = 64 * 1024;

/// A stable release. Only the numbers decide which of two is newer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64, u64, u64);
/// Older engines have no direct update.
pub(crate) const OLDEST_UPDATED: Version = Version(0, 36, 0);
impl Version {
    pub(crate) fn minimum_supported() -> Self {
        Self::parse(MINIMUM_RELEASE).expect("minimum supported release is a stable version")
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut numbers = text.split('.').map(|part| {
            let plain = !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part == "0" || !part.starts_with('0'));
            plain.then(|| part.parse().ok()).flatten()
        });
        let version = Self(numbers.next()??, numbers.next()??, numbers.next()??);
        numbers.next().is_none().then_some(version)
    }
    /// The numbers of an installed version, which may be a build such as `0.43.0-dev+1`.
    pub(crate) fn core(text: &str) -> Option<Self> {
        let form = text.len() <= 64 && crate::transport::version(text);
        Self::parse(text.split(['-', '+']).next().filter(|_| form)?)
    }
}
impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// A processor for which Subyard is released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arch {
    Amd64,
    Arm64,
}
impl Arch {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "amd64" => Some(Self::Amd64),
            "arm64" => Some(Self::Arm64),
            _ => None,
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Amd64 => "amd64",
            Self::Arm64 => "arm64",
        }
    }
}
pub(crate) fn archive(version: Version, arch: Arch) -> String {
    format!("subyard-{version}-linux-{}.tar.gz", arch.name())
}
/// What the installer reads, besides itself.
pub(crate) fn files(version: Version, arch: Arch) -> [String; 6] {
    let archive = archive(version, arch);
    [
        format!("{archive}.sha256"),
        format!("{archive}.manifest.json"),
        format!("{archive}.provenance.json"),
        RUNTIME_INSTALLER.into(),
        format!("{RUNTIME_INSTALLER}.sha256"),
        archive,
    ]
}

/// A release whose statement was verified, with its installer.
pub(crate) struct Release {
    pub version: Version,
    pub digests: Digests,
    pub installer: Vec<u8>,
}

/// Finds the proxy of the desktop for an address, for example `http://proxy.example:3128`.
pub type Proxy = dyn Fn(&str) -> Option<String> + Send + Sync;

pub(crate) struct Source<'a> {
    pub curl: &'a Path,
    pub cache: Option<PathBuf>,
    pub proxy: &'a Proxy,
    pub cancel: &'a AtomicBool,
}

/// `~/.cache/veranda/subyard`. Without one every file is downloaded again.
pub(crate) fn cache() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".cache")))?;
    let _ = fs::create_dir(&base);
    // The user may have moved it with a link; below it none is followed.
    Some(fs::canonicalize(base).ok()?.join("veranda/subyard"))
}

impl Source<'_> {
    /// The newest release, from the redirect that the release page answers with.
    pub(crate) fn newest(&self) -> Result<Version, Failure> {
        let (head, _) = self.get(&format!("{RELEASES}/latest"), Get::Head, &mut |_, _| ())?;
        let page = head.location.unwrap_or_default().to_ascii_lowercase();
        let version = page
            .strip_prefix(&format!("{RELEASES}/tag/v"))
            .and_then(Version::parse)
            .ok_or(Failure::Unreachable(Cause::Answer))?;
        if version < Version::minimum_supported() {
            return Err(Failure::NoRelease);
        }
        Ok(version)
    }

    /// One statement covers every file, so the archive of one processor finds it.
    pub(crate) fn open(&self, version: Version) -> Result<Release, Failure> {
        let archive = archive(version, Arch::Amd64);
        let name = format!("{archive}.sha256");
        let hint = self.download(version, &name)?;
        // Not verified yet: a wrong digest finds no statement about this archive.
        let digest = std::str::from_utf8(&hint)
            .ok()
            .and_then(|text| text.strip_suffix(&format!("  {archive}\n")))
            .filter(|digest| digest.len() == 64 && digest.bytes().all(hexadecimal))
            .ok_or_else(|| Refused::NotOriginal(format!("form of {name}")))?;
        let (_, digests) = self.file(
            version,
            "attestations.json",
            ATTESTATION_LIMIT,
            || {
                let address = format!("{ATTESTATIONS}{digest}");
                match self.get(&address, Get::Body(ATTESTATION_LIMIT), &mut |_, _| ()) {
                    Ok((_, answer)) => Ok(answer),
                    Err(Failure::Unreachable(Cause::Missing)) => {
                        Err(Refused::NotOriginal("no attestation".into()).into())
                    }
                    Err(error) => Err(error),
                }
            },
            |answer| provenance::release(answer, &archive, digest),
        )?;
        let installer = self.attested(version, INSTALLER, &digests, &mut |_, _| ())?;
        Ok(Release {
            version,
            digests,
            installer,
        })
    }

    /// The other files for this processor. `progress` gets the bytes of the archive and its size.
    pub(crate) fn files(
        &self,
        release: &Release,
        arch: Arch,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Vec<(String, Vec<u8>)>, Failure> {
        let mut result = Vec::new();
        for name in files(release.version, arch) {
            let large = name.ends_with(".tar.gz");
            let mut silent = |_, _| ();
            let progress = if large { &mut *progress } else { &mut silent };
            let bytes = self.attested(release.version, &name, &release.digests, progress)?;
            result.push((name, bytes));
        }
        Ok(result)
    }

    fn attested(
        &self,
        version: Version,
        name: &str,
        digests: &Digests,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, Failure> {
        let limit = limit(name);
        let get = || self.download_with(version, name, progress);
        self.file(version, name, limit, get, |bytes| {
            digests.check(name, bytes)
        })
        .map(|(bytes, ())| bytes)
    }

    /// The cache holds only verified files, and each is verified again when it is read. The names in
    /// it have no version, so the next release replaces them and nothing is ever deleted.
    fn file<T>(
        &self,
        version: Version,
        name: &str,
        limit: u64,
        get: impl FnOnce() -> Result<Vec<u8>, Failure>,
        check: impl Fn(&[u8]) -> Result<T, Refused>,
    ) -> Result<(Vec<u8>, T), Failure> {
        let slot = name.replace(&version.to_string(), "release");
        if let Some(cache) = &self.cache {
            if let Ok(bytes) = read_private_store_file(cache, &slot, limit) {
                if let Ok(result) = check(&bytes) {
                    return Ok((bytes, result));
                }
            }
        }
        let bytes = get()?;
        let result = check(&bytes)?;
        if let Some(cache) = &self.cache {
            // A full or unsafe cache only costs the next download.
            let _ = ensure_private_root(cache)
                .and_then(|()| atomic_private_replace(&cache.join(slot), &bytes));
        }
        Ok((bytes, result))
    }

    fn download(&self, version: Version, name: &str) -> Result<Vec<u8>, Failure> {
        self.download_with(version, name, &mut |_, _| ())
    }
    fn download_with(
        &self,
        version: Version,
        name: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, Failure> {
        let address = format!("{RELEASES}/download/v{version}/{name}");
        self.get(&address, Get::Body(limit(name)), progress)
            .map(|(_, body)| body)
    }

    pub(crate) fn get(
        &self,
        address: &str,
        get: Get,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(Head, Vec<u8>), Failure> {
        let limit = match get {
            Get::Head => 0,
            Get::Body(limit) => limit,
        };
        // A proxy address can hold a password, so it is not an argument.
        let settings = proxy_setting((self.proxy)(address))?;
        let mut command = Command::new(self.curl);
        command.args(arguments(get));
        #[cfg(feature = "test-origin")]
        if address.starts_with("http://127.0.0.1:") {
            command.args(["--proto", "=http"]);
        }
        command.arg("--").arg(address);
        command.env("LC_ALL", "C");
        let (mut head, mut start, mut body, mut excess) = (None, Vec::new(), Vec::new(), false);
        let mut output = |piece: &[u8]| {
            if head.is_none() {
                start.extend_from_slice(piece);
                if matches!(get, Get::Body(_)) {
                    head = answer_head(&mut start);
                }
                if head.is_some() {
                    body = std::mem::take(&mut start);
                }
                excess = start.len() > HEAD_LIMIT;
            } else {
                body.extend_from_slice(piece);
            }
            excess |= body.len() as u64 > limit;
            if let Some(Head {
                status: 200,
                length,
                ..
            }) = &head
            {
                progress(body.len() as u64, length.filter(|length| *length <= limit));
            }
            !excess
        };
        let input = Input {
            body: settings.into_bytes(),
            end: b"",
        };
        let ended = child::run(&mut command, input, false, &mut output, &|| {
            self.cancelled()
        })
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Failure::NoCurl,
            _ => Failure::Unreachable(Cause::Tool),
        })?;
        if self.cancelled() {
            return Err(Failure::Cancelled);
        }
        if matches!(get, Get::Head) {
            head = last_head(&start);
        }
        if let Some(until) = head.as_ref().and_then(Head::limited) {
            return Err(Failure::Limited { until });
        }
        match (ended.code, head) {
            (_, Some(Head { status: 404, .. })) => Err(Failure::Unreachable(Cause::Missing)),
            (Some(0), Some(head)) if matches!(get, Get::Head) || head.status == 200 => {
                Ok((head, body))
            }
            (code, _) => Err(Failure::Unreachable(cause(code))),
        }
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Get {
    /// The headers of every answer on the way.
    Head,
    Body(u64),
}

fn arguments(get: Get) -> Vec<String> {
    let mut words: Vec<String> =
        "--disable --fail --silent --show-error --location --max-redirs 5 \
        --proto =https --proto-redir =https --tlsv1.2 --connect-timeout 20 --speed-limit 1024 \
        --speed-time 30 --user-agent Veranda --suppress-connect-headers --config -"
            .split_whitespace()
            .map(str::to_owned)
            .collect();
    match get {
        Get::Head => words.push("--head".into()),
        Get::Body(limit) => {
            words.extend([
                "--include".into(),
                "--max-filesize".into(),
                limit.to_string(),
            ]);
        }
    }
    words
}

/// An answer of the desktop counts alone. Without one `curl` reads its environment.
fn proxy_setting(proxy: Option<String>) -> Result<String, Failure> {
    let Some(proxy) = proxy else {
        return Ok(String::new());
    };
    if proxy == "direct://" {
        return Ok("noproxy = \"*\"\n".into());
    }
    let known = [
        "http://",
        "https://",
        "socks://",
        "socks4://",
        "socks4a://",
        "socks5://",
        "socks5h://",
    ];
    if !known.iter().any(|scheme| proxy.starts_with(scheme)) || proxy.chars().any(char::is_control)
    {
        return Err(Failure::Unreachable(Cause::Proxy));
    }
    let proxy = proxy.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!("noproxy = \"\"\nproxy = \"{proxy}\"\n"))
}

fn limit(name: &str) -> u64 {
    if name.ends_with(".tar.gz") {
        ARCHIVE_LIMIT
    } else {
        FILE_LIMIT
    }
}
fn hexadecimal(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

#[derive(Debug, Default)]
pub(crate) struct Head {
    status: u16,
    length: Option<u64>,
    pub(crate) location: Option<String>,
    remaining: Option<String>,
    reset: Option<u64>,
    retry_after: Option<u64>,
}
impl Head {
    /// GitHub's limit of requests, with the time when it ends.
    fn limited(&self) -> Option<Option<u64>> {
        let refused = self.remaining.as_deref() == Some("0") || self.retry_after.is_some();
        if self.status != 429 && !(self.status == 403 && refused) {
            return None;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_secs());
        Some(
            self.retry_after
                .map(|wait| now.saturating_add(wait))
                .or(self.reset),
        )
    }
}

/// Takes the headers of the final answer from the start of the output, once they are complete, and
/// drops those of the redirects before it.
fn answer_head(bytes: &mut Vec<u8>) -> Option<Head> {
    loop {
        let end = bytes.windows(4).position(|four| four == b"\r\n\r\n")? + 4;
        let head = parse_head(&String::from_utf8_lossy(&bytes[..end]));
        bytes.drain(..end);
        if (200..300).contains(&head.status) || head.status >= 400 {
            return Some(head);
        }
    }
}
/// The final answer of a request without a body, with the last redirect on the way to it.
fn last_head(bytes: &[u8]) -> Option<Head> {
    let text = String::from_utf8_lossy(bytes);
    let mut heads = text
        .split("\r\n\r\n")
        .filter(|block| !block.is_empty())
        .map(parse_head);
    let mut last = heads.next()?;
    for head in heads {
        let before = last.location.take();
        last = head;
        last.location = last.location.or(before);
    }
    Some(last)
}
fn parse_head(block: &str) -> Head {
    let mut lines = block.lines();
    let mut head = Head {
        status: lines
            .next()
            .filter(|line| line.starts_with("HTTP/"))
            .and_then(|line| line.split(' ').nth(1)?.parse().ok())
            .unwrap_or_default(),
        ..Head::default()
    };
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => head.length = value.parse().ok(),
            "location" => head.location = Some(value.into()),
            "x-ratelimit-remaining" => head.remaining = Some(value.into()),
            "x-ratelimit-reset" => head.reset = value.parse().ok(),
            "retry-after" => head.retry_after = value.parse().ok(),
            _ => {}
        }
    }
    head
}

fn cause(code: Option<i32>) -> Cause {
    match code {
        Some(5 | 97) => Cause::Proxy,
        Some(6) => Cause::Name,
        Some(7) => Cause::Connection,
        Some(28) => Cause::Slow,
        Some(35 | 51 | 53 | 54 | 58 | 59 | 60 | 66 | 77 | 80 | 82 | 83 | 90 | 91) => {
            Cause::Certificate
        }
        Some(16 | 18 | 52 | 55 | 56 | 92 | 95) => Cause::Connection,
        _ => Cause::Answer,
    }
}

#[cfg(all(test, unix))]
#[path = "download_tests.rs"]
mod download_tests;
