# Connect a yard to the app on this computer

**Goal:** the Connect button makes the yard appear in Herdr or Orca on the user's computer, and the
checks explain why it does not.
**Status:** blocked: Subyard has no RPC for connecting apps

## Facts
- `herdr connect` runs on the computer with Herdr Desktop, needs Subyard there and registers the yard
  through the local `hc` tool. Without Subyard the documented way is Tailscale and pairing by hand.
- `orca pair` prints a secret link; no RPC route delivers it. By default Orca needs Tailscale on both
  sides; without it, a port forward.
- VS Code on a remote yard needs the key of this computer authorized in the yard. There is no public
  way to do it.
- Veranda must not call the `yard` command line or copy the engine's naming rules as a workaround.

## Steps
1. [ ] Agree the additions with Subyard: authorize a computer's key in a yard by a reviewed plan,
   trust a yard's key, a connection description per app for a computer without Subyard, one-time
   delivery of the Orca link, typed checks with repairs, `sync` over RPC.
2. [ ] Check on real apps that Herdr Desktop accepts an SSH entry written by Veranda and that Orca
   Desktop accepts a link from another program.
3. [ ] Connect for Herdr, with confirmation of the yard's key on first use; open Herdr.
4. [ ] Connect for Orca without showing the link.
5. [ ] Remaining checks: key accepted, address reachable, yard known to the app, projects visible, old
   entry after the yard was recreated. Each has one repair button.
6. [ ] Disconnect this computer; connect a phone or another computer.

## Acceptance
- From an installed Subyard and an empty Herdr, the yard and its projects appear in Herdr using only
  Veranda, for a yard on this computer and on a server.
- Depends on [p2-apps-section.md](p2-apps-section.md).
