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
Linux probe, memory-accounting, packaging and Cargo cache tests first, stopping on a failed
prerequisite. On Linux it then checks the [contract mirror](#contract-and-engines). Formatting,
Clippy and native tests follow in order, reporting all independent Rust failures. Use
`python3 dev/check-veranda.py --rust-only` to skip the Python prerequisites and the contract
check. The GTK desktop has its own checks in [desktop/README.md](../desktop/README.md); CI runs
both in `.github/workflows/native.yml`.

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

## Delivery gates

Linux supports local and remote Linux owners. Windows and macOS are remote clients.
Remote connections use the system SSH client and an existing SSH agent. Veranda admits
owners in its [engine window](#engine-window).

Before shipping the native UI, complete UI/accessibility, resource, packaging and platform
acceptance. The [UX contract](veranda/README.md) and
[resource budgets](https://github.com/subyard/subyard/blob/ed92cc1870874049235f28e858c605e7996cfa57/docs/reference/control-plane-architecture.md#veranda-resource-budgets)
define those requirements. Native client checks establish backend behavior; desktop delivery
needs its own acceptance.

## Engine window

A Veranda release supports Subyard engines on its own release line and the previous
published line, as the [decision](https://github.com/subyard/subyard/blob/ed92cc1870874049235f28e858c605e7996cfa57/docs/reference/decisions-and-glossary.md#veranda-engine-window)
records. [`compatibility.json`](../compatibility.json) names both lines in `engineLines`;
`ENGINE_CURRENT_LINE` and `ENGINE_PREVIOUS_LINE` in
[`client/src/compatibility.rs`](../client/src/compatibility.rs) hold the same values.
[`contract/previous-engine/`](../contract/previous-engine/) holds the contract fixtures
published with the first release of the previous line, and its `release.json` names that
release. Host-free tests decode them with the current client.

When the first release of a new line starts (for example 0.34.0), not at patch releases:

1. Set `engineLines` and both constants to the new line and the line before it.
2. Replace `contract/previous-engine/fixtures` with `api/yard-rpc/v1/fixtures` of that
   previous line's first release in subyard/subyard, and set its version in
   `contract/previous-engine/release.json`.

3. Run `python3 dev/check-veranda.py --rust-only`. A required capability the previous line
   lacks fails it; make that capability a feature capability instead.

