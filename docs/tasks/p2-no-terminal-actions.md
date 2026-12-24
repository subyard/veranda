# Replace commands and engine jargon with actions

**Goal:** Veranda never answers with a command to run. What the engine can already plan has a
button; what it cannot is said in plain words.
**Status:** not started

## Facts
- `operation.plan` admits more commands than Veranda offers. By the engine's code this includes
  `clone`, `remove`, `integration enable|disable`, `update`, `migrate`, `cleanup` and `teardown`; the
  contract fixtures do not pin them.
- Refusals carry a typed action, so a button can be built from it instead of a command text.
- The installer puts `yard` into `~/.local/bin` and extends `PATH` in shell start files. Veranda
  starts plain `yard` locally (`client/src/local_fleet.rs`) and `yard rpc --stdio` over SSH
  (`rpc_command` in `client/src/ssh.rs`), so it can miss a fresh installation. Subyard itself starts
  the remote engine through a login shell.

## Steps
1. [ ] Confirm each plan above against the oldest and newest locked Subyard release; ask Subyard for
   request fixtures for those used.
2. [ ] Find the engine: `~/.local/bin/yard` locally, login shell on a remote host.
3. [ ] Add project from a Git address; remove a project.
4. [ ] Switches for coding tools; Update Subyard; Finish migration; Clean up; Remove yard.
5. [ ] Refusals show the cause and one button built from the typed action.
6. [ ] One "cannot do this yet" block for the rest; it names the reason and shows no command.
7. [ ] Plain wording for users; raw setting names, identifiers and plan tags move under "Show
   advanced details", off by default.

## Acceptance
- No screen shows a command unless advanced details are on; a test checks the interface texts.
- Each new button goes through plan, review and single-use execution.
- Works on a host where `yard` is only in `~/.local/bin`.
