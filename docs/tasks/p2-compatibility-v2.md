# Compatibility policy v2

**Goal:** `compatibility.json` and the client follow the [compatibility decisions](../decisions.md#compatibility-with-subyard):
admission by protocol range and required capabilities, contract revisions as test columns.
**Status:** blocked: needs Subyard reporting the contract revision.

## Facts
- `compatibility.json` schema 2 and `admit` in `client/src/compatibility.rs` admit by protocol
  range, required capabilities and a minimum engine release (`engine.minimum`, `ENGINE_MINIMUM`,
  0.32.0), with no upper bound ([engine admission](../development.md#engine-admission)).
- `contract/previous-engine/` holds the fixtures of the minimum release.
- Subyard plans to number contract revisions from its releases (r1 = 0.32.0, r2 = 0.33) and to
  report `contractRevision` in `rpc.negotiate` from 0.34.

## Steps
1. [ ] Replace `engine.minimum` with `contract: {revision, minimumRevision}` and admit by the
   reported contract revision; the engine version stays only in the UI, refusal texts and logs.
2. [ ] Move `contract/previous-engine/` to `contract/revisions/rN/`; generate the
   "Veranda × revision" test matrix from `since` and `deprecated`.

## Acceptance
- Host-free tests decode every revision's fixtures; the client admits a newer engine and refuses
  one below the minimum revision with a clear text.
