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
- The remote connection over SSH runs only with the GUI, in the `x11-remote-ui` lane of
  `e2e.yml`, by dispatch: `desktop/wayland-short.py --remote` starts a loopback sshd
  (`dev/e2e/loopback-sshd.sh`, `ssh_owner_argv` in `desktop/wayland-short.py`) and connects
  through it to the engine installed on the runner.
- Not run in CI: the same connection without the GUI, on every pull request. Parts:
  `desktop/ssh-fixture.py` (allowed `yard rpc --stdio` routes), the `Owner` client in
  `dev/e2e/veranda-owner.py`, the client SSH transport in `client/src/ssh.rs`.
- Stay on measurement VMs or with a real yard: resource budgets, `veranda-memory-research.py`,
  the release GUI growth modes, `veranda-native.sh` and `veranda-native-network.py` (nftables,
  network namespaces), `veranda-owner.sh` (writes Subyard-source fixtures).
- GUI lanes run in `.github/workflows/e2e.yml`; the release GUI matrix is
  [p2-release-gui-lane](p2-release-gui-lane.md).

## Steps
1. [ ] Add a GUI-free entrypoint, `dev/e2e/veranda-remote.sh ENGINE_VERSION`, modelled on
   `dev/e2e/veranda-short.sh`: stage and install the release with `dev/fetch-engines.py --release`,
   start `dev/e2e/loopback-sshd.sh`, then drive the client over the system SSH client and agent:
   typed trust, pinned host key, a changed host key refused, owner discovery. Host-free tests of
   its inputs go into `dev/ci/e2e-scripts-test.py`.
2. [ ] Declare it as lane `remote` in `dev/ci/plan-e2e.py` (default lanes, current and previous
   engine) and in `.github/workflows/e2e.yml` without the GUI build dependency.
3. [ ] Run it on the branch (temporary `push` trigger for the branch, removed before merge).

## Acceptance
- These checks run on every pull request or daily and pass against both locked engines.
