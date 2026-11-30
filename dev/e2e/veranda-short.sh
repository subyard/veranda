#!/usr/bin/env bash
# Veranda X11/Wayland SHORT on a disposable machine: a GitHub-hosted runner (.github/workflows/e2e.yml)
# or a leased Subyard E2E VM. Stages the locked release assets of ENGINE_VERSION with
# dev/fetch-engines.py --release, installs Incus with the release's Phase 1 installer, and runs
# desktop/wayland-short.py in a fresh session that holds the new incus-admin group.
# Usage: veranda-short.sh GUI ENGINE_VERSION [wayland-short.py options...]
set -euo pipefail

die() { printf 'veranda-short: %s\n' "$*" >&2; exit 2; }

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
if [ "${GITHUB_ACTIONS:-}" = true ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ]; then
  :
elif [ "${SUBYARD_E2E_VM:-}" = 1 ] && [ -r /run/subyard-e2e-lease.json ]; then
  :
else
  die 'run on an allocated VM or a hosted runner'
fi
[ "$#" -ge 2 ] || die 'usage: veranda-short.sh GUI ENGINE_VERSION [wayland-short.py options...]'
gui="$1" version="$2"
shift 2
{ [ -f "$gui" ] && [ ! -L "$gui" ]; } || die "the GUI is not a plain file: $gui"

operator="$(id -un)"
operator_home="$(getent passwd "$operator" | cut -d: -f6)"
install -d -m 0700 "$root/.build"
stage="$(mktemp -d "$root/.build/veranda-short.XXXXXX")"
# An independent executable copy: artifact downloads drop the mode, and the SHORT wants one link.
install -m 0755 "$gui" "$stage/veranda"
engine="$(python3 "$root/dev/fetch-engines.py" --release "$version" "$stage/release")"
runtime="$stage/release/runtime"
reported="$("$runtime/bin/yard" version)"
[ "$reported" = "yard $version" ] || die "the staged runtime reports '$reported', not yard $version"

# The engine context the Phase 1 installer requires. A released runtime has no configured owner
# yet, so this passes the values a test context sets, under a private bootstrap root.
bootstrap="$stage/incus-bootstrap"
install -d -m 0700 "$bootstrap" "$bootstrap/config" "$bootstrap/subyard" "$bootstrap/owner-locks"
export SUBYARD_USER="$operator" SUBYARD_OPERATOR_HOME="$operator_home"
export SUBYARD_CONFIG_DIR="$bootstrap/public-config" SUBYARD_CONFIG_HOME="$bootstrap/config"
export SUBYARD_HOME="$bootstrap/subyard" SUBYARD_OWNER_LOCK_ROOT="$bootstrap/owner-locks"
export SUBYARD_STATE_DIR="$SUBYARD_HOME/state"
export SUBYARD_ENGINE_CONTEXT=1 SUBYARD_ENGINE_CONTEXT_SCHEMA=1 SUBYARD_CONFIG_LOADED=1
# wayland-short.py prepares its platform on this pool path.
export STORAGE_PATH="$operator_home/.cache/subyard-e2e-platform/incus/incus/storage"
export HOST_BASE="$bootstrap/host-data" RESTRICTED_DISK_PATHS="$bootstrap/host-data"
export YARD_KIND=container SHIFT_MODE=shift FORWARD_SSH_AGENT=0 DEV_SUDO=no DEV_UID=1000
export NESTED_E2E_VMS=0 INCUS_PROJECT=subyard INCUS_BRIDGE=incusbr0 YARD_INSTANCE_NAME=yard
export ACCESS_KIND=local SSH_HOST=yard DEV_USER=dev SSH_PORT=2222
SUBYARD_INSTALLATION_CONTEXT="$(python3 -c '
import json, os
v = os.environ
print(json.dumps({"yardName": "default", "accessKind": "local", "yardKind": v["YARD_KIND"],
    "yardInstanceName": v["YARD_INSTANCE_NAME"], "incusProject": v["INCUS_PROJECT"],
    "incusBridge": v["INCUS_BRIDGE"], "sshHost": v["SSH_HOST"], "sshPort": int(v["SSH_PORT"]),
    "devUser": v["DEV_USER"], "devUid": int(v["DEV_UID"]), "shiftMode": v["SHIFT_MODE"],
    "paths": {"repositoryRoot": v["SUBYARD_CONFIG_DIR"], "configDir": v["SUBYARD_CONFIG_DIR"],
              "operatorHome": v["SUBYARD_OPERATOR_HOME"], "dataHome": v["SUBYARD_HOME"],
              "configHome": v["SUBYARD_CONFIG_HOME"], "hostBase": v["HOST_BASE"],
              "storagePath": v["STORAGE_PATH"], "stateDir": v["SUBYARD_STATE_DIR"]}},
    separators=(",", ":")))')"
export SUBYARD_INSTALLATION_CONTEXT
# The release's Phase 1 installer prepares Incus and enrolls the operator through the released
# engine; the helper then starts in a fresh session that holds the new group.
SUBYARD_DISPATCHER_PATH="$engine" bash "$runtime/scripts/01-install-incus.sh" --yes --zabbly
sudo -n runuser -u "$operator" -- env -i \
  HOME="$operator_home" USER="$operator" LOGNAME="$operator" PATH=/usr/local/bin:/usr/bin:/bin TMPDIR=/tmp \
  GITHUB_ACTIONS="${GITHUB_ACTIONS:-}" RUNNER_ENVIRONMENT="${RUNNER_ENVIRONMENT:-}" \
  SUBYARD_E2E_VM="${SUBYARD_E2E_VM:-}" SUBYARD_E2E_RUN_ID="${SUBYARD_E2E_RUN_ID:-}" SUBYARD_E2E_SLOT="${SUBYARD_E2E_SLOT:-}" \
  python3 "$root/desktop/wayland-short.py" "$stage/veranda" "$engine" "$@"
