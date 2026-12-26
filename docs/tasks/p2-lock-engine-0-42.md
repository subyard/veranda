# Test against Subyard 0.42.1

**Goal:** CI proves that Veranda works with the latest released Subyard.
**Status:** not started

## Facts
- `dev/engines.json` pins the contract at v0.41.0 and the engines 0.39.0 and 0.41.0. The latest
  release is 0.42.1.
- The contract is the same from 0.39.0 to 0.42.1 (revision 6), so the mirror does not change. The
  engine itself did change, and no check covers these releases.

## Steps
1. [ ] Make 0.42.1 the newest engine with the SHA-256 of both archives; move the contract ref to
   v0.42.1. The oldest engine and `refusedEngine` stay.
2. [ ] Update the versions named in `docs/development.md` and `docs/decisions.md`.

## Acceptance
- `native.yml` and the default `e2e.yml` lanes pass with 0.42.1 as the current engine.
- Drop this task if Subyard 0.43.0 is released before it starts:
  [p2-contract-revision-7.md](p2-contract-revision-7.md) covers it then.
