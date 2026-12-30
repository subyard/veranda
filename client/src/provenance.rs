//! Which files are the original release: the only user of the signature library.
//!
//! The build provenance is one signed statement about every file of a release. It is accepted only from
//! the release workflow of the selected repository. The roots of trust are compiled into the library.
use serde_json::Value;
use sigstore_verify::crypto::CertificateInfo;
use sigstore_verify::trust_root::{TrustedRoot, SIGSTORE_PRODUCTION_TRUSTED_ROOT};
use sigstore_verify::types::{Bundle, Sha256Hash, SignatureContent};
use sigstore_verify::{
    CertificateError, Error, TransparencyLogError, VerificationPolicy, Verifier,
};
use std::collections::BTreeMap;

const ISSUER: &str = "https://token.actions.githubusercontent.com";
use crate::download::Version;

pub(crate) struct Origin {
    repository: &'static str,
    id: &'static str,
    tagged: bool,
}
pub(crate) const SUBYARD: Origin = Origin {
    repository: "https://github.com/subyard/subyard",
    id: "1274849155",
    tagged: false,
};
pub(crate) const VERANDA: Origin = Origin {
    repository: "https://github.com/subyard/veranda",
    id: "1460617497",
    tagged: true,
};
const OWNER_ID: &str = "309112661";
const WORKFLOW: &str = ".github/workflows/release.yml";
const RUNNER: &str = "github-hosted";
const BUNDLE: &str = "application/vnd.dev.sigstore.bundle.v0.3+json";
const PREDICATE: &str = "https://slsa.dev/provenance/v1";

/// The detail is for diagnostics, never a text for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Signature, repository, workflow, version or file is wrong.
    NotOriginal(String),
    /// A key or a form that this Veranda does not know yet.
    CannotCheck(String),
}

/// The signed SHA-256 of each file of one release.
#[derive(Debug)]
pub(crate) struct Digests(BTreeMap<String, String>);
impl Digests {
    #[cfg(test)]
    pub(crate) fn unsigned(files: &[(&str, &[u8])]) -> Self {
        let digest = |(name, bytes): &(&str, &[u8])| (name.to_string(), sha256(bytes));
        Self(files.iter().map(digest).collect())
    }
    pub(crate) fn of(&self, file: &str) -> Result<&str, Refused> {
        self.0
            .get(file)
            .map(String::as_str)
            .ok_or_else(|| Refused::NotOriginal(format!("{file} is not part of the release")))
    }
    pub(crate) fn check(&self, file: &str, bytes: &[u8]) -> Result<(), Refused> {
        if self.of(file)? == sha256(bytes) {
            Ok(())
        } else {
            Err(Refused::NotOriginal(format!("{file} was changed")))
        }
    }
}

/// Finds the build provenance in GitHub's list of the attestations for `digest`.
pub(crate) fn release(answer: &[u8], archive: &str, digest: &str) -> Result<Digests, Refused> {
    let answer: Value = serde_json::from_slice(answer).map_err(not_original)?;
    let mut refused = Refused::NotOriginal("no build provenance".into());
    for attestation in answer["attestations"].as_array().into_iter().flatten() {
        // GitHub adds its own statement about a release, which has another authority.
        if predicate(&attestation["bundle"]).is_some_and(|kind| kind != PREDICATE) {
            continue;
        }
        match archive_digests(&attestation["bundle"], archive, digest) {
            Ok(digests) => return Ok(digests),
            Err(error) => refused = error,
        }
    }
    Err(refused)
}

/// What an attestation claims to be, before anything about it is verified.
fn predicate(bundle: &Value) -> Option<String> {
    let bundle = Bundle::from_json(&bundle.to_string()).ok()?;
    let SignatureContent::DsseEnvelope(envelope) = &bundle.content else {
        return None;
    };
    let statement: Value = serde_json::from_slice(envelope.payload.as_bytes()).ok()?;
    statement["predicateType"].as_str().map(str::to_owned)
}

/// The lowercase hexadecimal SHA-256.
pub(crate) fn sha256(bytes: &[u8]) -> String {
    sigstore_verify::crypto::sha256(bytes).to_hex()
}

/// `archive` names the version; `digest` is what the caller believes its SHA-256 to be.
fn archive_digests(bundle: &Value, archive: &str, digest: &str) -> Result<Digests, Refused> {
    let (_, digests) = verify(bundle, digest, &SUBYARD)?;
    if digests.of(archive)? != digest {
        return Err(Refused::NotOriginal(format!(
            "another digest for {archive}"
        )));
    }
    Ok(digests)
}

pub(crate) fn verify(
    bundle: &Value,
    digest: &str,
    origin: &Origin,
) -> Result<(Option<Version>, Digests), Refused> {
    verify_with(bundle, digest, origin, SIGSTORE_PRODUCTION_TRUSTED_ROOT)
}

fn verify_with(
    bundle: &Value,
    digest: &str,
    origin: &Origin,
    root: &str,
) -> Result<(Option<Version>, Digests), Refused> {
    if bundle["mediaType"] != BUNDLE {
        return Err(Refused::CannotCheck(format!(
            "bundle form {}",
            bundle["mediaType"]
        )));
    }
    let root =
        TrustedRoot::from_json(root).map_err(|error| Refused::CannotCheck(error.to_string()))?;
    let bundle = Bundle::from_json(&bundle.to_string()).map_err(not_original)?;
    let hash = Sha256Hash::from_hex(digest).map_err(not_original)?;
    // The library checks the signature, the certificate and its log entry at the time of signing, and that
    // the statement names this digest. The signer is ours to check, because the branch name varies.
    let policy = VerificationPolicy::any_identity();
    let result = Verifier::new(&root)
        .and_then(|verifier| verifier.verify(hash, &bundle, &policy))
        .map_err(refused)?;
    let certificate = result
        .certificate()
        .ok_or_else(|| Refused::NotOriginal("no certificate".into()))?;
    Ok((release_workflow(certificate, origin)?, statement(&bundle)?))
}

/// The numbers stay when a repository or its owner is renamed and another one takes the name.
fn release_workflow(
    certificate: &CertificateInfo,
    origin: &Origin,
) -> Result<Option<Version>, Refused> {
    let claims = &certificate.ci_claims;
    let branch = claims.source_repository_ref.as_deref().unwrap_or_default();
    let signer = format!("{}/{WORKFLOW}@{branch}", origin.repository);
    let identity = certificate.identity.as_ref().map(|name| name.as_str());
    for (name, found, expected) in [
        ("issuer", certificate.issuer.as_deref(), ISSUER),
        (
            "repository",
            claims.source_repository_uri.as_deref(),
            origin.repository,
        ),
        (
            "repository ID",
            claims.source_repository_identifier.as_deref(),
            origin.id,
        ),
        (
            "owner ID",
            claims.source_repository_owner_identifier.as_deref(),
            OWNER_ID,
        ),
        ("runner", claims.runner_environment.as_deref(), RUNNER),
        ("workflow", claims.build_signer_uri.as_deref(), &signer),
        ("identity", identity, &signer),
    ] {
        if found != Some(expected) {
            return Err(Refused::NotOriginal(format!("{name} {found:?}")));
        }
    }
    if origin.tagged {
        return tag(branch).map(Some);
    }
    if branch != "refs/heads/master"
        && !branch
            .strip_prefix("refs/heads/release/")
            .is_some_and(|name| !name.is_empty())
    {
        return Err(Refused::NotOriginal(format!("branch {branch}")));
    }
    Ok(None)
}

fn tag(branch: &str) -> Result<Version, Refused> {
    branch
        .strip_prefix("refs/tags/v")
        .and_then(Version::parse)
        .ok_or_else(|| Refused::NotOriginal(format!("tag {branch}")))
}

/// Reads the signed text; call it only after its signature was verified.
fn statement(bundle: &Bundle) -> Result<Digests, Refused> {
    let SignatureContent::DsseEnvelope(envelope) = &bundle.content else {
        return Err(Refused::NotOriginal("no signed statement".into()));
    };
    let statement: Value =
        serde_json::from_slice(envelope.payload.as_bytes()).map_err(not_original)?;
    subjects(&statement)
}

fn subjects(statement: &Value) -> Result<Digests, Refused> {
    if statement["predicateType"] != PREDICATE {
        return Err(Refused::NotOriginal(format!(
            "statement {}",
            statement["predicateType"]
        )));
    }
    let mut digests = BTreeMap::new();
    for subject in statement["subject"].as_array().into_iter().flatten() {
        let (Some(name), Some(digest)) = (
            subject["name"].as_str(),
            subject["digest"]["sha256"].as_str(),
        ) else {
            continue;
        };
        if digests
            .insert(name.to_owned(), digest.to_owned())
            .is_some_and(|other| other != digest)
        {
            return Err(Refused::NotOriginal(format!("two digests for {name}")));
        }
    }
    Ok(Digests(digests))
}

fn refused(error: Error) -> Refused {
    match error {
        Error::UnsupportedBundle(_)
        | Error::Certificate(
            CertificateError::NoValidAuthority { .. } | CertificateError::ChainInvalid(_),
        )
        | Error::TransparencyLog(
            TransparencyLogError::UnknownLog { .. } | TransparencyLogError::LogKeyNotValidAt { .. },
        ) => Refused::CannotCheck(error.to_string()),
        _ => not_original(error),
    }
}
fn not_original(error: impl std::fmt::Display) -> Refused {
    Refused::NotOriginal(error.to_string())
}

/// Return only a tagged build of Veranda. The disposable fixture supplies the tag
/// and statement directly, keeping subject and version checks in the normal path.
pub(crate) fn veranda(bytes: &[u8], digest: &str) -> Result<(Version, Digests), Refused> {
    let bundle: Value = serde_json::from_slice(bytes).map_err(not_original)?;
    #[cfg(feature = "test-origin")]
    if let Some(reference) = bundle["VERANDA_UNSIGNED_TEST_ORIGIN"].as_str() {
        return Ok((tag(reference)?, subjects(&bundle)?));
    }
    let (version, files) = verify(&bundle, digest, &VERANDA)?;
    Ok((version.ok_or_else(|| not_original("missing tag"))?, files))
}

#[cfg(test)]
#[path = "provenance_tests.rs"]
mod provenance_tests;
