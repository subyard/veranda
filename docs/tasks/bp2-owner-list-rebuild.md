# Owner list is rebuilt on every selection

**Goal:** selecting a row in the owner list updates the selection in place when the inventory has
not changed, so assistive technologies (Orca) keep their position and do not repeat announcements.
**Status:** not started; needs [p1-import-veranda](p1-import-veranda.md).

## Facts
- `desktop/src/main.rs:435` renders the list and `:1009` handles selection: every selection
  rebuilds the rows. GTK gives new rows new AT-SPI objects and the old ones become defunct
  (gtk 4.18.6, `gtk/a11y/gtkatspicontext.c:1378-1451`).
- Orca's behavior is not measured. Estimate: 40–80 lines of Rust plus tests; the risk is keyboard
  focus, scrolling to the row and restoring the selection.

## Steps
1. [ ] Confirm headlessly the AT-SPI events on selection: recreated objects and lost focus.
2. [ ] Reuse rows when the inventory is unchanged and update the selection in place; tests for
   focus, scrolling and restore.
3. [ ] Run the `x11`, `wayland` and `x11-remote-ui` lanes.

## Acceptance
- Selection keeps the same accessible objects; the lanes pass.
