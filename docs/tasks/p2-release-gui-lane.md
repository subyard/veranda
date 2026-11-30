# Lane for the GUI release test

**Goal:** `dev/e2e/veranda-release-gui.py`, which covers engine admission and refusal texts, runs
regularly as its own lane and on branch dispatches.
**Status:** not started.

## Facts
- In Subyard it ran only on a leased VM through `dev/e2e/veranda-owner.sh` with
  `SUBYARD_E2E_VERANDA_RELEASE_GUI_ONLY=1`.
- Its case matrix pairs Veranda and engine versions 0.1.0 and 0.1.1; both are below the minimum
  engine release.

## Steps
1. [ ] Make the matrix, including the `--growth` and `--wayland-growth` modes, use an admitted
   engine release and one below the minimum.
2. [ ] Declare the lane in `.github/workflows/e2e.yml` and `dev/ci/plan-e2e.py`; build the GUI
   and get the engine as the `x11` lane does.
3. [ ] Run it on a branch.

## Acceptance
- The lane passes on the current and previous engine.
