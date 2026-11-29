# Physical desktop lanes against released engines

**Goal:** the native GUI scenarios that ran in Subyard's Periodic E2E run in this repository's CI
on schedule and by dispatch, directly on hosted runners, against released engines, with the same
results.
**Status:** not started.

## Facts
- [Decision](../decisions.md#testing): lanes run on the hosted runner itself (a disposable VM per
  job), install the engine from the release assets with the release installer, and keep the
  harness helpers they need in this repository.
- Scenarios: `desktop/wayland-short.py` (read, refresh and close on a 20-yard, 200-project fleet;
  `--remote` loopback SSH onboarding, trust, repair and restore; `--ui` typed pages, plan and
  discard; `--ime` Hangul preedit), driven by `desktop/wayland-input.py`, through
  `dev/e2e/veranda-short.sh`.
- Subyard ran them on a plain `ubuntu-24.04` runner turned into a VM pool host, with a leased VM
  per lane; no secrets. The GUI came from a bundle job that built `desktop/` with cargo.
- Leftover leased-VM and Subyard-source assumptions:
  - `veranda-short.sh` and `wayland-short.py` require `SUBYARD_E2E_VM=1` and
    `/run/subyard-e2e-lease.json`.
  - `veranda-short.sh` runs Subyard's `dev/build-profiles.sh`, `tests/helpers/test-context.sh` and
    `scripts/01-install-incus.sh`.
  - `prepared_platform` in `dev/e2e/veranda-wayland-resources.py` packages the engine from source
    with `dev/package-engine.sh` before `scripts/install-runtime-release.sh`, `migrate` and a
    temporary container yard `init`/`teardown`.
  - `--remote` uses Subyard's `tests/helpers/loopback-sshd.sh` (55 lines).
- The runtime archive carries `bin/`, `config/`, `scripts/` (including `01-install-incus.sh` and
  `install-runtime-release.sh`) and `completions/`; the release also has `subyard-install.sh`.
- Debian 13 was the guest; hosted runners are Ubuntu 24.04 with GTK 4.14 (the supported baseline).
  The Wayland tools (labwc, wlrctl, wtype, grim) and IME packages on 24.04 are unchecked.
- Results in Subyard at the time of the move: `x11`, `wayland` and `x11-remote-ui` pass
  ([run 46260686527](https://github.com/subyard/subyard/actions/runs/46260686527));
  `wayland-ime` fails the same way in three runs: `physical-action-ime` /
  `ime-two-set-composition`, `ime_preedit_committed_early` (after Shift+Space, typing `r` into the
  field gives ASCII `r` instead of a Hangul preedit; IBus is ready).

## Steps
1. [ ] Runner preparation in this repository: Incus from the archive's `01-install-incus.sh`,
   the released runtime installed with the release installer, `loopback-sshd.sh` kept
   here; drop the lease checks and the source packaging from the lane scripts.
2. [ ] Workflow `e2e.yml`: build the GUI, then lanes `x11` and `wayland` on the current engine,
   `x11` on the previous `.0`, scheduled daily; `x11-remote-ui` and `wayland-ime` by dispatch.
3. [ ] Run on a branch and compare with the results above.

## Acceptance
- `x11`, `wayland` and `x11-remote-ui` pass; `wayland-ime` fails with the known failure or passes.
