# One client for protected streams

**Goal:** passwords, credentials and pairing links pass between Veranda and an engine through one
tested component and never through ordinary RPC frames.
**Status:** blocked: waits for Subyard 0.43.0

## Facts
- `yard rpc --protected-input` takes a credential or the GitHub setup (`operation-input-v1`,
  `profile-setup-input-v1`) and returns the Orca link (`operation-output-v1`).
  `yard rpc --root-password` takes the administrator password of a server
  (`root-password-input-v1`).
- All four have the same order: exact plan, confirmation, `input.ready` or `output.ready`, a stated
  number of raw bytes, final response. One process carries one operation, locally or over the pinned
  SSH connection.
- After the bytes were sent, a lost connection and most errors mean an unknown outcome. Sending again
  can store a second credential or count one wrong password twice.

## Steps
1. [ ] Component in `client/`: start the process, plan, confirm, send or receive the bytes, read the
   final response. The bytes are cleared after use.
2. [ ] Three outcomes: done, nothing changed, unknown. Unknown leads to reading the current state;
   the component never sends again by itself.
3. [ ] Every wait has a limit; Cancel closes the input.

## Acceptance
- Tests cover both directions, each class of error, and a connection lost before and after the bytes.
- A test proves that the bytes reach no log, state file, argument or frame.
- Depends on [p2-contract-revision-7.md](p2-contract-revision-7.md).
