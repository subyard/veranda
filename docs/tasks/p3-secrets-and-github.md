# Enter secrets and connect GitHub in Veranda

**Goal:** a user can connect GitHub and add or replace a credential without a terminal.
**Status:** blocked: Subyard has no protected way to receive a secret from a client

## Facts
- Yard RPC rejects secrets in parameters. `yard keys add|import|rotate` read them from a terminal,
  standard input or a file on the owner host.
- The first setup of the GitHub profile asks for two numbers and the path of a key file; it cannot
  run over RPC.
- With GitHub connected, private repositories need no SSH key passphrase in the yard.

## Steps
1. [ ] Agree with Subyard: a one-time channel for a secret bound to a confirmed plan, and typed setup
   fields for a profile.
2. [ ] Secret dialog with a hidden field or a file; the plan first shows where the secret goes and
   who can use it. The bytes stay in memory only.
3. [ ] GitHub connection form and the switch that uses it for ordinary Git.
4. [ ] Add and replace in the credentials list.

## Acceptance
- A private repository can be added to a yard using only Veranda.
- A test proves that the secret reaches no log, state file or RPC parameter.
