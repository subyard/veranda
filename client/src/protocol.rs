//! Contract-wide response limits and open wire vocabulary.
use serde::de::{value::MapAccessDeserializer, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{fmt, marker::PhantomData};

pub const MAX_ARRAY_ITEMS: usize = 1024;

/// A value that must be a JSON object. A derived structure alone also reads an array, by the order
/// of its fields, which the contract never sends.
pub(crate) struct Object<T>(pub(crate) T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Members<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Members<T> {
            type Value = Object<T>;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, members: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(members)).map(Object)
            }
        }
        deserializer.deserialize_map(Members(PhantomData))
    }
}

pub(crate) fn objects<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    let items = Vec::<Object<T>>::deserialize(deserializer)?;
    Ok(items.into_iter().map(|Object(item)| item).collect())
}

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

open_enum!(ReadinessFreshness {
    Absent => "absent", Outdated => "outdated", Stale => "stale", Current => "current"
});
open_enum!(RecordKind { Security => "security", Resource => "resource" });
open_enum!(RecordState {
    Ready => "ready", Drift => "drift", Undetermined => "unknown", Absent => "absent"
});
open_enum!(NetworkConvergence {
    Converged => "converged", Drifted => "drifted", Undetermined => "unknown"
});
open_enum!(ResourceState {
    Up => "up", Down => "down", Absent => "absent", Undetermined => "unknown"
});
open_enum!(UnsupportedCode {
    YardKind => "yard-kind", ExclusiveRole => "exclusive-role",
    DedicatedRoleRequired => "dedicated-role-required", LifecycleOnly => "lifecycle-only",
    PolicyDisabled => "policy-disabled"
});
open_enum!(AppKind { SshMachine => "ssh-machine", PairingLink => "pairing-link" });
open_enum!(AppRoute { Tailscale => "tailscale", Loopback => "loopback" });
open_enum!(AccessStatus { Active => "active", Stale => "stale", Changed => "changed" });
open_enum!(ProjectMode { Copied => "sync", Cloned => "clone", Bound => "bind" });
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
open_enum!(SelectionAction {
    Default => "default", List => "list", Excluded => "excluded", Add => "add", Remove => "remove"
});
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
open_enum!(Automation { Manual => "manual" });
open_enum!(SyncRegistration { Configured => "configured", NotConfigured => "not-configured", Broken => "broken" });
open_enum!(CredentialState { Available => "available", Unavailable => "unavailable" });
open_enum!(PostQuantum { Yes => "yes", No => "no", Pending => "pending", Conflict => "conflict" });
open_enum!(SyncFailure {
    Unreachable => "unreachable", Busy => "busy", UnverifiedHistory => "unverified-history", Other => "other"
});
open_enum!(PlanTarget { LocalController => "local-controller", LocalOwner => "local-owner", RemoteOwner => "remote-owner" });
open_enum!(RootUse { None => "none", Required => "required", Conditional => "conditional" });
open_enum!(RootAuthorization { Ready => "ready", Prompt => "prompt", Unavailable => "unavailable" });
open_enum!(PlanRecovery {
    NotNeeded => "not-needed", Reversible => "reversible", Recreatable => "recreatable",
    Irreversible => "irreversible"
});
open_enum!(NoAuthorization { NoHelper => "no-helper", UnsafeHelper => "unsafe-helper", NoSudo => "no-sudo" });
open_enum!(RefusalSource { Config => "config", ReleaseGate => "release-gate", Host => "host" });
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
