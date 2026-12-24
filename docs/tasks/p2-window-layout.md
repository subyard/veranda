# Rebuild the window around hosts, yards and their settings

**Goal:** the window has one navigator with hosts and their yards; the selected object shows its
own sections, state and settings, so it is always clear what a change applies to.
**Status:** not started

## Facts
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
- Contract revision 7 is merged in Subyard and waits for release 0.43.0. It adds one-line setting
  summaries, a check of the configuration of all local yards (`settings.validate`, capability
  `settings-review-v1`) and the hosts known to a host (`host.list`, capability `host-list-v1`).
  Revision 6 stays admitted; these parts stay hidden there. `next` in `settings.validate` can hold a
  command, which must not be shown to the user as the answer.
- Not in Yard RPC yet: network state, repository history, texts of readiness findings. Such places
  are left out or say what is missing.

## Steps
1. [ ] Trial: libadwaita under the current window; measure memory, start time and package size
   against the budgets in [docs/veranda/README.md](../veranda/README.md); record the choice in
   `docs/decisions.md`.
2. [ ] Navigator, sections, state icons, overviews of host and yard with their checks.
3. [ ] Plan dialog, running operation and outcomes, including cancel and unknown outcome.
4. [ ] Settings and Environments: source of a value, search, filters, reset; drafts survive.
5. [ ] Repository, and Keys and secrets of a host.
6. [ ] Connection, failures, search and background loading of saved hosts with a limit.
7. [ ] Update the UX contract and wireframes in `docs/veranda/`, and the names in `dev/e2e/`.

## Acceptance
- Widget tests and the default X11 and Wayland lanes pass; the budgets hold.
- Every function of the current window is still reachable.
- Best done after [p2-isolate-measurement.md](p2-isolate-measurement.md).
