//! Contract-wide response limits and open wire vocabulary.
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const MAX_ARRAY_ITEMS: usize = 1024;

// Keep the owner's spelling for diagnostics/serialization. Presentation uses
// label(), so future values never masquerade as facts this client understands.
macro_rules! open_enum {
    ($name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
            Unknown(String),
        }
        impl $name {
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $wire,)+
                    Self::Unknown(raw) => raw,
                }
            }
            pub fn label(&self) -> &str {
                match self {
                    Self::Unknown(_) => "unknown",
                    _ => self.as_str(),
                }
            }
        }
        impl From<String> for $name {
            fn from(raw: String) -> Self {
                match raw.as_str() {
                    $($wire => Self::$variant,)+
                    _ => Self::Unknown(raw),
                }
            }
        }
        impl From<&str> for $name {
            fn from(raw: &str) -> Self { raw.to_owned().into() }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer).map(Self::from)
            }
        }
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }
    };
}

open_enum!(SettingKind { Scalar => "scalar", File => "file" });
open_enum!(SettingType {
    String => "string", Boolean => "boolean", Integer => "integer", Port => "port",
    Size => "size", Name => "name", NameList => "name-list", AbsolutePath => "absolute-path",
    RelativePath => "relative-path", ImageReference => "image-reference", Multiline => "multiline",
    MountList => "mount-list", LinkList => "link-list", Executable => "executable",
    RegularFile => "regular-file", Sha256 => "sha256", Version => "version", Ipv4 => "ipv4",
    Interface => "interface"
});
open_enum!(SettingScope {
    Shipped => "shipped", Shared => "shared", Host => "host", Yard => "yard", Command => "command"
});
open_enum!(SettingApplication {
    NextCommand => "next command", YardInit => "yard init", ConfigApply => "config apply"
});
open_enum!(ProvenanceStatus { Effective => "effective", Overridden => "overridden", Unset => "unset" });
open_enum!(ProvisionScope { Shared => "shared", Dedicated => "dedicated" });
open_enum!(Eligibility {
    Allowed => "allowed", ExclusiveRole => "exclusive-role", DedicatedRoleRequired => "dedicated-role-required",
    LifecycleOnly => "lifecycle-only", PolicyDisabled => "policy-disabled"
});
open_enum!(Convergence {
    Unavailable => "unknown", NotApplicable => "not-applicable", Current => "current", ChangesRequired => "changes-required"
});
open_enum!(ProfileDiagnostic {
    NotSelected => "not-selected", RoleRestricted => "role-restricted", YardUnavailable => "yard-unavailable",
    YardNotRunning => "yard-not-running", CheckUnavailable => "check-unavailable"
});
open_enum!(YardKind { Container => "container", Vm => "vm" });
open_enum!(YardRole { InfrastructureService => "infrastructure-service" });
open_enum!(ReadinessStatus {
    Ready => "ready", MigrationRequired => "migration-required", Recovering => "recovering",
    OperatorActionRequired => "operator-action-required", Unavailable => "unknown"
});
open_enum!(Automation { Manual => "manual" });
open_enum!(SyncRegistration { Configured => "configured", NotConfigured => "not-configured", Broken => "broken" });
open_enum!(CredentialState { Available => "available", Unavailable => "unavailable" });
open_enum!(PlanTarget { LocalController => "local-controller", LocalOwner => "local-owner", RemoteOwner => "remote-owner" });
open_enum!(AssessmentEffect {
    Read => "read", Session => "session", BoundedWrite => "bounded-write", Mutation => "mutation", Destruction => "destruction"
});
open_enum!(Impact {
    LocalMetadata => "local-metadata", YardRuntime => "yard-runtime", HostOs => "host-os",
    HostNetwork => "host-network", HostIncus => "host-incus", Security => "security", Trust => "trust",
    Access => "access", ExternalSystem => "external-system", SharedWorkload => "shared-workload", PersistentData => "persistent-data"
});
open_enum!(Recovery { NotNeeded => "not-needed", Reversible => "reversible", Recreatable => "recreatable", Irreversible => "irreversible" });
open_enum!(RefusalSource { Config => "config", ReleaseGate => "release-gate" });
open_enum!(SessionKind { Shell => "shell", Resources => "resources", Vscode => "vscode" });
open_enum!(SessionScope { Yard => "yard", Host => "host" });

open_enum!(DesktopAuthentication { AuthorizedAgentKey => "already-authorized-desktop-agent-key" });

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "u32", into = "u32")]
pub enum DescriptorVersion {
    V1,
    Unknown(u32),
}
impl From<u32> for DescriptorVersion {
    fn from(value: u32) -> Self {
        if value == 1 {
            Self::V1
        } else {
            Self::Unknown(value)
        }
    }
}
impl From<DescriptorVersion> for u32 {
    fn from(value: DescriptorVersion) -> Self {
        match value {
            DescriptorVersion::V1 => 1,
            DescriptorVersion::Unknown(raw) => raw,
        }
    }
}
impl DescriptorVersion {
    pub fn label(&self) -> &str {
        match self {
            Self::V1 => "1",
            Self::Unknown(_) => "unknown",
        }
    }
}
