# Run more Veranda tests on hosted CI

**Goal:** every Veranda test that does not need a measurement VM or a real Subyard yard runs in
ordinary CI on hosted runners, against released engines.
**Status:** in progress.

## Facts
- `native.yml` runs `dev/check-veranda.py` (Python helper tests, the contract mirror, client fmt,
  Clippy and tests, including negotiation with the locked engines) on Linux amd64, arm64 and
  Windows, and the GTK desktop checks with the xvfb widget tests; `macos.yml` runs daily.
- `native.yml` also builds two ascending stable `.deb` fixture versions on Ubuntu 24.04 amd64,
  checks both with `dev/check-veranda-package.py --runtime-version`, and runs
  `dev/e2e/veranda-package.sh` for install, upgrade, rollback and isolated X11 GTK launch/close.
  The helper accepts disposable GitHub-hosted runners; allocated VMs still require their lease.
  The preinstalled build SDK means hosted dependency metrics are not clean-machine evidence.
- Not run in CI: a remote connection
  over SSH to a released engine without the GUI, for which there is no entrypoint yet
  (`desktop/ssh-fixture.py` and the `Owner` client in `dev/e2e/veranda-owner.py` are the parts).
- Stay on measurement VMs or with a real yard: resource budgets, `veranda-memory-research.py`,
  the release GUI growth modes, `veranda-native.sh` and `veranda-native-network.py` (nftables,
  network namespaces), `veranda-owner.sh` (writes Subyard-source fixtures).
- GUI lanes are [p1-physical-lanes](p1-physical-lanes.md); the release GUI matrix is
  [p2-release-gui-lane](p2-release-gui-lane.md).

## Steps
1. [ ] Remote connection test: loopback sshd, the system SSH client and agent, typed trust, pinned
   host key and owner discovery against each locked engine, with no GUI.

## Acceptance
- These checks run on every pull request or daily and pass against both locked engines.
