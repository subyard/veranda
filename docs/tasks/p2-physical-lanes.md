# Physical desktop lanes against released engines

**Goal:** the native GUI scenarios that ran in Subyard's Periodic E2E run in this repository's CI
on schedule, against released engines, with the same results.
**Status:** not started; needs [p1-import-veranda](p1-import-veranda.md).

## Facts
- Scenarios: `desktop/wayland-short.py` through `dev/e2e/veranda-short.sh`; the GUI is built by a
  bundle job.
- The harness (`dev/agent-e2e.sh`, `dev/ci/periodic-e2e.sh`) stays in Subyard; lanes check it out
  at the pinned tag and install the engine in the guest with the release installer.
- Results in Subyard at the time of the move: `x11`, `wayland` and `x11-remote-ui` pass
  ([run 46260686527](https://github.com/subyard/subyard/actions/runs/46260686527));
  `wayland-ime` fails the same way in three runs: `physical-action-ime` /
  `ime-two-set-composition`, `ime_preedit_committed_early` (after Shift+Space, typing `r` into the
  field gives ASCII `r` instead of a Hangul preedit; IBus is ready).

## Steps
1. [ ] Scheduled workflow with lanes: `x11` and `wayland` on the current engine line, `x11` on the
   previous `.0`; `x11-remote-ui` and `wayland-ime` on demand on the current line.
2. [ ] Run on a branch and compare with the results above.

## Acceptance
- `x11`, `wayland` and `x11-remote-ui` pass; `wayland-ime` fails with the known failure or passes.
