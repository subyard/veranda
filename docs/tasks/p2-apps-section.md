# Show and control Herdr, Orca and VS Code of a yard

**Goal:** a yard has one place, Apps, that says for each app whether it works, what is wrong first,
and offers one button for it.
**Status:** not started

## Facts
- `yard.status` already returns the state of Herdr and Orca in `facts.shared`; Veranda ignores it
  (`StatusFacts` in `client/src/client.rs`). `profile.list` says whether they are selected.
- By the engine's code `up`, `down`, `restart` and `update` of Herdr and `up`, `down`, `restart` and
  `remove` of Orca can be planned over RPC. `herdr connect`, `herdr pair`, `orca pair` and `sync`
  cannot; connecting is [p3-apps-connect.md](p3-apps-connect.md).
- A new named yard has no apps turned on, so it never appears in Herdr until they are.
- Herdr works with container yards only. Turning it off ends the sessions inside it.
- Causes arrive as free text joined with a command; typed causes and repairs need Subyard.
- Turning an app on can need administrator rights:
  [p2-administrator-password.md](p2-administrator-password.md).

## Steps
1. [ ] Confirm the plans above against the oldest and newest locked Subyard release.
2. [ ] Read `facts.shared` in the client with strict limits; unknown states stay unknown.
3. [ ] Apps section: one row per app with switch, one status sentence, one button and a list of
   checks in fixed order: this computer, yard, route, app.
4. [ ] Detect Herdr Desktop, Orca Desktop, VS Code and its Remote - SSH extension on this computer.
5. [ ] Coding tool switches in the same section; Herdr and Orca leave the profile list.
6. [ ] Offer the apps found on this computer when a yard is created.
7. [ ] The rows come from data, so another app needs no new screen.

## Acceptance
- For every state a test shows the sentence and the button; a check that cannot be made is never
  shown as passed.
- The confirmation for turning an app off names the sessions that end.
- Depends on [p2-window-layout.md](p2-window-layout.md).
