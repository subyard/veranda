# Window

How it is built is in [window-architecture.md](window-architecture.md).

## Sections

- Navigator: "Hosts and yards", "Shared settings" (from two hosts with Subyard on), then each host with
  its yards. State stands at the object it belongs to. A filter appears with more than twelve yards.
- Host: Overview, Settings, Repository, Keys and secrets, Network. The last three stay hidden while there
  is nothing in them.
- Yard: Overview, Apps, Settings, Environments. Overview holds the projects.
- The only actions in a list row are Start and Stop. A project row has VS Code
  first, the terminal second and Remove last.
- Rows survive a refresh: selection, focus and scroll position stay.
- An unreachable host shows its yards as last seen in this session, without actions. There is no
  inventory cache on disk.
- One yard whose settings do not load makes Subyard refuse the list of all yards. The failure page of the
  host names each such yard with its reason; the yards as last seen stay below it.
- A yard that disappeared gets a page of its own that says so once. No other yard is opened in its place.
- Saved hosts load in the background with a limit on simultaneous connections.

## Checks of an Overview

One row per check: state, sentence, detail, and the section it opens.

- Yard: Apps, Projects, Problems, Settings, Environments, Network.
- Host: Connection, Subyard, Apps, Shared settings, Secrets, Network.
- When everything is in order the row says so. The number of passed checks is not shown.
- A problem from `yard.readiness` gets a text of Veranda for each known `id` and a general text for the
  others; its `reason` is unverified text for advanced details. A button appears only with a `repair`. A
  security finding has a fixed text without details.
- `freshness` other than `current` means "checked earlier": ask again later, offer no conclusion.

## Plan, operation, outcome

- Three facts on top of every plan: can it be undone, what does it change, is the administrator password
  needed ("may be asked" when the plan does not say).
- The host says whether it can be undone. Veranda's own way back is a second sentence. A missing or
  unknown answer is a warning: "Subyard does not say whether this can be undone". A plan that needs no
  confirmation and has no assessment, such as a start, has neither the fact nor a warning. What deletes
  something says no, whatever the host says.
- Consequences come from the host. A skipped step promises nothing, and a plan without changes says so.
  Steps, target, confirmation policy, classes and digest are under Details.
- The button names the action. Destructive style and focus on the safe button for what cannot be undone,
  what destroys, and where the host asks to decide deliberately.
- A plan opens by itself only on the object where it was asked for. "Review again" follows the yard by its
  ID, never by its name. If another server is open, it opens the one of the plan and says to ask again.
- A running operation lives in a bar at the bottom and survives navigation.
- Failure: what happened, what Veranda did or did not do, what to press. One button from `repair`, or none.
- Unknown outcome: the only main action is "Refresh state". Nothing is repeated.
  Without the server that it belongs to, the reason stands in its place.

## Wording

- Words: computer, server, yard, project, app, environment. "Host" is only the group label.
- Not in the ordinary interface: ADE, integration, profile, owner, readiness, reconcile, checkout,
  upstream, diverged, HostID, setting names, plan classes, method names.
- "Show advanced details" (off by default) adds setting names, identifiers, sources, digests and commands.
- Say instead:

  | Engine | Veranda |
  | --- | --- |
  | reconcile, `init` on a ready yard | Apply settings |
  | findings | problems |
  | pull, push | receive, save to the shared settings |
  | checkout diverged | this host differs from the shared copy |
  | trust | shares secrets with |
  | profile | environment, or the name of the app |

- Buttons name the action ("Stop yard"), never "OK" or "Yes". Sentence case.
- The local host is "This computer". A server shows the optional name entered at Connect or through
  "Rename in Veranda…" in its menu. An empty name shows the address, and servers that share a
  name show their addresses when listed together. Titles and short status lines have the name alone.
  Every plan, every question and the password dialog say "Name (address)"; the server details have the address too.
- **Cannot do this yet:** one sentence, "Needs a newer Subyard" when that is the reason, "Save report".
  With advanced details on, a third line can show the command. It also stands beside what the host suggests, if
  that needs a command.
- **Texts of Subyard** that we do not know as a whole are shown word for word and marked:
  `Subyard says: “…”`, also with advanced details off and with a setting name or a command in them. Nothing
  else shows those.
- A setting is called by the title of its page everywhere. For whom it is saved: "this yard", "this host",
  "all hosts that share these settings".
- No button pretends to solve what Veranda cannot solve (Tailscale rules, a one-time code).
- An error code stands under "Details for support" with advanced details on; without them the line says how to
  show it.

## Look

Sizes, type, icons, states and colours are in the section "Design system" of the
[mockup](mockup/index.html). State is told by shape, then label, then colour. The window folds its
navigator below 640 px; every page and dialog fits 360 px. A label that is cut there has all of its text in
the tooltip. Both fold points, this one and the 900 px of the sections, are in scaled pixels: with larger text the
window folds earlier.

## Widgets

libadwaita 1.5 is the lower bound (Ubuntu 24.04), as [decided](../../decisions.md#window-toolkit).

| Part | Widget |
| --- | --- |
| Window, navigator, content | `AdwApplicationWindow`, `AdwNavigationSplitView`, `AdwBreakpoint` |
| Header, operation bar | `AdwToolbarView` with `AdwHeaderBar`; the bar is its bottom bar |
| Sections | `AdwViewStack` with `AdwViewSwitcher`; `AdwViewSwitcherBar` when narrow; mark by `needs-attention` |
| Navigator | `GtkListBox` with rows kept by key |
| Checks, groups of rows | `GtkListBox.boxed-list` with `AdwActionRow`; content in `AdwClamp` |
| Row of an app | `AdwExpanderRow` with a switch |
| Plan, forms | `AdwDialog`, `AdwEntryRow`, `AdwComboRow`, `AdwSwitchRow`, `AdwSpinRow` |
| Password, secret | `AdwPasswordEntryRow`, `GtkFileDialog` |
| First run | `AdwNavigationView` over the whole window, `AdwStatusPage` |
| Failure, state of an object | `AdwStatusPage` when it blocks, `AdwBanner` otherwise |
| Short confirmation | `AdwToast`; outcomes stay in the operation bar |
| Search | `AdwDialog`, `GtkSearchEntry`, `GtkListBox` |

- Missing in 1.5: `AdwSpinner`, `AdwButtonRow`, `AdwBottomSheet`, `AdwToggleGroup`, `AdwWrapBox`. Use
  `GtkSpinner`, an activatable `AdwActionRow` and linked `GtkToggleButton`.
- Crate: `libadwaita` 0.9 with `v1_5` and `gtk_v4_10`, made for the `gtk4` 0.11 that `desktop/Cargo.toml` uses. Without
  `gtk_v4_10` the crate does not know that its rows implement `GtkAccessible`.
- Without a desktop portal the dark theme is not reported: the main menu needs Follow the system, Light, Dark.
- `AdwSpinRow` is absent from the accessibility tree unless it gets the role `Group`.
- `AdwEntryRow`, `AdwPasswordEntryRow`, `AdwSwitchRow` and `AdwExpanderRow` appear as a row with a field or
  switch of the same name inside: tests take the inner one. An `AdwDialog` is inside the same window.
- A `GtkListView` has accessible rows only near the visible part, the focus is on a button inside the row, and
  Tab stops at every row unless its `tab-behavior` is `item`.
- Before GTK 4.18, Tab in a `GtkListBox` with a selection walks its rows and selects each. The navigator moves
  the focus out of the list itself.
- A folded `AdwBanner` still tells assistive tools its text, so one that does not apply is hidden. The shortcuts
  of the window do not work while an `AdwDialog` is open.
- When the split view folds, it shows the navigator and moves the focus to a neighbouring row. `show-content`
  must follow the selection, and activating a row must select it. After unfolding the focus needs a test.
- Enter in a dialog needs `activates-default` on its entry rows.
- Four sections do not fit beside the window buttons at 1000 px: the switcher moves to the bottom below 900 px.
