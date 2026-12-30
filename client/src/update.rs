//! Veranda release downloads and the protocol shared with the package helper.
use crate::download::{Arch, Get, Proxy, Source, Version};
use crate::install::{Cause, Failure};
use crate::provenance::{self, sha256, Digests};
use serde::Deserialize;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

const RELEASES: &str = "https://github.com/subyard/veranda/releases";
const NOTES: u64 = 64 * 1024;
const BUNDLE: u64 = 256 * 1024;
const PACKAGE: u64 = 64 * 1024 * 1024;
const PUBLISHED: u64 = 40 * 1024 * 1024;

pub struct Releases<'a> {
    source: Source<'a>,
    base: &'a str,
}

#[derive(Debug)]
pub struct Offer {
    pub version: Version,
    pub notes: String,
    pub size: u64,
    arch: Arch,
    bundle: Vec<u8>,
}

#[derive(Deserialize)]
struct Metadata {
    schema: u32,
    version: String,
    notes: String,
    size: Sizes,
}
#[derive(Deserialize)]
struct Sizes {
    amd64: u64,
    arm64: u64,
}

fn package(version: Version, arch: Arch) -> String {
    format!("subyard-veranda_{version}_{}.deb", arch.name())
}

fn invalid() -> Failure {
    Failure::NotOriginal("Veranda release does not match".into())
}

impl<'a> Releases<'a> {
    pub fn new(proxy: &'a Proxy, cancel: &'a AtomicBool) -> Self {
        Self {
            source: Source {
                curl: Path::new("curl"),
                cache: None,
                proxy,
                cancel,
            },
            base: RELEASES,
        }
    }

    #[cfg(feature = "test-origin")]
    pub fn local(mut self, address: &'a str) -> Self {
        assert!(address.starts_with("http://127.0.0.1:"));
        self.base = address;
        self
    }

    pub fn newest(&self) -> Result<Version, Failure> {
        let (head, _) =
            self.source
                .get(&format!("{}/latest", self.base), Get::Head, &mut |_, _| {})?;
        head.location
            .unwrap_or_default()
            .to_ascii_lowercase()
            .strip_prefix(&format!("{}/tag/v", self.base))
            .and_then(Version::parse)
            .ok_or(Failure::Unreachable(Cause::Answer))
    }

    pub fn offer(&self, version: Version, architecture: &str) -> Result<Offer, Failure> {
        let arch = Arch::parse(architecture).ok_or(Failure::NoRelease)?;
        let get = |name: &str, limit| {
            let url = format!("{}/download/v{version}/{name}", self.base);
            self.source
                .get(&url, Get::Body(limit), &mut |_, _| {})
                .map(|(_, bytes)| bytes)
        };
        let bytes = get("update.json", NOTES)?;
        let bundle = get(&format!("subyard-veranda_{version}.sigstore.json"), BUNDLE)?;
        let (tag, files) = provenance::veranda(&bundle, &sha256(&bytes))?;
        files.check("update.json", &bytes)?;
        files.of(&package(version, arch))?;
        let data: Metadata = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if data.schema != 1 {
            return Err(Failure::CannotCheck(format!(
                "update schema {}",
                data.schema
            )));
        }
        let size = match arch {
            Arch::Amd64 => data.size.amd64,
            Arch::Arm64 => data.size.arm64,
        };
        if tag != version || data.version != version.to_string() || !(1..=PUBLISHED).contains(&size)
        {
            return Err(invalid());
        }
        Ok(Offer {
            version,
            notes: data.notes,
            size,
            arch,
            bundle,
        })
    }

    pub fn fetch(
        &self,
        offer: Offer,
        installed: Version,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<Frame, Failure> {
        let name = package(offer.version, offer.arch);
        let url = format!("{}/download/v{}/{name}", self.base, offer.version);
        let mut retries = 3;
        let bytes = loop {
            match self.source.get(&url, Get::Body(offer.size), progress) {
                Ok((_, bytes)) => break bytes,
                Err(Failure::Unreachable(Cause::Connection | Cause::Slow)) if retries > 0 => {
                    retries -= 1
                }
                Err(error) => return Err(error),
            }
        };
        let frame = Frame {
            bundle: offer.bundle,
            package: bytes,
        };
        if frame.package.len() as u64 != offer.size
            || frame.accept(installed, offer.arch.name())? != offer.version
        {
            return Err(invalid());
        }
        Ok(frame)
    }
}

/// Both sides hash the bytes they hold. Only a signed name derived from the
/// certificate tag and the local architecture can identify the package.
pub fn accept(
    bundle: &[u8],
    digest: &str,
    installed: Version,
    arch: &str,
) -> Result<Version, Failure> {
    let (version, files) = provenance::veranda(bundle, digest)?;
    accepted(version, &files, digest, installed, arch)
}

fn accepted(
    version: Version,
    files: &Digests,
    digest: &str,
    installed: Version,
    arch: &str,
) -> Result<Version, Failure> {
    let arch = Arch::parse(arch).ok_or_else(invalid)?;
    if files.of(&package(version, arch))? != digest {
        return Err(invalid());
    }
    if version <= installed {
        return Err(Failure::Newer(installed.to_string()));
    }
    Ok(version)
}

/// Two unsigned big-endian byte counts, bundle, package and EOF.
#[derive(Debug)]
pub struct Frame {
    bundle: Vec<u8>,
    package: Vec<u8>,
}
impl Frame {
    pub fn accept(&self, installed: Version, arch: &str) -> Result<Version, Failure> {
        accept(&self.bundle, &sha256(&self.package), installed, arch)
    }
    pub fn package(&self) -> &[u8] {
        &self.package
    }
    pub fn write(&self, mut out: impl Write) -> io::Result<()> {
        for bytes in [&self.bundle, &self.package] {
            out.write_all(&(bytes.len() as u32).to_be_bytes())?;
        }
        out.write_all(&self.bundle)?;
        out.write_all(&self.package)
    }
    pub fn read(mut input: impl Read, space: u64) -> io::Result<Self> {
        let mut length = |limit| {
            let mut count = [0; 4];
            input.read_exact(&mut count)?;
            let n = u64::from(u32::from_be_bytes(count));
            if !(1..=limit).contains(&n) {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            Ok(n)
        };
        let a = length(BUNDLE)?;
        let b = length(PACKAGE)?;
        if a + b > space {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let mut bundle = vec![0; a as usize];
        let mut package = vec![0; b as usize];
        input.read_exact(&mut bundle)?;
        input.read_exact(&mut package)?;
        if input.read(&mut [0])? != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self { bundle, package })
    }
}

/// The last stdout line is "result CODE VERSION STATE". A dash means unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    Ok,
    Busy,
    Input,
    Space,
    NotOriginal,
    CannotCheck,
    NotNewer,
    Backup,
    System,
    Interrupted,
    Dismissed,
    Unauthorized,
    NoAgent,
}

/// A missing executable and a refused request have different remedies.
/// A system without an agent may also return the generic 127.
pub fn authorization(exit: io::Result<std::process::ExitStatus>) -> Option<Code> {
    match exit {
        Err(_) => Some(Code::NoAgent),
        Ok(status) => match status.code() {
            Some(126) => Some(Code::Dismissed),
            Some(127) => Some(Code::Unauthorized),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_matching_package_is_accepted() {
        let old = Version::parse("1.2.9").unwrap();
        let new = Version::parse("1.2.10").unwrap();
        let files = Digests::unsigned(&[("subyard-veranda_1.2.10_amd64.deb", b"deb")]);
        let digest = sha256(b"deb");
        assert_eq!(accepted(new, &files, &digest, old, "amd64"), Ok(new));
        for (tag, hash, installed, arch) in [
            (new, sha256(b"changed"), old, "amd64"),
            (new, digest.clone(), old, "arm64"),
            (new, digest.clone(), old, "other"),
            (
                old,
                digest.clone(),
                Version::parse("1.0.0").unwrap(),
                "amd64",
            ),
            (new, digest.clone(), new, "amd64"),
            (
                new,
                digest.clone(),
                Version::parse("2.0.0").unwrap(),
                "amd64",
            ),
        ] {
            assert!(accepted(tag, &files, &hash, installed, arch).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn authorization_failures_are_distinct_from_helper_results() {
        use std::process::Command;
        for (exit, code) in [
            (126, Some(Code::Dismissed)),
            (127, Some(Code::Unauthorized)),
            (1, None),
        ] {
            let status = Command::new("/bin/sh")
                .args(["-c", &format!("exit {exit}")])
                .status();
            assert_eq!(authorization(status), code);
        }
        assert_eq!(
            authorization(Command::new("/no/such/agent").status()),
            Some(Code::NoAgent)
        );
    }

    #[test]
    fn one_bounded_frame_only() {
        let frame = Frame {
            bundle: vec![1],
            package: vec![2, 3],
        };
        let mut bytes = vec![];
        frame.write(&mut bytes).unwrap();
        assert_eq!(Frame::read(&bytes[..], 3).unwrap().package(), [2, 3]);
        assert_eq!(
            Frame::read(&bytes[..], 2).unwrap_err().kind(),
            io::ErrorKind::StorageFull
        );
        for n in 0..bytes.len() {
            assert!(Frame::read(&bytes[..n], 3).is_err());
        }
        bytes.push(0);
        assert!(Frame::read(&bytes[..], 3).is_err());
        for (a, b) in [(0, 1), (1, 0), (BUNDLE + 1, 1), (1, PACKAGE + 1)] {
            let header = [(a as u32).to_be_bytes(), (b as u32).to_be_bytes()].concat();
            assert_eq!(
                Frame::read(&header[..], u64::MAX).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
}

#[cfg(all(test, unix, feature = "test-origin"))]
#[test]
fn the_offer_precedes_the_package_and_binds_its_bytes() {
    use crate::transport::transport_tests::write_script;
    use serde_json::json;
    use std::fs;

    let dir = std::env::temp_dir().join(format!("veranda-offer-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let curl = dir.join("curl");
    write_script(
        &curl,
        &format!(
            r#"#!/bin/sh
cd '{}'
cat >/dev/null
for url; do :; done
echo "$url" >> requests
case "$url" in
*/latest) printf 'HTTP/2 302\r\nlocation: https://github.com/subyard/veranda/releases/tag/v1.0.0\r\n\r\nHTTP/2 200\r\n\r\n';;
*) printf 'HTTP/2 200\r\n\r\n'; cat "${{url##*/}}";;
esac
"#,
            dir.display()
        ),
    );
    let name = "subyard-veranda_1.0.0_amd64.deb";
    let notes = json!({"schema":1,"version":"1.0.0","notes":"<text>","size":{"amd64":3,"arm64":4}})
        .to_string();
    let bundle = json!({
        "VERANDA_UNSIGNED_TEST_ORIGIN":"refs/tags/v1.0.0",
        "predicateType":"https://slsa.dev/provenance/v1",
        "subject":[{"name":"update.json","digest":{"sha256":sha256(notes.as_bytes())}},
                   {"name":name,"digest":{"sha256":sha256(b"deb")}}]
    });
    fs::write(dir.join("update.json"), &notes).unwrap();
    fs::write(
        dir.join("subyard-veranda_1.0.0.sigstore.json"),
        bundle.to_string(),
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let mut releases = Releases::new(&|_| None, &cancel);
    releases.source.curl = &curl;
    let version = releases.newest().unwrap();
    let offer = releases.offer(version, "amd64").unwrap();
    assert_eq!(offer.notes, "<text>");
    assert_eq!(offer.size, 3);
    assert!(!fs::read_to_string(dir.join("requests"))
        .unwrap()
        .contains(".deb"));
    fs::write(dir.join(name), b"deb").unwrap();
    let old = Version::parse("0.9.9").unwrap();
    assert_eq!(
        releases
            .fetch(offer, old, &mut |_, _| {})
            .unwrap()
            .package(),
        b"deb"
    );
    fs::write(dir.join(name), b"bad").unwrap();
    let offer = releases.offer(version, "amd64").unwrap();
    assert!(releases.fetch(offer, old, &mut |_, _| {}).is_err());
    fs::write(dir.join("update.json"), format!("{notes} ")).unwrap();
    assert!(releases.offer(version, "amd64").is_err());
    fs::remove_dir_all(dir).unwrap();
}
