//! What Veranda says for each refusal code of the contract. The owner's own text, its next step and
//! its command stay in the advanced details.
use crate::protocol::RefusalSource;

/// `{}` stands for the names that the refusal has, or for the word without a name.
type Row = (&'static [&'static str], &'static str, &'static str);

const SETTING: &str = "A setting";
const ENVIRONMENT: &str = "An environment";
const TOOL: &str = "A coding tool";
const DAMAGED: &str = "The installed Subyard is incomplete or was changed. Update Subyard.";
const VALUE: &str = "{} has a value that Subyard does not accept. Correct it in the settings.";
const NETWORK: &str = "{} needs network access that Subyard does not allow for it. Turn it off.";
const TEST_MACHINES: &str =
    "The settings of the test machines have a value that Subyard does not accept.";

const CONFIG: &[Row] = &[
    (
        &[
            "access-kind-invalid",
            "dev-uid-negative",
            "home-not-absolute",
            "path-not-absolute",
            "path-not-normalized",
            "path-too-broad",
            "setting-numeric",
            "setting-positive-integer",
            "setting-positive-size",
            "setting-zero-one",
            "shift-mode-invalid",
            "source-invalid",
            "ssh-port-range",
            "yard-kind-invalid",
        ],
        SETTING,
        VALUE,
    ),
    (
        &["conflicting-command-settings"],
        "",
        "Two values for the same setting contradict each other.",
    ),
    (
        &["derived-port-source", "setting-canonical-port"],
        "",
        "A connection port is set in a place where Subyard does not read it. Set the connection port of the yard instead.",
    ),
    (
        &["port-collision"],
        "",
        "Two settings use the same port. Choose another port for one of them.",
    ),
    (
        &["block-storage-requires-size"],
        "",
        "This kind of storage needs a size. Set the size of the yard's storage.",
    ),
    (
        &["host-base-mismatch", "root-not-directory", "operator-home-required"],
        "",
        "A folder that Subyard needs on this host is missing or is not the expected one.",
    ),
    (
        &["dependency-directory-not-owned", "dependency-directory-unsafe"],
        "",
        "A folder that Subyard uses belongs to another account or can be changed by others.",
    ),
    (
        &["host-cpu-unavailable"],
        "",
        "Subyard cannot read the processors of this host.",
    ),
    (
        &["context-identity-required", "yard-name-required", "owner-yard-name-required"],
        "",
        "Subyard does not know which yard is meant. Refresh, then try again.",
    ),
    (
        &["unknown-yard"],
        "",
        "This host does not have that yard any more. Refresh the list of yards.",
    ),
    (
        &["yard-name-invalid"],
        "",
        "Subyard does not accept this name for a yard.",
    ),
    (
        &["exclusive-requires-named-yard", "profile-requires-dedicated-preset"],
        ENVIRONMENT,
        "{} needs a yard of its own. Create a new yard for it.",
    ),
    (
        &["owner-endpoint-required"],
        "",
        "The address of the host that owns this yard is missing in the settings.",
    ),
    (
        &["duplicate-integration", "duplicate-unknown-integration"],
        TOOL,
        "{} is listed twice in the settings.",
    ),
    (
        &["integration-retired"],
        TOOL,
        "{} is no longer part of Subyard. Turn it off.",
    ),
    (
        &["unknown-integration"],
        TOOL,
        "{} is not known to this Subyard. Turn it off, or update Subyard.",
    ),
    (
        &["role-forbids-coding-tools", "template-forbids-coding-tools"],
        "",
        "This kind of yard cannot have coding tools. Turn them off.",
    ),
    (
        &["role-forbids-setting", "role-requires-disabled"],
        SETTING,
        "{} is not allowed in this kind of yard. Reset it.",
    ),
    (
        &["role-permits-only-profile"],
        "",
        "This kind of yard can have only its own environment. Turn the others off.",
    ),
    (
        &["role-requires-yard-kind"],
        "",
        "The purpose of this yard needs another kind of yard: a container instead of a virtual machine, or the reverse.",
    ),
    (
        &["vm-features-require-vm"],
        SETTING,
        "{} works only in a yard that is a virtual machine.",
    ),
    (
        &["nested-e2e-vms-require-container"],
        "",
        "Test machines inside a yard work only in a yard that is a container.",
    ),
    (
        &[
            "e2e-vm-boot-timeout-range",
            "e2e-vm-cpu",
            "e2e-vm-disk-minimum",
            "e2e-vm-image-unsafe",
            "e2e-vm-slot-count-range",
        ],
        "",
        TEST_MACHINES,
    ),
    (
        &["profile-name-invalid"],
        "",
        "The settings name an environment in a form that Subyard does not accept.",
    ),
    (
        &["profile-requires-host-access"],
        ENVIRONMENT,
        "{} needs access to the host, which this yard does not allow. Turn it off, or use another yard.",
    ),
    (
        &[
            "profile-unsupported-egress-services",
            "profile-unsupported-host-access",
            "profile-unsupported-peers",
            "profile-unsupported-service-routes",
        ],
        ENVIRONMENT,
        NETWORK,
    ),
    (
        &["profile-unsupported-scope"],
        ENVIRONMENT,
        "{} cannot be used in this yard. Turn it off.",
    ),
    (
        &["resource-ingress-enabled"],
        "",
        "An app of this yard can still be reached from outside. Turn that off first.",
    ),
    (
        &["resource-shutdown-unverified"],
        "",
        "Subyard cannot confirm that an app of this yard has stopped. Stop the app first.",
    ),
    (
        &["shipped-package-symlink", "shipped-package-unavailable"],
        "",
        DAMAGED,
    ),
    (
        &["sync-manifest-invalid"],
        "",
        "The record of the shared settings on this host is damaged.",
    ),
    (
        &["sync-manifest-unsupported"],
        "",
        "The shared settings were saved by a newer Subyard. Update Subyard on this host.",
    ),
    (
        &["transaction-interrupted"],
        "",
        "An earlier change of the settings was interrupted and must be finished first.",
    ),
    (
        &["unknown-yard-template", "yard-template-invalid"],
        "",
        "The settings name a template for the yard that this Subyard does not have.",
    ),
];

const HOST: &[Row] = &[
    (
        &["config-checkout-dirty"],
        "",
        "This host has changes in its copy of the shared settings that were not saved.",
    ),
    (
        &["config-checkout-diverged"],
        "",
        "This host differs from the shared copy: both have new changes.",
    ),
    (
        &["config-git-auth"],
        "",
        "The Git server of the shared settings did not accept this host. Its key may be locked or may have no access.",
    ),
    (
        &["config-git-host-key"],
        "",
        "The Git server of the shared settings shows a key that this host does not know. Check the server before you trust it.",
    ),
    (
        &["config-git-key-locked"],
        "",
        "The key for the Git server of the shared settings is locked. Unlock it on this host, then try again.",
    ),
    (
        &["config-git-network"],
        "",
        "This host cannot reach the Git server of the shared settings. Check its network, then try again.",
    ),
    (
        &["incus-access-new-login"],
        "",
        "The account was given the right to manage yards, but it is still logged in without it. On this computer, log out and log in again. For a server, connect again.",
    ),
    (
        &["yard-ssh-active"],
        "",
        "An app or a terminal is still connected to the yard, from this computer or another one. Disconnect it in the app, such as Herdr or VS Code, or close it. Then try again.",
    ),
];

const GATE: &[Row] = &[
    (
        &["activation-ambiguous", "recovery-ambiguous"],
        "",
        "An update of Subyard stopped halfway, and Subyard cannot tell how far it came.",
    ),
    (
        &[
            "confirmation-required",
            "transition-required",
            "transition_required",
        ],
        "",
        "An update of Subyard on this host is not finished. Finish it first.",
    ),
    (
        &["dependency-unavailable"],
        "",
        "A part of the installed Subyard is not ready yet.",
    ),
    (
        &["journal-invalid", "registry-invalid"],
        "",
        "Subyard cannot read its own records on this host.",
    ),
    (
        &["migration-stale", "plan-stale"],
        "",
        "Something changed on this host in the meantime. Review a new plan.",
    ),
    (
        &["mutation_gate_failed"],
        "",
        "Subyard cannot check whether this host is ready for changes.",
    ),
    (&["operation-declined"], "", "The change was not confirmed."),
    (
        &["precondition-blocked"],
        "",
        "Something on this host must be done before Subyard accepts changes.",
    ),
    (
        &["recovery-pending"],
        "",
        "An update of Subyard was interrupted and must be finished first.",
    ),
    (
        &["resource-conflict"],
        "",
        "Something on this host that Subyard did not make is in its way.",
    ),
    (
        &["rollback-expired", "rollback-incompatible"],
        "",
        "Subyard cannot return to the version before.",
    ),
    (
        &["unsupported-epoch", "unsupported-kind"],
        "",
        "The data on this host belongs to another version of Subyard. Update Subyard.",
    ),
    (
        &["verification-failed"],
        "",
        "Subyard made the change, but its check afterwards failed.",
    ),
];

/// `None` for a code without a text: an unknown one, and the refused administrator rights, whose
/// words depend on how the password was asked for.
pub(crate) fn text(source: &RefusalSource, code: &str, names: &[String]) -> Option<String> {
    let table = match source {
        RefusalSource::Config => CONFIG,
        RefusalSource::Host => HOST,
        RefusalSource::ReleaseGate => GATE,
        RefusalSource::Unknown(_) => return None,
    };
    let (_, word, text) = table.iter().find(|(codes, ..)| codes.contains(&code))?;
    // Names in capitals are those of settings, which only advanced details show.
    let names: Vec<_> = names
        .iter()
        .filter(|name| !name.bytes().any(|byte| byte.is_ascii_uppercase()))
        .map(String::as_str)
        .collect();
    let subject = match (&names[..], *word) {
        ([one], word) if word != SETTING => format!("“{one}”"),
        (_, word) => word.into(),
    };
    Some(text.replace("{}", &subject))
}

#[cfg(test)]
pub(crate) fn listed(source: &RefusalSource) -> Vec<&'static str> {
    let table = match source {
        RefusalSource::Config => CONFIG,
        RefusalSource::Host => HOST,
        _ => GATE,
    };
    table
        .iter()
        .flat_map(|(codes, ..)| *codes)
        .copied()
        .collect()
}
