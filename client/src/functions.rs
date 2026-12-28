//! What Veranda does, what each function needs from Subyard, and which side needs an
//! update when a host does not offer it. This is the only place that decides by capability:
//! everything else asks [`Subyard::offers`]. `compatibility.json` records the same table.
use crate::compatibility::MINIMUM_RELEASE;
use crate::download::Version;
use crate::vocabulary::{Capability, CONTRACT_REVISION};
use serde::Serialize;

/// Shown where a value, type or state of a newer Subyard makes a place read-only.
pub const UNKNOWN: &str = "Update Veranda to change this.";

/// The first Subyard release of each contract revision, from `api/yard-rpc/revisions/revisions.json`
/// in the Subyard repository. The recorded history starts at revision 3.
const RELEASES: &[(u32, &str)] = &[
    (3, "0.34.0"),
    (4, "0.37.0"),
    (5, "0.38.0"),
    (6, "0.39.0"),
    (7, "0.43.0"),
];
const _: () = assert!(
    RELEASES[RELEASES.len() - 1].0 == CONTRACT_REVISION,
    "add the first release of the new contract revision"
);

/// The first release that has a contract revision, which the contract knows.
pub(crate) fn first_release(revision: u32) -> &'static str {
    RELEASES
        .iter()
        .find(|(known, _)| *known >= revision)
        .unwrap_or(&RELEASES[RELEASES.len() - 1])
        .1
}

struct Row {
    /// The name in `compatibility.json`.
    key: &'static str,
    /// The name for users.
    name: &'static str,
    needs: &'static [Capability],
    /// The contract revision whose engines do it right, if no capability tells it.
    revision: u32,
}

/// One row makes the variant and all that is known about it, so none can be left out.
macro_rules! functions {
    ($($(#[$note:meta])* $function:ident: $key:literal, $name:literal, $(since $revision:literal,)? [$($need:ident),+ $(,)?];)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Function {
            $($(#[$note])* $function,)+
        }
        impl Function {
            pub const ALL: &[Self] = &[$(Self::$function),+];
            fn row(self) -> &'static Row {
                match self {
                    $(Self::$function => &Row {
                        key: $key,
                        name: $name,
                        needs: &[$(Capability::$need),+],
                        revision: 0 $(+ $revision)?,
                    },)+
                }
            }
        }
    };
}

functions! {
    /// The only one that admission requires; without it there is no host to show.
    Inventory: "inventory", "Yards and projects", [OwnerInventoryV1, Context];
    LiveUpdates: "liveUpdates", "Live updates", [OrderedEvents];
    YardStatus: "yardStatus", "Yard status", [YardStatus];
    Profiles: "profiles", "Environments", [ProfileListV1];
    Settings: "settings", "Settings", [SettingsListV1];
    Synchronization: "synchronization", "Synchronization", [HostSyncStatusV1];
    Changes: "changes", "Reviewed changes", [
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    /// Also the only session whose repairs may be used.
    YardChecks: "yardChecks", "Problems of a yard", [YardReadinessDetailV1];
    Network: "network", "Network", [NetworkStatusV1];
    Apps: "apps", "Apps", [ResourceListV1];
    ToolStatus: "toolStatus", "Coding tools", [Context];
    Access: "access", "Computers with access", [YardAccessV1];
    SettingsHistory: "settingsHistory", "History of the settings", [HostSyncHistoryV1];
    KnownHosts: "knownHosts", "Servers a host knows", [HostListV1];
    ReleaseState: "releaseState", "State of Subyard", [ReleaseReadinessV1];
    SettingsReview: "settingsReview", "Check of the settings", [SettingsReviewV1];
    AddProject: "addProject", "New projects from Git", [
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    RemoveProject: "removeProject", "Removing projects", [
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    CodingTools: "codingTools", "Coding tools", [
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    UpdateSubyard: "updateSubyard", "Updates of Subyard", [
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    /// Before revision 7 its output breaks the session, which no capability tells.
    FinishMigration: "finishMigration", "Finishing an update", since 7, [
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    RebuildYard: "rebuildYard", "Cleaning up and rebuilding yards", [
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    RemoveYard: "removeYard", "Removing yards", [
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    /// Of a running operation or request. Closing a session needs nothing: the end of input
    /// cancels what it runs.
    Cancellation: "cancellation", "Cancellation", [Cancellation];
    Sessions: "sessions", "Shell and editor", [SessionPrepareV1];
    YardCreation: "yardCreation", "New yards", [
        YardBootstrapV1,
        ProfileListV1,
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    CredentialList: "credentialList", "Credentials", [CredentialStatus];
    CredentialTrust: "credentialTrust", "Fingerprints of the hosts", [
        CredentialStatus,
        CredentialTrustV1,
    ];
    /// The value passes over a protected stream, as with the next three.
    Credentials: "credentials", "New credentials", [
        OperationInputV1,
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    ProfileConnection: "profileConnection", "Profile connection", [
        ProfileSetupInputV1,
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    PairingLinks: "pairingLinks", "Pairing links", [
        OperationOutputV1,
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    /// Whether a plan says that it needs the password, and whether an engine asks for it at all.
    PasswordNotice: "passwordNotice", "Administrator password notice", [RootAuthorizationV1];
    RootPassword: "rootPassword", "Administrator password", [
        RootPasswordInputV1,
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    /// The next four are for the same settings on several hosts.
    YardSettings: "yardSettings", "Settings of every yard", [SettingsListV1, SettingsListYardV1];
    SettingsApplied: "settingsApplied", "Applied settings", [SettingsAppliedV1];
    ReceiveAndSave: "receiveAndSave", "Receiving and saving in one plan", [
        ConfigSetPullV1,
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
    /// Only a session that offers the first may use a repair.
    TakeShared: "takeShared", "Taking the shared version", [
        YardReadinessDetailV1,
        OperationPlan,
        OperationExecute,
        OperationExactPlanV1,
        OperationStepsV1,
    ];
}

impl Function {
    pub fn key(self) -> &'static str {
        self.row().key
    }
    pub fn name(self) -> &'static str {
        self.row().name
    }
    pub fn needs(self) -> &'static [Capability] {
        self.row().needs
    }
    /// The lowest contract revision that offers it, or 0 if its capabilities say all.
    pub fn revision(self) -> u32 {
        self.row().revision
    }
    /// Every function that a request for `operation.plan` needs.
    pub(crate) fn of_request(command: &str, arguments: &[impl AsRef<str>]) -> Vec<Self> {
        let mut functions = vec![Self::of_command(command)];
        let (first, last) = (arguments.first(), arguments.last());
        // They act on what the synchronization status shows. Elsewhere the word is a name.
        if matches!(command, "config" | "keys") && first.map(AsRef::as_ref) == Some("sync") {
            functions.push(Self::Synchronization);
        }
        // Always the last argument here, so a value with these words is not taken for one.
        match (command, last.map(AsRef::as_ref)) {
            ("config", Some("--pull")) => functions.push(Self::ReceiveAndSave),
            ("config", Some("--set-aside")) => functions.push(Self::TakeShared),
            _ => {}
        }
        functions
    }
    fn of_command(command: &str) -> Self {
        match command {
            "clone" => Self::AddProject,
            "remove" => Self::RemoveProject,
            "integration" => Self::CodingTools,
            "update" => Self::UpdateSubyard,
            "migrate" => Self::FinishMigration,
            "cleanup" => Self::RebuildYard,
            "teardown" => Self::RemoveYard,
            _ => Self::Changes,
        }
    }
    /// The first Subyard release with everything that the function needs.
    pub fn first_release(self) -> &'static str {
        let since = self.needs().iter().map(|need| need.since()).max();
        first_release(since.unwrap_or(0).max(self.revision()))
    }
}

/// Which side a function that is not available waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Reason {
    UpdateSubyard,
    UpdateVeranda,
    NotOffered,
}

/// Why a function, or a whole host, is not available; `text` is for the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unavailable {
    pub reason: Reason,
    pub text: String,
}

impl Unavailable {
    pub(crate) fn update_subyard(release: &str, version: &str) -> Self {
        let release = if Version::parse(release)
            .is_some_and(|version| version >= Version::minimum_supported())
        {
            release
        } else {
            MINIMUM_RELEASE
        };
        Self {
            reason: Reason::UpdateSubyard,
            text: format!("Needs Subyard {release} or newer. This server has {version}."),
        }
    }
    pub(crate) fn update_veranda() -> Self {
        Self {
            reason: Reason::UpdateVeranda,
            text: "This server has a newer Subyard that works differently. Update Veranda.".into(),
        }
    }
    pub(crate) fn not_offered() -> Self {
        Self {
            reason: Reason::NotOffered,
            text: "This server does not offer this.".into(),
        }
    }
    /// The same answer of the Subyard on this computer.
    pub(crate) fn here(self) -> Self {
        Self {
            text: self.text.replacen("This server", "This computer", 1),
            ..self
        }
    }
}

/// What the Subyard of a host reported about itself when the connection opened.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Subyard {
    version: String,
    revision: u32,
    capabilities: Vec<String>,
    /// It runs on this computer, which no sentence calls a server.
    #[serde(skip)]
    local: bool,
}

impl Subyard {
    pub fn new(version: impl Into<String>, revision: u32, capabilities: Vec<String>) -> Self {
        Self {
            version: version.into(),
            revision,
            capabilities,
            local: false,
        }
    }
    pub(crate) fn set_local(&mut self) {
        self.local = true;
    }
    /// An answer about this Subyard in the words for its place.
    pub(crate) fn say(&self, answer: Unavailable) -> Unavailable {
        if self.local {
            answer.here()
        } else {
            answer
        }
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    /// Its contract is newer than the one that this Veranda knows.
    pub fn newer(&self) -> bool {
        self.revision > CONTRACT_REVISION
    }
    #[cfg(test)]
    pub(crate) fn capabilities(&self) -> &[String] {
        &self.capabilities
    }
    /// What the function needs and this host does not report.
    pub(crate) fn missing(&self, function: Function) -> Vec<Capability> {
        let has = |need: &Capability| self.capabilities.iter().any(|has| has == need.as_str());
        let needs = function.needs().iter().copied();
        needs.filter(|need| !has(need)).collect()
    }
    /// Whether this host offers the function, or which side needs an update for it.
    pub fn offers(&self, function: Function) -> Result<(), Unavailable> {
        let missing = self.missing(function);
        let early = Some(function.revision()).filter(|since| *since > self.revision);
        let since = missing.iter().map(|need| need.since()).chain(early);
        let Some(since) = since.max() else {
            return Ok(());
        };
        Err(self.say(match self.revision.cmp(&CONTRACT_REVISION) {
            std::cmp::Ordering::Less => {
                // A host whose revision should already have the capability is not helped by the
                // release that introduced it. The release of Veranda's own contract has it.
                let needed = if since > self.revision {
                    since
                } else {
                    CONTRACT_REVISION
                };
                Unavailable::update_subyard(first_release(needed), &self.version)
            }
            std::cmp::Ordering::Equal => Unavailable::not_offered(),
            std::cmp::Ordering::Greater => Unavailable::update_veranda(),
        }))
    }
}

#[cfg(test)]
#[path = "functions_tests.rs"]
mod tests;
