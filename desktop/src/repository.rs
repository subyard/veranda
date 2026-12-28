//! The repository with the shared settings of a host, and the secrets it shares.
use crate::state::Scope;
use veranda_lib::client::HostSyncStatus;
use veranda_lib::functions::{Subyard, UNKNOWN};

/// Editor lifetime follows deliberate selection, never background inventory freshness.
#[derive(Default)]
pub struct FormLifetime {
    key: Option<(u64, Scope)>,
}
impl FormLifetime {
    pub fn change(&mut self, generation: u64, scope: &Scope) -> bool {
        if self
            .key
            .as_ref()
            .is_some_and(|(old_generation, old_scope)| {
                *old_generation == generation && old_scope == scope
            })
        {
            return false;
        }
        self.key = Some((generation, scope.clone()));
        true
    }
}
/// Why the synchronization actions are disabled, if they are.
#[derive(Debug, PartialEq, Eq)]
pub struct SyncNotes {
    pub git: Option<&'static str>,
    pub credentials: Option<&'static str>,
}
pub fn sync_notes(sync: &HostSyncStatus, subyard: &Subyard) -> SyncNotes {
    let note = |known: bool, text| match (known, subyard.newer()) {
        (true, _) => None,
        (false, true) => Some(UNKNOWN),
        (false, false) => Some(text),
    };
    let automation = note(
        sync.automation() == "manual",
        "Sync actions are disabled because the owner reports an unknown automation policy.",
    );
    SyncNotes {
        git: automation.or(note(
            sync.registration() != "unknown",
            "Git actions are disabled because the owner reports an unknown registration.",
        )),
        credentials: automation.or(note(
            sync.credentials().state() != "unknown",
            "Sync now is disabled because the owner reports an unknown credential state.",
        )),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_and_inactive_hints_retain_editors_until_deliberate_navigation() {
        let host = Scope {
            connection: Some("owner".into()),
            yard: None,
        };
        let mut lifetime = FormLifetime::default();
        assert!(lifetime.change(1, &host));
        for _ in 0..100 {
            assert!(!lifetime.change(1, &host));
        }
        assert!(lifetime.change(2, &host)); // Explicit reselection gets new callbacks.
        let yard = Scope {
            connection: host.connection,
            yard: Some("default".into()),
        };
        assert!(lifetime.change(3, &yard));
        assert!(!lifetime.change(3, &yard));
    }
}
