# Decisions

Current decisions only. Change an entry in place when a decision changes.

## Repository

- Veranda lives in its own public repository, separate from Subyard. Subyard keeps the Yard RPC
  contract (`api/yard-rpc/v1`) and its server; Veranda keeps the client, the desktop app, their
  tooling and tests.
- Veranda has its own version and tags. There is no shared version with Subyard.

## Compatibility with Subyard

- Compatibility is by API, not by Subyard release. The protocol range (`protocolMin`/`protocolMax`)
  and contract revision (at least 3, required in negotiation) are hard admission. A required capability admits the
  engine; a feature capability enables a function. The engine version is only shown in the UI,
  refusal texts and logs.
- A contract revision is a column of the compatibility matrix and a fixture set, not a runtime
  branch. The "Veranda × revision" matrix is generated from `since` and `deprecated`.
- An older Veranda admits newer engines, with no upper bound. The lower bound is contract
  revision 3, first shipped in Subyard 0.34.0. Subyard removes a capability no earlier than two
  minor lines after it is deprecated.

## Testing

- Veranda is tested only in this repository's CI, against published Subyard releases. A lock file
  pins the oldest and newest engines under test (both 0.34.0 until the next release), with the
  SHA-256 of each archive per architecture. Bumping it is a scheduled pull request.
- Subyard does not run Veranda tests and is not gated by them. Subyard is responsible for providing
  the API and not breaking it.
- Host-free CI runs the engine from the runtime archive `subyard-<version>-linux-<arch>.tar.gz`
  (verified with its `.sha256`), extracted to a private prefix and started as
  `<prefix>/bin/yard rpc --stdio` with an empty `HOME`; no installer, setup or Incus. The bare
  `yard-<version>-linux-<arch>` asset does not run on its own.
- Physical lanes run directly on the hosted runner, which is a disposable VM per job: the engine
  is installed from the release assets with the release installer, and the few harness helpers
  the lanes need live in this repository; no Subyard VM pool or leased VM. X11 and Wayland run on
  the current line, X11 also on the oldest locked release; remote UI and IME run on demand on the current
  line.
