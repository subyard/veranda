# Lane for the GUI release test

**Goal:** `dev/e2e/veranda-release-gui.py`, which covers engine admission and refusal texts, runs
regularly as its own lane and on branch dispatches.
**Status:** not started; needs [p2-physical-lanes](p2-physical-lanes.md).

## Facts
- In Subyard it ran only on a leased VM through `dev/e2e/veranda-owner.sh` with
  `SUBYARD_E2E_VERANDA_RELEASE_GUI_ONLY=1`.

## Steps
1. [ ] Declare the lane; build the GUI and get the engine as the `x11` lane does.
2. [ ] Run it on a branch.

## Acceptance
- The lane passes on the current and previous engine.
