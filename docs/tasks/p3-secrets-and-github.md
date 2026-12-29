# Enter secrets and connect GitHub in Veranda

**Goal:** a user can connect GitHub and add or replace a credential without a terminal.
**Status:** in progress: the part without the window is written and reviewed, but not merged; the
dialogs and the list remain.

## Facts
- Design: [design/first-run.md](design/first-run.md#dialogs).
- `keys add`, `keys rotate` and the first setup of the GitHub profile take the secret through a
  protected stream. The plan names every host that can read it.
- `profile.list` describes the fields of the GitHub setup in `setup`. Setup does not select the
  profile; `profile enable` is a second plan.
- After the secret was sent, a failure can mean an unknown outcome. Repeating `keys add` stores a second
  credential, so the current list is read first.
- `credential.status` returns the fingerprints of the hosts that share credentials and the class of the
  last error (`credential-trust-v1`).
- The passphrase of a locked SSH key still cannot be entered from a client.
- With GitHub connected, private repositories need no SSH key passphrase in the yard.

## Steps
1. [ ] Secret dialog with a hidden field or a file; the plan first shows where the secret goes and
   who can use it. The bytes stay in memory only.
2. [ ] GitHub connection form built from `setup`, then the switch that uses it for ordinary Git.
3. [ ] Add and replace in the credentials list; fingerprints of the other hosts beside their trust.

## Acceptance
- A private repository can be added to a yard using only Veranda.
- A test proves that the secret reaches no log, state file or RPC parameter.
- The first real credential and GitHub setup sent to a released engine also prove `input.ready` of the
  [protected stream](../development.md#protected-streams), which has only been tested against a scripted owner.
