# Find a fresh Subyard and use plain words

**Goal:** Veranda finds a Subyard that was just installed, and its texts are written for users
instead of engine developers.
**Status:** in progress

## Facts
- Design: [design/window.md](design/window.md#wording).
- The installer puts `yard` into `~/.local/bin` and extends `PATH` in shell start files. Veranda
  starts plain `yard` locally (`client/src/local_fleet.rs`) and `yard rpc --stdio` over SSH
  (`rpc_command` in `client/src/ssh.rs`), so it can miss a fresh installation.
- Raw setting names, identifiers, plan tags and commands appear in the ordinary interface.

## Steps
1. [x] Find the engine: `~/.local/bin/yard` locally; a fixed command without a login shell on a
   remote host.
2. [x] Plain wording. Raw setting names, identifiers, plan tags and commands move under "Show
   advanced details", off by default.
3. [x] One "cannot do this yet" block for functions that Subyard does not offer to clients; it names
   the reason and shows no command.

## Acceptance
- Works on a host where `yard` is only in `~/.local/bin`, locally and over SSH.
- No screen shows a command unless advanced details are on; a test checks the interface texts.
- Needs no new Subyard release.
