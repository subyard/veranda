# Start shared settings in Veranda

**Goal:** a user without shared settings starts them from an empty private Git repository in Veranda alone.
**Status:** not started

## Facts
- Design: [design/shared-settings.md](design/shared-settings.md#setting-up-and-joining), scenes in
  [design/README.md](design/README.md#mockup).
- The page Repository of a host connects it to a repository that has a list of settings already. For an empty
  one Subyard refuses the plan and names `--init`, without a typed reason.
- `config sync connect ADDRESS --init --host-id ID` over RPC works with Subyard 0.43.0 and 0.44.0; the tests of the
  client with the released engines start their repository with it.
- The host needs a Git identity (`user.name`, `user.email`). The refusal has no typed reason, and no plan sets it.
- A host that joins keeps its own values, which hide the shared ones. Subyard has no plan that shows this before.

## Steps
1. [ ] The page "Shared settings" without a repository asks for the address and the first host, and says that the empty
   repository is created at the Git service. The plan of that host starts the list; the test uses both released engines.
2. [ ] Afterwards the page offers the other hosts one after another, each with a plan of its own.
3. [ ] A host without a Git identity gets a sentence that says what is missing.

## Acceptance
- With two hosts and an empty repository both follow the shared settings in the end, and no value in force has changed.
