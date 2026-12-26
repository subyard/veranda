# Connect a yard to the app on this computer

**Goal:** the Connect button makes the yard appear in Herdr or Orca on the user's computer, and the
checks explain why it does not.
**Status:** blocked: waits for Subyard 0.43.0; step 1 does not need it

## Facts
- Design: [design/apps.md](design/apps.md#connect), scenes in [design/README.md](design/README.md#mockup).
- `access add` lets the key of a computer into a yard by a reviewed plan; `access.list` shows these
  computers and `access revoke` removes one (`yard-access-v1`).
- `session.prepare` with kind `ssh` returns the user, the relay port on the owner host and the pinned
  key of the yard (`session-prepare-ssh-v1`).
- `resource.list` suggests the machine name for Herdr. Subyard does not add the machine on a computer
  without Subyard: Veranda does this with Herdr's local `hc` tool. It never replaces a machine; a name
  used elsewhere, a recreated yard and a machine added under another name are separate cases.
- Subyard returns the Orca link once through a protected stream, and only when the yard's Orca has a
  Tailscale address. Issuing it briefly restarts Orca and ends the agents inside its service.
- Veranda must not call the `yard` command line or copy the engine's naming rules as a workaround.

## Steps
1. [ ] Trial on the real apps, before the Apps section is built: Herdr Desktop accepts a machine added
   by another program for a yard that is reachable only through its owner, and an entry of an earlier
   yard can be recognised; Orca Desktop accepts a link from another program. If one does not, stop:
   the design has to change.
2. [ ] Let this computer into the yard; list the computers with access and revoke one.
3. [ ] Connect for Herdr; open Herdr. The yard's key comes from its host over the pinned connection, so
   the user is not asked about it.
4. [ ] Connect for Orca without showing the link. Without Tailscale, say that it cannot be done yet.
5. [ ] Remaining checks: key accepted, address reachable, yard known to the app, projects visible, old
   entry after the yard was recreated. Each has one repair button.
6. [ ] Disconnect this computer; connect a phone or another computer.

## Acceptance
- From an installed Subyard and an empty Herdr, the yard and its projects appear in Herdr using only
  Veranda, for a yard on this computer and on a server.
- Depends on [p2-apps-section.md](p2-apps-section.md) and, for Orca,
  [p2-protected-streams.md](p2-protected-streams.md).
