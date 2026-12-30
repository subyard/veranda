//! The files of a Subyard release: from GitHub or the cache, and only after they were verified.
//!
//! The addresses are fixed. `curl` downloads, so the system decides about certificates.
use super::*;
use std::fs;

use crate::provenance::{self, Digests, Refused};

use crate::connections::{atomic_private_replace, ensure_private_root, read_private_store_file};

const RELEASES: &str = "https://github.com/subyard/subyard/releases";
const ATTESTATIONS: &str = "https://api.github.com/repos/subyard/subyard/attestations/sha256:";
pub(crate) const INSTALLER: &str = "subyard-install.sh";
const RUNTIME_INSTALLER: &str = "subyard-install-runtime-release.sh";
const ARCHIVE_LIMIT: u64 = 64 * 1024 * 1024;
const ATTESTATION_LIMIT: u64 = 4 * 1024 * 1024;
pub(super) const FILE_LIMIT: u64 = 1024 * 1024;
/// Older engines have no direct update.
pub(crate) const OLDEST_UPDATED: Version = Version(0, 36, 0);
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
    pub(super) fn file<T>(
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

    pub(super) fn download(&self, version: Version, name: &str) -> Result<Vec<u8>, Failure> {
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
