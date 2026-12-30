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
