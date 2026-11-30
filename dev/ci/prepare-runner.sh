#!/usr/bin/env bash
# Prepares a disposable GitHub-hosted runner for a physical lane (dev/e2e/veranda-short.sh): the
# released Phase 1 installer then installs Incus, and the lane creates a temporary container yard
# under the runner's home. Ported from the runner preparation of Subyard's Periodic E2E, without
# what only its VM pool needed (KVM, vsock, freeing disk).
set -euo pipefail

die() { printf 'prepare-runner: %s\n' "$*" >&2; exit 2; }

{ [ "${GITHUB_ACTIONS:-}" = true ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ]; } \
  || die 'refusing to change the host outside a disposable GitHub-hosted runner'

# The installer needs ACL tools, jq and flock; the lanes need SSH and curl for the Incus keyring.
bash "$(dirname "${BASH_SOURCE[0]}")/apt-install.sh" -qq --no-install-recommends \
  acl ca-certificates curl jq openssh-client openssh-server util-linux

# Hosted images grant runner access to future homes through a default ACL. Fixture homes must
# keep their own creation modes.
sudo -n setfacl -k /home
# Ubuntu restricts unprivileged user namespaces through AppArmor; Incus containers need them.
if sysctl -n kernel.apparmor_restrict_unprivileged_userns >/dev/null 2>&1; then
  sudo -n sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
fi
# Unprivileged containers must traverse the storage pool under this home.
sudo -n chmod 0711 "$HOME"
# Docker sets the FORWARD policy to DROP, which cuts the Incus bridge off the network.
sudo -n systemctl stop docker.socket docker.service containerd.service
sudo -n systemctl disable docker.socket docker.service containerd.service
sudo -n ip link delete docker0 2>/dev/null || true
sudo -n iptables -P FORWARD ACCEPT
sudo -n iptables -F DOCKER-USER 2>/dev/null || true
df -h / "$HOME"
