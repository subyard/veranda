# Compatibility policy v2

**Goal:** `compatibility.json` and the client follow the [compatibility decisions](../decisions.md#compatibility-with-subyard):
admission by protocol range and required capabilities, contract revisions as test columns.
**Status:** not started; needs [p1-import-veranda](p1-import-veranda.md) and Subyard reporting the
contract revision.

## Facts
- `compatibility.json` currently uses an engine window (`engineLines`, `productVersionPolicy:
  "engine-window"`); `contract/previous-engine/` holds the previous line's fixtures.
- Subyard plans to number contract revisions from its releases (r1 = 0.32.0, r2 = 0.33) and to
  report `contractRevision` in `rpc.negotiate` from 0.34.

## Steps
1. [ ] Schema v2: drop `engineLines`, the engine window and the own-version rule; add
   `contract: {revision, minimumRevision}`.
2. [ ] Move `contract/previous-engine/` to `contract/revisions/rN/`; generate the
   "Veranda × revision" test matrix from `since` and `deprecated`.
3. [ ] Show the engine version only in the UI, refusal texts and logs.

## Acceptance
- Host-free tests decode every revision's fixtures; the client admits a newer engine and refuses
  one below the lower bound with a clear text.
