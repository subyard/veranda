# Rebuild the window around hosts, yards and their settings

**Goal:** the window has one navigator with hosts and their yards; the selected object shows its
own sections, state and settings, so it is always clear what a change applies to.
**Status:** not started

## Facts
- Design: [design/window.md](design/window.md), scenes in [design/README.md](design/README.md#mockup).
- Chosen layout: a host has Overview, Settings, Repository, Keys and secrets, and Network;
  a yard has Overview, Apps, Settings and Environments. State is shown at the object it belongs to,
  with a cause.
- Today the window is built in `desktop/src/main.rs` and `desktop/src/pages.rs` from `Paned`, `Stack`
  and text columns; `desktop/src/navigation.rs` restores the selected row after list rebuilds.
- Drafts, reviewed plans, single-use execution and admission stay as they are.
- Veranda manages Subyard and its setup. It shows no agent status and is no project launcher. The
  shell and VS Code buttons on a yard's projects stay.
- libadwaita (1.5 on Ubuntu 24.04, 1.7 on Debian 13) offers the adaptive sidebar, setting rows,
  dialogs and banners. It adds a package dependency and the GNOME look in other desktops.
- Contract revision 7 (Subyard 0.43.0) has the data for several sections: findings (`yard.readiness`), host checks (`host.check`), network (`network.status`), settings
  history (`host.sync.history`), hosts known to a host (`host.list`), computers with access to a yard
  (`access.list`), configuration problems (`settings.validate`) and one-line setting summaries.
- A section whose capability is missing shows the placeholder of
  [work with an older or newer Subyard](../development.md#functions-and-versions); no second version of a screen is written.
- When a focused button disappears ("Discard plan"), no control has the focus. Tab then walks through the
  navigator and selects every yard on its way. The new window keeps the focus on the page, and focus alone
  selects nothing.
- `next` in `settings.validate` can hold a command, which must not be shown as the answer.
- Not in Yard RPC: excerpts of logs and the contents of file settings. Such places are left out or say
  what is missing.

## Steps
1. [ ] Trial: libadwaita under the current window; measure memory, start time and package size
   against the budgets in [docs/veranda/README.md](../veranda/README.md); record the choice in
   `docs/decisions.md`.
2. [ ] Navigator, sections, state icons, overviews of host and yard with their checks.
3. [ ] Plan dialog, running operation and outcomes, including cancel and unknown outcome.
4. [ ] Settings and Environments: source of a value, search, filters, reset; drafts survive.
5. [ ] Repository, Keys and secrets, and Network of a host.
6. [ ] Connection, failures, search and background loading of saved hosts with a limit.
7. [ ] Update the UX contract and wireframes in `docs/veranda/`, and the names in `dev/e2e/`.

## Acceptance
- Widget tests and the default X11 and Wayland lanes pass; the budgets hold.
- Every function of the current window is still reachable.
- With the first section that needs revision 7, the lane with the previous release shows its placeholder and
  can still start and stop a yard.
