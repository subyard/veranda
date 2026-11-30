# Compatibility policy v2

**Goal:** Veranda admits exactly the engines that report Yard RPC contract revision 3 or newer
(Subyard 0.34 and later) and follows the revision 3 contract rules; `compatibility.json` and the
tests are keyed by contract revision, not by engine release.
**Status:** not started. Steps 1–3 can start now; steps 4–6 need the Subyard 0.34 release.

## Facts
- Subyard 0.34 ships contract revision 3: `rpc.negotiate` returns `contractRevision`, and the
  contract is a release asset `subyard-VERSION-yard-rpc-v1.tar.gz`. The rules are in the README of
  `api/yard-rpc/v1` in subyard/subyard.
- Operator decision: the minimum engine is 0.34 (revision 3). A reply without `contractRevision`
  is an unsupported engine; no compatibility with older engines and no special cases. This
  replaces the "previous minor line" lower bound in
  [decisions](../decisions.md#compatibility-with-subyard).
- Revision 3 rules:
  - Enumerated values are open: an unknown value is shown as unknown, not an invalid response.
    Closed lists only: frame `type`/`version`, exact-plan `effect`, `confirmation`,
    `confirmationRequest.default`, `steps[].decision`, `schema`, `stepSchema`, result
    `schemaVersion`.
  - Clients ignore unknown members; response schemas describe, they are not strict validation.
  - An event's `revision` need not equal its `sequence`.
  - Features stay capability-gated; the revision only tells which side is outdated; no upper
    bound.
  - Arrays are bounded at 1024 items.
- Current client: `admit` in `client/src/compatibility.rs` checks the protocol range, the
  `owner-inventory-v1` capability and `ENGINE_MINIMUM` (0.32.0, `engine.minimum` in
  `compatibility.json` schema 2). Private bounds: `client/src/transport.rs:452` (128
  capabilities), `client/src/client.rs:1703`, `:1735`, `:1783`, `:1809`, `:1820`, `:2157`, `:2180`
  (256 profiles, 128 resources, 512 settings, 128 aliases and choices, 256 steps).
  `contract/previous-engine/` holds the 0.32.0 fixtures; `dev/engines.json` locks 0.32.0 and
  0.33.0.

## Steps
1. [ ] Open enums: every enumerated response field outside the closed list decodes an unknown
   value into an `Unknown` variant that the UI shows as unknown (setting type, profile
   eligibility, diagnostic and convergence, readiness status, yard kind and role, assessment
   impacts, sync registration, automation). Host-free tests per field.
2. [ ] Events: accept `revision != sequence`; keep ordering by `sequence`. Test in
   `client/src/transport_tests.rs`.
3. [ ] Bounds: replace the private array bounds above with the contract bound of 1024.
4. [ ] Admission: `compatibility.json` schema 3 with `contract: {revision, minimumRevision: 3}`;
   `admit` refuses a missing or lower `contractRevision` with a clear text; remove
   `ENGINE_MINIMUM` and `engine.minimum`. Update the decision and
   [engine admission](../development.md#engine-admission).
5. [ ] Engines: lock 0.34.0 as both current and previous in `dev/engines.json` (contract ref
   `v0.34.0`), and add the next release as current when it ships; move the fixtures to
   `contract/revisions/r3/`.
6. [ ] Generate the "Veranda × revision" test matrix from `since` and `deprecated`; run the GUI
   lanes on the branch.

## Acceptance
- Host-free tests decode revision 3 fixtures with unknown enum values and members; the client
  admits 0.34 and newer and refuses an engine without `contractRevision` with a clear text.
- Base CI, including the GUI lanes, passes against the locked engines.
