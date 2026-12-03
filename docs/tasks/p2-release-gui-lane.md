# Lane for the GUI release test

**Goal:** `dev/e2e/veranda-release-gui.py`, which covers engine admission and refusal texts, runs
regularly as its own lane and on branch dispatches.
**Status:** not started.

## Facts
- The helper's self-tests (`--summary-self-test`, `--growth-self-test`,
  `--wayland-growth-self-test`) already run in `native.yml` (`Linux GTK desktop`) with the system
  Python, which has PyGObject for AT-SPI.
- `refusal_text` reads `contract.minimumRevision` (3) from `compatibility.json`.
  Engines without `contractRevision` or reporting a lower revision are refused.
  `dev/engines.json` locks only 0.34.0, which serves both current and previous lanes
  and reports revision 3. A refused-release scenario needs a published older engine
  without revision reporting, locked with its SHA-256 values.
- New lanes follow the existing ones: a name, engine and options in `LANES` of
  `dev/ci/plan-e2e.py`, and the shared GUI build and runner preparation in `e2e.yml`.
- In Subyard it ran only on a leased VM through `dev/e2e/veranda-owner.sh` with
  `SUBYARD_E2E_VERANDA_RELEASE_GUI_ONLY=1`.
- Its case matrix pairs Veranda and engine versions 0.1.0 and 0.1.1; neither reports the required
  contract revision.

## Steps
1. [ ] Make the matrix, including the `--growth` and `--wayland-growth` modes, use an admitted
   engine reporting at least the minimum contract revision and one without a revision or
   reporting a lower revision.
2. [ ] Declare the lane in `.github/workflows/e2e.yml` and `dev/ci/plan-e2e.py`; build the GUI
   and get the engine as the `x11` lane does.
3. [ ] Run it on a branch.

## Acceptance
- The lane passes on the current and previous engine.
