# Finish moving Veranda out of the Subyard repository

**Goal:** Veranda is tested here against released Subyard engines only, so that Subyard can remove
its copy.
**Status:** in progress. The code, tooling and CI are here, tested against 0.32.0 and 0.33.0 with the
contract mirror pinned to `v0.33.0`; Subyard still has its copy.

## Facts
- The code was imported from subyard/subyard at `ed92cc1870874049235f28e858c605e7996cfa57`
  without history.
- [`dev/engines.json`](../../dev/engines.json) locks the engines and the contract ref; see
  [development](../development.md#contract-and-engines).
- Subyard does not publish the contract as a release asset yet; `dev/check-contract.py` reads the
  source archive of the ref.

## Steps
1. [x] Lock 0.32.0 and 0.33.0 and pin the contract to `v0.33.0`; the mirror matches.
2. [ ] Prepare the Subyard branch that removes Veranda and its tooling, for Subyard maintainers to
   merge.

## Acceptance
- CI is green on every platform against both locked engines; the Subyard branch is handed over.
