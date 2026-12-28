# Work with an older or newer Subyard

**Goal:** when Subyard and Veranda have different versions, everything that both know works. Every other
place says which of the two needs an update, instead of controls that fail or parts that vanish.
**Status:** not started

## Facts
- Supported are the current and the previous Subyard release, now 0.43.0 (revision 7) and 0.42.1
  (revision 6). Every host can have another version; it reports the version, contract revision and
  capabilities when a connection opens.
- `client/src/compatibility.rs` admits or refuses a whole engine. Inside an admitted one, missing
  capabilities are handled in several places: `require` in `client/src/client.rs` fails the whole read,
  and the pages disable single buttons without a reason.
- A newer engine is admitted without an upper bound. Unknown members are ignored, unknown values are kept.
- The contract says that a client compares revisions to tell which side needs the update.

## Rules
- One table lists the functions of Veranda: the capabilities that each needs and the first Subyard release
  that has them. Pages, menus and plans ask this table and nothing else.
- The answer for a function on a host is one of:

  | Answer | When | Shown |
  | --- | --- | --- |
  | available | all capabilities are there | the controls |
  | update Subyard | one is missing, the engine's revision is lower than Veranda's | "Needs Subyard 0.43.0 or newer. This server has 0.42.1." |
  | update Veranda | one is missing, the engine's revision is higher | "This server has a newer Subyard that works differently. Update Veranda." |
  | not offered | one is missing, the revision is the same | "This server does not offer this." |

- A section or block that is not available stays where it is and shows this placeholder instead of its
  controls. A single button is disabled with the same text. Nothing is hidden because of a version.
- The placeholder has one button when Veranda can do the update itself, and no command.
- One missing capability never fails the read of the other parts of a page.
- A value, setting type or state that Veranda does not know is shown read-only with "Update Veranda to
  change this" when the engine is newer.
- An engine below the minimum or with another protocol keeps its host in the navigator. Its page is the same
  placeholder for the whole host, not a connection error.
- A newer engine alone is no problem: at most one quiet line in the details of the host.

## Steps
1. [ ] The table and the four answers, without GTK; replace the separate capability checks.
2. [ ] Read the parts of a page independently.
3. [ ] The placeholder for a section, a block, a button and a whole host.
4. [ ] Check that every capability used in the code is in the table.
5. [ ] Record the rules in `docs/decisions.md` and `docs/development.md`, and how a new function is added.

## Acceptance
- Tests with an older, equal and newer engine, each missing one capability, show the right one of the texts,
  and the rest of the page works.
- The lane with the previous release shows the placeholder and can still start and stop a yard.
- [p2-window-layout.md](p2-window-layout.md) builds its sections on this.
