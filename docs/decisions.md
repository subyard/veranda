# Decisions

Current decisions only. Change an entry in place when a decision changes.

## Repository

- Veranda lives in its own public repository, separate from Subyard. Subyard keeps the Yard RPC
  contract (`api/yard-rpc/v1`) and its server; Veranda keeps the client, the desktop app, their
  tooling and tests.
- Veranda has its own version and tags. There is no shared version with Subyard.

## Compatibility with Subyard

- Compatibility is by API, not by Subyard release. The protocol range (`protocolMin`/`protocolMax`)
  is hard admission. Capabilities are the only runtime gate: a required capability admits the
  engine, a feature capability enables a function. The engine version is only shown in the UI,
  refusal texts and logs.
- A contract revision is a column of the compatibility matrix and a fixture set, not a runtime
  branch. The "Veranda × revision" matrix is generated from `since` and `deprecated`.
- An older Veranda admits newer engines, with no upper bound. The lower bound is the `.0` release
  of the previous Subyard minor line. Subyard removes a capability no earlier than two minor lines
  after it is deprecated.

## Testing

- Veranda is tested only in this repository's CI, against published Subyard releases. A lock file
  pins the engines under test: the `.0` release of the previous minor line and the latest patch of
  the current one, with the SHA-256 of each archive per architecture. Bumping it is a scheduled
  pull request.
- Subyard does not run Veranda tests and is not gated by them. Subyard is responsible for providing
  the API and not breaking it.
- Host-free CI runs the engine from the runtime archive `subyard-<version>-linux-<arch>.tar.gz`
  (verified with its `.sha256`), extracted to a private prefix and started as
  `<prefix>/bin/yard rpc --stdio` with an empty `HOME`; no installer, setup or Incus. The bare
  `yard-<version>-linux-<arch>` asset does not run on its own.
- Physical lanes check out subyard/subyard at the pinned tag only for its test harness and install
  the engine in the guest with the release installer. X11 and Wayland run on the current line,
  X11 also on the previous `.0`; remote UI and IME run on demand on the current line.
