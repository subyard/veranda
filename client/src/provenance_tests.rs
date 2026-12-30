//! Genuine public attestations, and copies of them with one thing changed.
use super::*;
use serde_json::json;
use sigstore_verify::crypto::{parse_certificate_info, SubjectAltName};
use sigstore_verify::types::PayloadBytes;

const ARCHIVE: &str = "subyard-0.43.0-linux-amd64.tar.gz";
const DIGEST: &str = "c1eb3c3cb0e96335576040c813f7b94817c1b9a1f5968eae694e639aa5fe5c8b";

fn genuine() -> Value {
    serde_json::from_str(include_str!(
        "fixtures/provenance/subyard-0.43.0-build.json"
    ))
    .unwrap()
}
fn changed(change: impl FnOnce(&mut Value)) -> Result<Digests, Refused> {
    let mut bundle = genuine();
    change(&mut bundle);
    archive_digests(&bundle, ARCHIVE, DIGEST)
}
#[track_caller]
fn not_original(result: Result<Digests, Refused>, reason: &str) {
    match result {
        Err(Refused::NotOriginal(detail)) => assert!(detail.contains(reason), "{detail}"),
        other => panic!("{other:?}"),
    }
}
#[track_caller]
fn cannot_check(result: Result<Digests, Refused>, reason: &str) {
    match result {
        Err(Refused::CannotCheck(detail)) => assert!(detail.contains(reason), "{detail}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_real_release_gives_the_digest_of_every_file() {
    let digests = archive_digests(&genuine(), ARCHIVE, DIGEST).unwrap();
    assert_eq!(digests.of(ARCHIVE).unwrap(), DIGEST);
    assert_eq!(
        digests.of("subyard-install.sh").unwrap(),
        "6766e26bef63953923a9228f5c0eeab7d571b67e525c022b340af9d83c7018e3"
    );
    assert!(digests.of("subyard-0.43.0-linux-arm64.tar.gz").is_ok());
    assert!(digests.of("subyard-0.43.0-linux-riscv64.tar.gz").is_err());
}

#[test]
fn another_file_or_version_is_refused() {
    let other = DIGEST.replacen('c', "d", 1);
    not_original(
        archive_digests(&genuine(), ARCHIVE, &other),
        "does not match",
    );
    // A genuine older release under the name of the newer one.
    let current = serde_json::from_str(include_str!(
        "fixtures/provenance/subyard-0.44.0-build.json"
    ))
    .unwrap();
    let archive = "subyard-0.44.0-linux-amd64.tar.gz";
    let digest = "a3393ca5ae456532164085902d36aadb09dc0a49c105acf468aed621ce39bdf5";
    let digests = archive_digests(&current, archive, digest).unwrap();
    let version = crate::download::Version::parse("0.44.0").unwrap();
    for arch in [crate::download::Arch::Amd64, crate::download::Arch::Arm64] {
        for file in crate::download::files(version, arch) {
            digests.of(&file).unwrap();
        }
    }
    digests.of(crate::download::INSTALLER).unwrap();
    not_original(
        archive_digests(&genuine(), archive, DIGEST),
        "not part of the release",
    );
    // A genuine file of the release in the place of the archive.
    let script = "6766e26bef63953923a9228f5c0eeab7d571b67e525c022b340af9d83c7018e3";
    not_original(
        archive_digests(&genuine(), ARCHIVE, script),
        "another digest",
    );
}

#[test]
fn genuine_attestations_of_others_are_refused() {
    let cli = serde_json::from_str(include_str!("fixtures/provenance/cli-build.json")).unwrap();
    let digest = "83d5c2ccad5498f58bf6368acb1ab32588cf43ab3a4b1c301bf36328b1c8bd60";
    not_original(
        archive_digests(&cli, "gh_2.96.0_linux_amd64.tar.gz", digest),
        "cli/cli",
    );
    // The release workflow of Subyard itself, run from a branch that anyone with a push may name.
    let branch = serde_json::from_str(include_str!(
        "fixtures/provenance/subyard-other-branch-build.json"
    ))
    .unwrap();
    let digest = "d59dbf6dfaf8944c2599ab05ae934951f2f7ab2bf0d009b1d52aadcce21bde00";
    not_original(
        archive_digests(&branch, "subyard-0.39.0-linux-amd64.tar.gz", digest),
        "branch refs/heads/",
    );
    // GitHub's own statement about the release has another authority and no public log.
    let release = serde_json::from_str(include_str!(
        "fixtures/provenance/subyard-0.43.0-release.json"
    ))
    .unwrap();
    assert!(archive_digests(&release, ARCHIVE, DIGEST).is_err());
}

#[test]
fn every_claim_about_the_signer_counts() {
    let bundle = Bundle::from_json(&genuine().to_string()).unwrap();
    let certificate = parse_certificate_info(bundle.signing_certificate().unwrap()).unwrap();
    release_workflow(&certificate, &SUBYARD).unwrap();
    let some = |text: &str| Some(text.to_owned());
    let refused = |change: &dyn Fn(&mut CertificateInfo)| {
        let mut certificate = certificate.clone();
        change(&mut certificate);
        release_workflow(&certificate, &SUBYARD).is_err()
    };
    let signer =
        |workflow: &str, branch: &str| format!("{}/{workflow}@{branch}", SUBYARD.repository);
    assert!(refused(
        &|c| c.issuer = some("https://accounts.example.test")
    ));
    assert!(refused(
        &|c| c.ci_claims.source_repository_uri = some("https://github.com/subyard/other")
    ));
    assert!(refused(
        &|c| c.ci_claims.source_repository_identifier = some("1274849156")
    ));
    assert!(refused(&|c| c
        .ci_claims
        .source_repository_owner_identifier =
        some("309112662")));
    assert!(refused(
        &|c| c.ci_claims.runner_environment = some("self-hosted")
    ));
    let branch = certificate.ci_claims.source_repository_ref.clone().unwrap();
    let other = signer(".github/workflows/other.yml", &branch);
    assert!(refused(
        &|c| c.ci_claims.build_signer_uri = Some(other.clone())
    ));
    assert!(refused(
        &|c| c.identity = Some(SubjectAltName::Uri(other.clone()))
    ));
    assert!(refused(&|c| c.identity = None));
    let on = |branch: &str| {
        let mut certificate = certificate.clone();
        let signer = signer(WORKFLOW, branch);
        certificate.ci_claims.source_repository_ref = some(branch);
        certificate.ci_claims.build_signer_uri = Some(signer.clone());
        certificate.identity = Some(SubjectAltName::Uri(signer));
        release_workflow(&certificate, &SUBYARD).is_ok()
    };
    assert!(on("refs/heads/master"));
    for branch in [
        "refs/heads/release/",
        "refs/heads/release",
        "refs/heads/releases/1",
        "refs/heads/master2",
        "refs/pull/1/merge",
        "refs/tags/v0.43.0",
        "",
    ] {
        assert!(!on(branch), "{branch}");
    }
}

#[test]
fn the_public_log_entry_is_needed_and_must_be_untouched() {
    fn entry(bundle: &mut Value) -> &mut Value {
        &mut bundle["verificationMaterial"]["tlogEntries"][0]
    }
    assert!(changed(|_| ()).is_ok());
    not_original(
        changed(|b| b["verificationMaterial"]["tlogEntries"] = json!([])),
        "",
    );
    not_original(
        changed(|b| drop(entry(b).as_object_mut().unwrap().remove("inclusionProof"))),
        "",
    );
    not_original(
        changed(|b| drop(entry(b).as_object_mut().unwrap().remove("inclusionPromise"))),
        "",
    );
    // After the ten minutes in which the certificate was valid.
    not_original(
        changed(|b| entry(b)["integratedTime"] = json!("1798399999")),
        "",
    );
}

#[test]
fn a_changed_statement_or_signature_is_refused() {
    let payload = |bundle: &Value| {
        bundle["dsseEnvelope"]["payload"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    not_original(
        changed(|b| {
            let text = PayloadBytes::from_base64(&payload(b)).unwrap();
            let text = String::from_utf8(text.into_bytes()).unwrap();
            // The attacker's archive in the place of the arm64 one.
            let text = text.replacen("5e6d0d6e", "00000000", 1);
            b["dsseEnvelope"]["payload"] =
                json!(PayloadBytes::from_bytes(text.as_bytes()).to_base64());
        }),
        "signature",
    );
    not_original(changed(|b| b["dsseEnvelope"]["signatures"] = json!([])), "");
}

#[test]
fn the_statement_must_be_a_build_with_one_digest_for_each_name() {
    let statement_of = |text: Value| {
        let mut bundle = genuine();
        bundle["dsseEnvelope"]["payload"] =
            json!(PayloadBytes::from_bytes(text.to_string().as_bytes()).to_base64());
        statement(&Bundle::from_json(&bundle.to_string()).unwrap())
    };
    let subject = |digest: &str| json!({"name": "a", "digest": {"sha256": digest}});
    let build = |subjects: Value| json!({"predicateType": PREDICATE, "subject": subjects});
    assert!(statement_of(build(json!([subject("1"), subject("1")]))).is_ok());
    not_original(
        statement_of(build(json!([subject("1"), subject("2")]))),
        "two digests",
    );
    not_original(
        statement_of(
            json!({"predicateType": "https://example.test/note", "subject": [subject("1")]}),
        ),
        "example.test/note",
    );
}

#[test]
fn unknown_keys_and_forms_ask_for_an_update_of_veranda() {
    cannot_check(
        changed(|b| b["mediaType"] = json!("application/vnd.dev.sigstore.bundle.v0.4+json")),
        "v0.4",
    );
    // GitHub sends old bundles only as a link.
    cannot_check(archive_digests(&Value::Null, ARCHIVE, DIGEST), "null");
    // Trust that ended before the release was signed stands for keys that began after this Veranda.
    for list in ["certificateAuthorities", "tlogs"] {
        let mut root: Value = serde_json::from_str(SIGSTORE_PRODUCTION_TRUSTED_ROOT).unwrap();
        for item in root[list].as_array_mut().unwrap() {
            let item = if list == "tlogs" {
                &mut item["publicKey"]
            } else {
                item
            };
            item["validFor"]["end"] = json!("2026-12-01T00:00:00Z");
        }
        cannot_check(
            verify_with(&genuine(), DIGEST, &SUBYARD, &root.to_string()).map(|(_, files)| files),
            "valid at",
        );
    }
}

#[test]
fn veranda_requires_its_own_tagged_workflow() {
    assert!(matches!(
        verify(&genuine(), DIGEST, &VERANDA),
        Err(Refused::NotOriginal(_))
    ));
    let bundle = Bundle::from_json(&genuine().to_string()).unwrap();
    let mut cert = parse_certificate_info(bundle.signing_certificate().unwrap()).unwrap();
    cert.ci_claims.source_repository_uri = Some("https://github.com/subyard/veranda".into());
    cert.ci_claims.source_repository_identifier = Some("1460617497".into());
    let mut on = |branch: &str, workflow: &str| {
        let signer =
            format!("https://github.com/subyard/veranda/.github/workflows/{workflow}@{branch}");
        cert.ci_claims.source_repository_ref = Some(branch.into());
        cert.ci_claims.build_signer_uri = Some(signer.clone());
        cert.identity = Some(SubjectAltName::Uri(signer));
        release_workflow(&cert, &VERANDA)
    };
    assert_eq!(
        on("refs/tags/v1.2.3", "release.yml").unwrap(),
        Version::parse("1.2.3")
    );
    assert!(on("refs/tags/v1.2.3", "other.yml").is_err());
    for branch in [
        "refs/heads/master",
        "refs/heads/release/x",
        "refs/tags/1.2.3",
        "refs/tags/v1.2.3-rc",
    ] {
        assert!(on(branch, "release.yml").is_err());
    }
}
