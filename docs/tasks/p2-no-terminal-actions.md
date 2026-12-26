# Replace commands with buttons

**Goal:** what the engine can plan has a button in Veranda; no function ends with a command to run.
**Status:** blocked: waits for Subyard 0.43.0

## Facts
- Design: [design/window.md](design/window.md#plan-operation-outcome) and "Add project" in
  [design/first-run.md](design/first-run.md#dialogs).
- Contract revision 7 has request fixtures for the plans of `clone`, `remove`,
  `integration enable|disable`, `update`, `migrate`, `cleanup` and `teardown`.
- Up to 0.42.1 `migrate` over RPC breaks the session, because its output enters the frame stream.
  0.43.0 fixes this.
- A refusal or a finding can carry a typed `repair`: a complete request for `operation.plan`. Only the
  yard's own host offers it, which is where Veranda opens its sessions. Its `next` and
  `action.command` texts are commands for a terminal.

## Steps
1. [ ] Confirm each plan above against the locked release.
2. [ ] Add project from a Git address; remove a project.
3. [ ] Switches for coding tools; Update Subyard; Finish migration; Clean up; Remove yard.
4. [ ] Refusals and findings: a text of Veranda for each known code, a general text for the others,
   and one button built from `repair`. `next` and `action.command` appear only in advanced details.
5. [ ] Follow-ups of an operation: restart the computer, sign in again, reconnect.

## Acceptance
- Each new button goes through plan, review and single-use execution.
- A refusal with an unknown code still shows its cause and offers no wrong button.
- Depends on [p2-contract-revision-7.md](p2-contract-revision-7.md) and
  [p2-find-engine-and-wording.md](p2-find-engine-and-wording.md).
