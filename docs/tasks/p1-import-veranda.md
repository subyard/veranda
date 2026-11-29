# Import Veranda from the Subyard repository

**Goal:** Veranda builds, runs and is tested in this repository against published Subyard releases,
so that Subyard can remove its copy.
**Status:** not started.

## Facts
- Source: `veranda/` in subyard/subyard (client, desktop, contract mirror, `compatibility.json`,
  assets), its tooling (`dev/*veranda*`, `dev/e2e/veranda-*`, `dev/cargo*`), `docs/veranda/`, and
  the workflows `veranda.yml` and `veranda-macos.yml`. Subyard keeps `api/yard-rpc/v1` and its
  RPC server.
- History is not carried over; the import commit names the source commit.
- The host-free Rust test `current_go_engine_negotiates_with_native_rust_client_and_refuses_version_skew`
  (`client/src/transport_tests.rs`) builds the engine from Subyard source with `go build ./cmd/yard`.
- The Subyard release runtime archive serves `bin/yard rpc --stdio` without setup
  ([decisions](../decisions.md#testing)). Releases do not publish the contract yet.

## Steps
1. [ ] Import the code and tooling in one commit at the repository root (`client/`, `desktop/`,
   `contract/`, `dev/`, `docs/veranda/`); fix paths; keep `bash dev/check.sh` green.
2. [ ] Replace the Go build in host-free tests with the release engine: a lock file with versions
   and archive SHA-256 per architecture, a fetcher into `.build/`, both locked engines in the test.
3. [ ] Check that `contract/yard-rpc/v1` matches `api/yard-rpc/v1` at the pinned Subyard tag, until
   Subyard publishes the contract as a release asset.
4. [ ] CI: Rust format, Clippy and tests on Linux x86_64 and arm64 and on Windows; the GTK desktop
   on Linux under Xvfb; macOS nightly; CodeQL for Rust; Dependabot for Cargo; a daily dependency
   audit.
5. [ ] Prepare the Subyard branch that removes Veranda and its tooling, for Subyard maintainers to
   merge once Veranda works here.

## Acceptance
- CI is green on every platform; the client passes against both locked engines.
