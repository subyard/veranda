# Development

Veranda is Subyard's graphical client. The Go engine owns domain rules and operations;
the [native Rust client](../client/) handles RPC, local/SSH connections and pinned host keys.

The desktop shell uses GTK4 through gtk4-rs, with the existing Rust client in the GUI process.
Framework research and comparative measurements are complete; the
[native framework comparison](veranda/native-framework-comparison.md) preserves the alternatives.
Native UI implementation and desktop packages are in progress. The historical GTK measurement
used a C frontend with a Rust bridge; it does not establish the final gtk4-rs footprint.
The [GTK desktop](../desktop/README.md) implements supported Host/Yard pages,
Connect/trust, typed sessions, owner exact-plan review and nonsecret persistent drafts.
Its implementation notes describe the precise scope and remaining checks; native
UI delivery and acceptance remain incomplete.

## Native client checks

Host-free checks require Python 3 and stable Rust with Clippy/rustfmt (selected by
[`rust-toolchain.toml`](../rust-toolchain.toml)) for formatting, Clippy and tests:

```sh
python3 dev/check-veranda.py
```

This is the shared local and CI entrypoint. It runs the Python runner contract and
Linux probe, memory-accounting, packaging, Cargo cache and E2E helper tests (the memory evidence
and SHORT helpers) first, stopping on a failed prerequisite. On Linux it then checks the
[contract mirror](#contract-and-engines). Formatting,
Clippy and native tests follow in order, reporting all independent Rust failures. Use
`python3 dev/check-veranda.py --rust-only` to skip the Python prerequisites and the contract
check. The GTK desktop has its own checks in [desktop/README.md](../desktop/README.md); CI runs
both in `.github/workflows/native.yml`, and the GTK job also runs the release GUI self-tests with
the system Python, which has PyGObject and AT-SPI.

## Contract and engines

[`dev/engines.json`](../dev/engines.json) pins what Veranda is tested against:

- `engines`: released Subyard engines, by version and the SHA-256 of the runtime archive
  `subyard-VERSION-linux-ARCH.tar.gz` per architecture. `dev/fetch-engines.py` downloads and
  verifies them into `.build/engines/VERSION-linux-ARCH-DIGEST/` and prints `VERSION=PATH` for
  each. On Linux the native tests start each one with `bin/yard rpc --stdio` and negotiate with
  the client; `dev/check-veranda.py` passes them in `VERANDA_TEST_ENGINES`, which a direct
  `cargo test` on Linux needs too. If the download fails, the other tests still run and the
  check fails.
- `contract.ref`: the Subyard commit or tag whose `api/yard-rpc/v1` the mirror in
  [`contract/yard-rpc/v1/`](../contract/yard-rpc/v1/) must equal byte for byte.
  `dev/check-contract.py` compares them; the mirror is never edited by hand.

The resource probe `dev/measure-veranda.py` takes Subyard's shipped config and tools from
`VERANDA_SUBYARD_ROOT`: a Subyard checkout or an extracted engine from `.build/engines/`.

To move to a new Subyard release, take its runtime archive digests from the release page, update
`dev/engines.json`, copy `api/yard-rpc/v1` of the new ref into the mirror, run
`python3 dev/generate-vocabulary.py` and the checks.

## Physical lanes

[`.github/workflows/e2e.yml`](../.github/workflows/e2e.yml) runs the GTK desktop scenarios of
[`desktop/wayland-short.py`](../desktop/README.md#disposable-x11-and-wayland-short) on disposable
hosted runners against released engines from `dev/engines.json`. A build job builds the GUI; each
lane job prepares the runner with `dev/ci/prepare-runner.sh` and runs
`dev/e2e/veranda-short.sh`, which stages the release assets with
`dev/fetch-engines.py --release`, installs Incus with the release's Phase 1 installer and runs the
scenario. The lanes change the host, so they run only in CI, never locally. The default lanes run on
every pull request, daily and by dispatch.

| Lane | Engine | `wayland-short.py` options | Runs |
| --- | --- | --- | --- |
| `x11` | current (newest in `dev/engines.json`) | `--x11` | pull request, daily, dispatch |
| `wayland` | current | none | pull request, daily, dispatch |
| `x11-previous` | previous `.0` (oldest) | `--x11` | pull request, daily, dispatch |
| `x11-remote-ui` | current | `--x11 --remote --ui` | dispatch |
| `wayland-ime` | current | `--ime` | dispatch |

GitHub dispatches only workflows that exist on the default branch, so dispatch works once
`e2e.yml` is on `master`. Then name the lanes, space-separated; without `-f lanes` the default
ones run:

```sh
gh workflow run e2e.yml --ref BRANCH -f lanes='x11-remote-ui wayland-ime'
```

Each lane uploads its evidence as the artifact `e2e-LANE-VERSION`: `result.json`, the logs and
screenshots, and the full log `short.log`.

## Delivery gates

Linux supports local and remote Linux owners. Windows and macOS are remote clients.
Remote connections use the system SSH client and an existing SSH agent. Veranda admits
owners by [engine admission](#engine-admission).

Before shipping the native UI, complete UI/accessibility, resource, packaging and platform
acceptance. The [UX contract](veranda/README.md) and
[resource budgets](https://github.com/subyard/subyard/blob/ed92cc1870874049235f28e858c605e7996cfa57/docs/reference/control-plane-architecture.md#veranda-resource-budgets)
define those requirements. Native client checks establish backend behavior; desktop delivery
needs its own acceptance.

## Engine admission

Compatibility is by API, as the [decision](decisions.md#compatibility-with-subyard) records.
`admit` in [`client/src/compatibility.rs`](../client/src/compatibility.rs) admits an engine when:

- the Yard RPC `version` its `rpc.negotiate` reply speaks is Veranda's (`rpc` in
  [`compatibility.json`](../compatibility.json)); a reply whose `protocolMin`..`protocolMax`
  range does not contain its `version` is an invalid response;
- it advertises every required capability (`requiredCapabilities`); feature capabilities
  (`featureCapabilities`) only enable functions;
- its version is not below the minimum release, `engine.minimum` in `compatibility.json` and
  `ENGINE_MINIMUM` in the client. Only stable `MAJOR.MINOR.PATCH` versions, optionally with a
  `+build` suffix of dot-separated `[0-9A-Za-z-]` identifiers, are compared. A prerelease, such as a `0.1.0-dev` source build or a test
  build, and any other version are not compared.

There is no upper bound: an older Veranda admits newer engines. The engine version is otherwise
only shown in the UI, refusal texts and logs. The minimum release stands in for a contract
revision bound until the engine reports its contract revision.
[`contract/previous-engine/`](../contract/previous-engine/) holds the contract fixtures published
with the minimum release, and its `release.json` names that release. Host-free tests decode them
with the current client.

Response enum values are open except frame type/version, exact-plan effect and confirmation,
confirmation-request default, step decisions, schema/stepSchema and result schemaVersion.
Unrecognized values display as unknown, and unknown object members are ignored. Event ordering
uses sequence; revision is independent. RPC arrays share a 1024-item contract bound.

At the first release of a new Subyard minor line (for example 0.34.0), not at patch releases:

1. Set `engine.minimum` and `ENGINE_MINIMUM` to the `.0` release of the previous line (0.33.0).
2. Replace `contract/previous-engine/fixtures` with `api/yard-rpc/v1/fixtures` of that release in
   subyard/subyard, and set its version in `contract/previous-engine/release.json`.
3. Run `python3 dev/check-veranda.py --rust-only`. A required capability the minimum release
   lacks fails it; make that capability a feature capability instead.

