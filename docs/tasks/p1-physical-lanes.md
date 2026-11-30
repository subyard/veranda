# Physical desktop lanes against released engines

**Goal:** the native GUI scenarios that ran in Subyard's Periodic E2E run in this repository's CI
on schedule and by dispatch, directly on hosted runners, against released engines, with the same
results.
**Status:** runner preparation and the workflow are written; not run yet.

## Facts
- [Decision](../decisions.md#testing): lanes run on the hosted runner itself (a disposable VM per
  job), install the engine from the release assets with the release installer, and keep the
  harness helpers they need in this repository.
- Scenarios: `desktop/wayland-short.py` (read, refresh and close on a 20-yard, 200-project fleet;
  `--remote` loopback SSH onboarding, trust, repair and restore; `--ui` typed pages, plan and
  discard; `--ime` Hangul preedit), driven by `desktop/wayland-input.py`, through
  `dev/e2e/veranda-short.sh GUI ENGINE_VERSION`.
- [`.github/workflows/e2e.yml`](../../.github/workflows/e2e.yml) builds the GUI, then runs the
  lanes in [Physical lanes](../development.md#physical-lanes): `x11`, `wayland` and
  `x11-previous` daily, `x11-remote-ui` and `wayland-ime` only when a dispatch names them.
- A lane: `dev/ci/prepare-runner.sh` (apt through `dev/ci/apt-install.sh`, no default ACL on
  `/home`, unprivileged user namespaces allowed, `$HOME` 0711, Docker stopped and `FORWARD`
  accepted); `dev/fetch-engines.py --release` stages the locked archive with its sidecars and
  `subyard-install-runtime-release.sh`, which must equal the archive's copy; the archive's
  `scripts/01-install-incus.sh --yes --zabbly` with an explicit engine context; then
  `prepared_platform` installs the archive with that installer, checks the installed
  `bin/yard-engine` bytes, migrates, and runs a temporary container yard `init`/`teardown`.
- The GUI gets the released runtime: `state/bin/yard` links to its `bin/yard` launcher,
  `YARD_ENGINE_PATH` is its `bin/yard-engine` and `SUBYARD_REPOSITORY_ROOT` the runtime.
- `dev/e2e/loopback-sshd.sh` is a copy of Subyard's `tests/helpers/loopback-sshd.sh` (MIT).
  `PerSourcePenalties` is set only when the runner's sshd knows it; OpenSSH 9.6 on Ubuntu 24.04
  does not.
- Not proved before a run: Zabbly Incus and a `images:debian/13` container on a hosted runner
  with this preparation; the Wayland tools (labwc, wlrctl, wtype, grim) and IME packages on
  Ubuntu 24.04 with GTK 4.14 (Debian 13 was the guest before).
- `--prepared-assets` still validates helpers from a Subyard `.build/profiles` and installs with
  `scripts/install-runtime-release.sh` from the checkout; no lane uses it.
- Results in Subyard at the time of the move: `x11`, `wayland` and `x11-remote-ui` pass
  ([run 46260686527](https://github.com/subyard/subyard/actions/runs/46260686527));
  `wayland-ime` fails the same way in three runs: `physical-action-ime` /
  `ime-two-set-composition`, `ime_preedit_committed_early` (after Shift+Space, typing `r` into the
  field gives ASCII `r` instead of a Hangul preedit; IBus is ready).

## Steps
1. [ ] Dispatch every lane on the branch (`gh workflow run e2e.yml --ref BRANCH -f lanes='x11
   wayland x11-previous x11-remote-ui wayland-ime'`), fix what the hosted runner breaks, and
   compare with the results above.

## Acceptance
- `x11`, `wayland` and `x11-remote-ui` pass; `wayland-ime` fails with the known failure or passes.
