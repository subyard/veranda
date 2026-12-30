//! A stand-in for `curl` serves the genuine small files of a release, whole or changed.
use super::*;
use crate::provenance::{Digests, Refused};
use crate::transport::transport_tests::write_script;
use std::cell::RefCell;
use std::fs;

const DIGEST: &str = "c1eb3c3cb0e96335576040c813f7b94817c1b9a1f5968eae694e639aa5fe5c8b";
const RELEASE: Version = Version(0, 43, 0);

struct Fixture {
    root: PathBuf,
    cancel: AtomicBool,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl Fixture {
    /// The stand-in writes its words and its input to files, then runs `script` with `$url`.
    fn new(script: &str) -> Self {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let root = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "veranda-release-{:032x}",
                u128::from_ne_bytes(random)
            ));
        fs::create_dir(&root).unwrap();
        let fixture = Self {
            root,
            cancel: AtomicBool::new(false),
        };
        fixture.script(script);
        fixture
    }
    fn script(&self, script: &str) {
        let root = self.root.to_str().unwrap();
        write_script(
            &self.root.join("curl"),
            &format!(
                "#!/bin/sh\ncd '{root}'\nfor url; do :; done\necho \"$@\" >> words\ncat >> input\n\
                 answer() {{ printf 'HTTP/2 %s\\r\\n%s\\r\\n' \"$1\" \"$2\"; }}\n{script}\n"
            ),
        );
    }
    fn source(&self) -> Source<'_> {
        Source {
            curl: Box::leak(self.root.join("curl").into_boxed_path()),
            cache: Some(self.root.join("cache")),
            proxy: &|_| None,
            cancel: &self.cancel,
        }
    }
    fn words(&self) -> String {
        fs::read_to_string(self.root.join("words")).unwrap_or_default()
    }
    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        fs::write(self.root.join(name), bytes).unwrap();
    }
    /// What GitHub answers for the release. The installer is not the genuine one.
    fn publish(&self) {
        self.write(
            "hint",
            format!("{DIGEST}  subyard-0.43.0-linux-amd64.tar.gz\n"),
        );
        let bundle = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        let answer = serde_json::json!({"attestations": [
            {"bundle": bundle(include_str!("fixtures/provenance/subyard-0.43.0-release.json"))},
            {"bundle": bundle(include_str!("fixtures/provenance/subyard-0.43.0-build.json"))},
        ]});
        self.write("attestations", answer.to_string());
        self.write("installer", "echo changed\n");
    }
}
const SERVE: &str = "case $url in
    *amd64.tar.gz.sha256) answer 200 ''; cat hint ;;
    https://api.github.com/*) answer 200 ''; cat attestations ;;
    */subyard-install.sh) answer 200 ''; cat installer ;;
    *) answer 404 ''; exit 22 ;;
esac";

fn latest(answers: &str) -> Result<Version, Failure> {
    let fixture = Fixture::new(answers);
    let result = fixture.source().newest();
    assert!(fixture
        .words()
        .contains(" --head -- https://github.com/subyard/subyard/releases/latest"));
    result
}
fn redirect(to: &str) -> String {
    format!("answer 302 'location: {to}\r\n'; answer 200 ''")
}

#[test]
fn versions_are_three_plain_numbers_in_their_order() {
    for text in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "1.2.x",
        "01.2.3",
        "1.2.3-rc",
        "+1.2.3",
        "1..3",
        "1.2.3 ",
        "1.2.99999999999999999999",
    ] {
        assert_eq!(Version::parse(text), None, "{text}");
    }
    assert!(Version::parse("0.9.0") < Version::parse("0.43.0"));
    assert!(Version::parse("0.43.10") > Version::parse("0.43.9"));
    assert_eq!(Version::core("0.43.0-dev.1+abc"), Some(RELEASE));
    assert_eq!(Version::core("local"), None);
    assert_eq!(RELEASE.to_string(), "0.43.0");
}

#[test]
fn the_newest_release_is_named_only_by_the_redirect_of_the_subyard_repository() {
    let page = "https://github.com/Subyard/Subyard/releases/tag/v";
    assert_eq!(
        latest(&redirect(&format!("{page}{MINIMUM_RELEASE}"))),
        Ok(Version::minimum_supported())
    );
    // GitHub first leads to the current spelling of the repository.
    let twice = format!(
        "answer 301 'Location: https://github.com/Subyard/Subyard/releases/latest\r\n'; {}",
        redirect(&format!("{page}1.0.0"))
    );
    assert_eq!(latest(&twice), Ok(Version(1, 0, 0)));
    // A genuine release that Veranda cannot install.
    assert_eq!(
        latest(&redirect(&format!("{page}0.43.0"))),
        Err(Failure::NoRelease)
    );
    for other in [
        "https://github.com/subyard/other/releases/tag/v0.43.0".into(),
        "https://example.test/subyard/subyard/releases/tag/v0.43.0".into(),
        format!("{page}0.43.0-rc.1"),
        format!("{page}0.43.0/../../x"),
        "https://github.com/subyard/subyard/releases".into(),
    ] {
        let answer = Err(Failure::Unreachable(Cause::Answer));
        assert_eq!(latest(&redirect(&other)), answer, "{other}");
    }
    assert_eq!(
        latest("answer 200 ''"),
        Err(Failure::Unreachable(Cause::Answer))
    );
    assert_eq!(latest("exit 6"), Err(Failure::Unreachable(Cause::Name)));
}

#[test]
fn the_statement_is_verified_before_any_other_file_is_used() {
    let fixture = Fixture::new(SERVE);
    fixture.publish();
    // The real statement was accepted, and the changed installer was not.
    let changed = Failure::NotOriginal("subyard-install.sh was changed".into());
    assert_eq!(fixture.source().open(RELEASE).err(), Some(changed));
    let folder = fixture.root.join("cache");
    assert!(folder.join("attestations.json").is_file());
    assert!(!folder.join("subyard-install.sh").exists());
    let asked = |fixture: &Fixture| fixture.words().matches("api.github.com").count();
    assert_eq!(asked(&fixture), 1);
    // The verified statement is used again, a damaged one is not.
    fixture.source().open(RELEASE).err().unwrap();
    assert_eq!(asked(&fixture), 1);
    fixture.write("cache/attestations.json", "{}");
    fixture.source().open(RELEASE).err().unwrap();
    assert_eq!(asked(&fixture), 2);

    // The attacker's archive has no statement, or a genuine one of an older release.
    fixture.write(
        "hint",
        format!("{}  subyard-0.43.0-linux-amd64.tar.gz\n", "0".repeat(64)),
    );
    fs::remove_dir_all(fixture.root.join("cache")).unwrap();
    assert!(matches!(
        fixture.source().open(RELEASE).err(),
        Some(Failure::NotOriginal(_))
    ));
    fixture.script(&SERVE.replace("answer 200 ''; cat attestations", "answer 404 ''; exit 22"));
    let missing = Failure::NotOriginal("no attestation".into());
    assert_eq!(fixture.source().open(RELEASE).err(), Some(missing));
    assert!(!fixture.root.join("cache").exists());
    let before = asked(&fixture);
    for hint in [
        "",
        "x",
        &format!("{DIGEST}  other.tar.gz\n"),
        &format!("{DIGEST}/../x  subyard-0.43.0-linux-amd64.tar.gz\n"),
    ] {
        fixture.write("hint", hint);
        assert!(matches!(
            fixture.source().open(RELEASE).err(),
            Some(Failure::NotOriginal(_))
        ));
    }
    assert_eq!(
        asked(&fixture),
        before,
        "a malformed digest must not get into an address"
    );
    // GitHub sends an old statement only as a link.
    fixture.script(SERVE);
    fixture.publish();
    fixture.write(
        "attestations",
        r#"{"attestations":[{"bundle":null,"bundle_url":"https://example.test"}]}"#,
    );
    assert!(matches!(
        fixture.source().open(RELEASE).err(),
        Some(Failure::CannotCheck(_))
    ));
}

#[test]
fn a_cached_file_is_verified_again_and_replaced() {
    let fixture = Fixture::new("answer 200 ''; printf good");
    let source = fixture.source();
    let good = |bytes: &[u8]| {
        (bytes == b"good")
            .then_some(())
            .ok_or_else(|| Refused::NotOriginal("changed".into()))
    };
    let read = |source: &Source| {
        let get = || source.download(RELEASE, "a");
        source
            .file(RELEASE, "a", FILE_LIMIT, get, good)
            .map(|(bytes, ())| bytes)
    };
    let requests = || fixture.words().lines().count();
    assert_eq!(read(&source).unwrap(), b"good");
    assert_eq!(read(&source).unwrap(), b"good");
    assert_eq!(requests(), 1);
    let file = fixture.root.join("cache/a");
    fs::write(&file, "evil").unwrap();
    assert_eq!(read(&source).unwrap(), b"good");
    assert_eq!(fs::read(&file).unwrap(), b"good");
    // A link of somebody else is neither read nor written through.
    fixture.write("target", "good");
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(fixture.root.join("target"), &file).unwrap();
    assert_eq!(read(&source).unwrap(), b"good");
    assert_eq!(requests(), 3);
    assert_eq!(
        fs::read_to_string(fixture.root.join("target")).unwrap(),
        "good"
    );
}

#[test]
fn a_linked_cache_is_not_used_and_loses_nothing() {
    for link in ["cache", "cache/subyard"] {
        let fixture = Fixture::new("answer 200 ''; echo '# served'");
        let own = fixture.root.join("own");
        fs::create_dir_all(own.join("subyard/0.42.1")).unwrap();
        fs::create_dir_all(own.join("0.42.1")).unwrap();
        fixture.write("own/0.42.1/work", "mine");
        fixture.write("own/subyard/0.42.1/work", "mine");
        let at = fixture.root.join(link);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&own, &at).unwrap();
        for cache in [at.clone(), at.join("subyard")] {
            let source = Source {
                cache: Some(cache),
                ..fixture.source()
            };
            let names = files(RELEASE, Arch::Amd64);
            let digests = names
                .each_ref()
                .map(|name| (name.as_str(), b"# served\n".as_slice()));
            let release = Release {
                version: RELEASE,
                digests: Digests::unsigned(&digests),
                installer: Vec::new(),
            };
            let got = source.files(&release, Arch::Amd64, &mut |_, _| ()).unwrap();
            assert_eq!(got.len(), names.len());
        }
        let count = |folder: &str| fs::read_dir(own.join(folder)).unwrap().count();
        assert_eq!(
            (count(""), count("subyard"), count("0.42.1")),
            (2, 1, 1),
            "{link}"
        );
        assert_eq!(count("subyard/0.42.1"), 1);
    }
}

#[test]
fn the_next_release_takes_the_place_of_the_last_one_in_the_cache() {
    let fixture = Fixture::new("answer 200 ''; printf '%s' \"$url\"");
    let source = fixture.source();
    for version in [RELEASE, Version(0, 44, 0)] {
        let name = archive(version, Arch::Amd64);
        let is_ours = |bytes: &[u8]| {
            let ours = String::from_utf8_lossy(bytes).contains(&name);
            ours.then_some(())
                .ok_or_else(|| Refused::NotOriginal("other".into()))
        };
        let get = || source.download(version, &name);
        source
            .file(version, &name, FILE_LIMIT, get, is_ours)
            .unwrap();
    }
    let cached: Vec<_> = fs::read_dir(fixture.root.join("cache"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(cached, ["subyard-release-linux-amd64.tar.gz"]);
    assert_eq!(fixture.words().lines().count(), 2);
}

#[test]
fn a_download_ends_at_its_limit_and_reports_progress() {
    let fixture =
        Fixture::new("answer 200 'Content-Length: 4\r\n'; printf ab; sleep 0.2; printf cd");
    let seen = RefCell::new(Vec::new());
    let mut progress = |done, size| seen.borrow_mut().push((done, size));
    let (_, body) = fixture
        .source()
        .get("https://a", Get::Body(4), &mut progress)
        .unwrap();
    assert_eq!(body, b"abcd");
    assert_eq!(seen.borrow().last(), Some(&(4, Some(4))));
    // The stand-in ignores --max-filesize, as an answer without a length would.
    let get = |script: &str| {
        fixture.script(script);
        let got = fixture
            .source()
            .get("https://a", Get::Body(100_000), &mut |_, _| ());
        got.map(|(_, body)| body.len())
    };
    let sized = |size| format!("answer 200 ''; head -c {size} /dev/zero");
    let too_large = Err(Failure::Unreachable(Cause::Answer));
    assert_eq!(get(&sized(100_000)), Ok(100_000));
    assert_eq!(get(&sized(100_001)), too_large);
    assert_eq!(get(&sized(2_000_000)), too_large);
    let headed = |size| {
        let long = format!("$(head -c {size} /dev/zero | tr '\\0' x)");
        format!("answer 200 \"x: {long}\r\n\"; echo a")
    };
    assert_eq!(get(&headed(60_000)), Ok(2));
    assert_eq!(get(&headed(200_000)), too_large);
}

#[test]
fn redirects_are_followed_and_only_the_final_answer_counts() {
    let fixture = Fixture::new(
        "answer 302 'location: https://b\r\n'; answer 200 ''; printf 'HTTP/2 404\\r\\n\\r\\n'",
    );
    let get = |fixture: &Fixture| {
        fixture
            .source()
            .get("https://a", Get::Body(99), &mut |_, _| ())
            .map(|(_, body)| body)
    };
    assert_eq!(get(&fixture).unwrap(), b"HTTP/2 404\r\n\r\n");
    // Cut in the middle: what arrived is not the file.
    fixture.script("answer 200 'content-length: 9\r\n'; printf half; exit 18");
    assert_eq!(get(&fixture), Err(Failure::Unreachable(Cause::Connection)));
    for (code, cause) in [
        (7, Cause::Connection),
        (28, Cause::Slow),
        (60, Cause::Certificate),
        (63, Cause::Answer),
        (97, Cause::Proxy),
    ] {
        fixture.script(&format!("exit {code}"));
        assert_eq!(get(&fixture), Err(Failure::Unreachable(cause)));
    }
    let mut source = fixture.source();
    source.curl = Path::new("/nonexistent-curl");
    let absent = source.get("https://a", Get::Head, &mut |_, _| ());
    assert_eq!(absent.err(), Some(Failure::NoCurl));
}

#[test]
fn the_request_limit_names_its_end() {
    let limited = |head: &str| {
        let fixture = Fixture::new(&format!("answer {head}; exit 22"));
        fixture
            .source()
            .get("https://a", Get::Body(9), &mut |_, _| ())
            .err()
            .unwrap()
    };
    let until = |until| Failure::Limited { until };
    let quota = "'x-ratelimit-remaining: 0\r\nx-ratelimit-reset: 1798480000\r\n'";
    assert_eq!(limited(&format!("403 {quota}")), until(Some(1798480000)));
    assert_eq!(limited(&format!("429 {quota}")), until(Some(1798480000)));
    assert_eq!(limited("429 ''"), until(None));
    assert!(matches!(
        limited("429 'retry-after: 60\r\n'"),
        Failure::Limited { until: Some(_) }
    ));
    assert_eq!(
        limited("403 'x-ratelimit-remaining: 5\r\n'"),
        Failure::Unreachable(Cause::Answer)
    );
}

#[test]
fn the_proxy_of_the_desktop_stays_out_of_the_arguments() {
    let fixture = Fixture::new("answer 200 ''");
    let mut source = fixture.source();
    source.proxy = &|_| Some("http://user:pa\"ss\\@proxy.test:3128".into());
    source
        .get("https://a", Get::Body(9), &mut |_, _| ())
        .unwrap();
    assert!(!fixture.words().contains("proxy.test"));
    let input = fs::read_to_string(fixture.root.join("input")).unwrap();
    assert_eq!(
        input,
        "noproxy = \"\"\nproxy = \"http://user:pa\\\"ss\\\\@proxy.test:3128\"\n"
    );
    // Direct is an answer too: the environment must not bring in a proxy.
    let direct = proxy_setting(Some("direct://".into())).unwrap();
    assert_eq!(direct, "noproxy = \"*\"\n");
    assert_eq!(proxy_setting(None).unwrap(), "");
    for bad in [
        "http://a\noutput = \"/tmp/x\"",
        "file:///etc/passwd",
        "proxy.test",
    ] {
        assert_eq!(
            proxy_setting(Some(bad.into())),
            Err(Failure::Unreachable(Cause::Proxy))
        );
    }
}

#[test]
fn curl_gets_fixed_words_that_allow_only_https() {
    let words = arguments(Get::Body(7)).join(" ");
    assert!(words.starts_with("--disable "));
    for part in [
        "--fail",
        "--proto =https",
        "--proto-redir =https",
        "--tlsv1.2",
        "--max-redirs 5",
        "--max-filesize 7",
        "--user-agent Veranda",
    ] {
        assert!(words.contains(part), "{part}");
    }
    assert!(!words.contains("insecure"));
}

#[test]
fn cancelling_ends_the_download() {
    let fixture = Fixture::new("answer 200 ''; exec sleep 60");
    let started = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            fixture.cancel.store(true, Ordering::Release);
        });
        fixture
            .source()
            .get("https://a", Get::Body(9), &mut |_, _| ())
    });
    assert_eq!(result.err(), Some(Failure::Cancelled));
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}
