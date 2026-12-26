# Require contract revision 7

**Goal:** Veranda needs Subyard 0.43.0 or newer and handles what this release changes for functions
that Veranda already has.
**Status:** blocked: waits for Subyard 0.43.0, the first release with contract revision 7

## Facts
- Revision 7 adds 18 capabilities and removes nothing. By reading, today's decoders accept it:
  unknown fields are ignored and unknown values are kept. No test has proved it.
- Refusals can have the new source `host`: administrator rights, the Git server, a changed or
  diverged settings checkout, an open SSH connection. `client/src/protocol.rs` does not know it, so
  the text is marked "unknown source" and its next step can be a command.
- "Review profile selection" (`desktop/src/pages.rs`) saves the full `ENVIRONMENT_PROFILES` list for
  the yard. Subyard 0.43.0 can also add or remove a profile for all hosts or for one host; a saved
  full list hides these levels.
- After Subyard was updated outside Veranda, an open session refuses every plan with
  `owner_context_changed` until a new session starts. Queries keep working. Veranda only shows a text.

## Steps
1. [ ] Mirror revision 7, generate the vocabulary and set the minimum in `compatibility.json`. Lock
   0.43.0; 0.42.1 becomes `refusedEngine`. Until the next release there is no previous engine: leave
   its lanes out and say so.
2. [ ] Decode the revision 7 fixture of every answer that Veranda already reads. Later readers add
   their own fixture test.
3. [ ] Know the refusal source `host`; do not show a command as the answer.
4. [ ] Turn a profile on or off with `profile enable|disable ID` and a scope instead of a full list.
   Confirm first that the engine plans this form with `--scope`; the contract has no fixture for it.
   Say so when a saved full list hides shared choices.
5. [ ] Reconnect without being asked after `owner_context_changed` and after the follow-up
   `reconnect-required`. Drafts survive; a plan is never repeated automatically.
6. [ ] Update `docs/decisions.md` and `docs/development.md`.

## Acceptance
- An engine with revision 6 is refused, and the message says that Subyard needs the update.
- After an update of Subyard in another program, the next change works without restarting Veranda.
- Turning on a profile for one yard saves no full list.
