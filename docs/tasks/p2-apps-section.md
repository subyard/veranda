# Show and control Herdr, Orca and VS Code of a yard

**Goal:** a yard has one place, Apps, that says for each app whether it works, what is wrong first,
and offers one button for it.
**Status:** in progress: the part without the window is written and reviewed, but not merged; the page and
its switches remain.

## Facts
- Design: [design/apps.md](design/apps.md), scenes in [design/README.md](design/README.md#mockup).
- `resource.list` (`resource-list-v1`) returns for each app of the profiles whether it is selected,
  its state (`up`, `down`, `absent`, `unknown`), why it cannot run in this yard, which actions can be
  planned and how an app on another computer connects. It covers Herdr and Orca; VS Code is not in it.
- `yard.readiness` (`yard-readiness-detail-v1`) returns findings with a typed `repair`.
- The free text about apps in `yard.status` is not needed; nothing is built on it.
- A new named yard has no apps turned on, so it never appears in Herdr until they are.
- Herdr works with container yards only. Turning it off ends the sessions inside it.
- Connecting an app on this computer is [p2-apps-connect.md](p2-apps-connect.md).

## Steps
1. [ ] Read both answers with strict limits; unknown states and kinds stay unknown.
2. [ ] Apps section: one row per app with switch, one status sentence, one button and a list of
   checks in fixed order: this computer, yard, route, app. Rows and actions come from the data, so
   another app needs no new screen.
3. [ ] Detect Herdr Desktop, Orca Desktop, VS Code and its Remote - SSH extension on this computer.
4. [ ] Coding tool switches in the same section; Herdr and Orca leave the profile list. The checked
   action (`Action` in `client/src/actions.rs`), the texts of its plan and its review exist for turning a
   coding tool on and off; the switches are missing.
5. [ ] Offer the apps found on this computer when a yard is created.

## Acceptance
- For every state a test shows the sentence and the button; a check that cannot be made is never
  shown as passed.
- The confirmation for turning an app off names the sessions that end.
- Is a section of the [window](design/window.md). Its repair buttons are those of
  [`checks.rs`](../../desktop/src/checks.rs).
