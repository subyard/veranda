# Give a server a name in Veranda

**Goal:** the user can give a saved server a name of its own, and the window shows it instead of the address.
**Status:** not started

## Facts
- Saved connections hold an ID, the host ID, the address and an authentication label; there is no name.
- The mockup shows "Name in Veranda" when a server is connected and "Rename in Veranda…" in its menu.
- The name is local to this computer. It changes nothing on the server and is no identity.

## Steps
1. [ ] An optional name in the store of connections; stores without it still open.
2. [ ] The field in the connect page and the menu item; an empty name returns to the address.
3. [ ] The address stays visible in the details and in every question about trust or removal.

## Acceptance
- A name survives a restart and a key repair. Two servers with the same name stay distinguishable.
- Done after [p2-window-layout.md](p2-window-layout.md).
