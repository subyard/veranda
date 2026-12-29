# Connect a yard to the app on this computer

**Goal:** the Connect button makes the yard appear in Herdr or Orca on the user's computer, and the
checks explain why it does not.
**Status:** in progress: the part without the window is written and reviewed, but not merged; the window
remains, after p2-no-terminal-actions and p2-apps-section.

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
- Tried on Linux with Herdr 0.1.21 (`hc` 0.1.23) and Orca 1.4.324 against a throwaway server behind
  another one. Not tried: macOS, Windows, a yard made by Subyard, keys that exist only in an agent.
- Herdr accepts a machine behind a jump host with a pinned key and asks nothing; a running app shows it
  within 15 s. `hc machine add` refuses with `name_taken` or `already_added` and replaces nothing.
- `orca://pair` links do nothing. `orca-ide environment add` works with the app open or closed, without a
  question. It also succeeds for an unreachable server, so the result needs its own check. The link is
  visible to other local users during the call; a successful call uses it up, a failed one does not.
- Decided: Veranda passes the link itself, with one button. Other local users can see it for a few seconds;
  that is accepted. After a failed call Veranda says that the link is still valid.
- Orca lists every `Host` of `~/.ssh/config` as a server of its own; `Match originalhost NAME` avoids it.
- Veranda must not call the `yard` command line or copy the engine's naming rules as a workaround.

## Steps
1. [ ] Let this computer into the yard; list the computers with access and revoke one.
2. [ ] Connect for Herdr; open Herdr. The yard's key comes from its host over the pinned connection, so
   the user is not asked about it.
3. [ ] Connect for Orca without showing the link. Without Tailscale, say that it cannot be done yet.
4. [ ] Remaining checks: key accepted, address reachable, yard known to the app, projects visible, old
   entry after the yard was recreated. Each has one repair button.
5. [ ] Connect a phone or another computer.
6. [ ] `Disconnect this computer`: ends the use of a yard from Herdr on this computer. The button is on the
   Apps page and beside the refusal of an operation because the yard is in use. Until then that refusal
   names the yard and says what to close.

## Acceptance
- From an installed Subyard and an empty Herdr, the yard and its projects appear in Herdr using only
  Veranda, for a yard on this computer and on a server.
- The Orca link of a released engine arrives through the [protected stream](../development.md#protected-streams),
  which has only been tested against a scripted owner.
- Depends on [p2-apps-section.md](p2-apps-section.md).
