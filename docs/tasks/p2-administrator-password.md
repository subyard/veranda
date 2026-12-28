# Ask for the administrator password in Veranda

**Goal:** an operation with administrator steps works from Veranda on a computer or server where
`sudo` asks for a password.
**Status:** not started

## Facts
- Design: [design/first-run.md](design/first-run.md#dialogs).
- On this computer Subyard uses the helper program that the client names in `SUDO_ASKPASS` when it
  starts `yard rpc --stdio`. The password goes from the helper to `sudo`; Subyard does not read it.
  The helper must be an executable file owned by the user or root that nobody else can write.
- The helper runs only during a confirmed operation, up to three times after a wrong password.
  Subyard closes an unanswered dialog after two minutes.
- For a server the password of one operation goes through a [protected stream](../development.md#protected-streams)
  over the pinned SSH connection. The server uses it once and stores
  it nowhere. A server that also asks for a one-time code refuses, and Subyard cannot tell this from a
  wrong password. A server can count one wrong password twice towards locking the account.
- The plans of `init`, `provision` and turning on an app say in `privilege` whether these rights are
  needed, for which steps, and whether the session can ask (`root-authorization-v1`). Other plans,
  such as `update`, say nothing.
- Subyard 0.43.0 asks for these rights only when a pending step needs them. An ordinary start of a
  yard and turning on an app in an initialized container yard normally need no password.

- Measured with Subyard 0.43.0 on Ubuntu 24.04: variables of the session reach the helper. A one-time code is a
  second run of the helper with the text of the computer; Veranda shows it in the same dialog. A helper that
  ends without an answer counts as one failed try, a cancelled operation does not. One wrong password on
  a server counts twice. A server sends no progress before the end of the operation. 0.42.1 never asks.
- The first `init` on a computer with NetworkManager stops and needs a reboot, then a second plan and
  password. Subyard reports this only as text; the plan names it.

## Steps
1. [ ] Design the helper: how it reaches the running window, who owns the file in the package, what
   happens when Veranda is closed. Record it in `docs/decisions.md`.
2. [ ] The review says before confirmation whether a password will be needed and for which steps.
3. [ ] Password dialog on this computer: the operation, its administrator steps, one field; a wrong
   password can be repeated. The password is never stored, logged or sent over RPC.
4. [ ] Refusals in plain words: nobody could be asked, not granted, no answer in time, not allowed by
   the policy of the host. Steps that were completed stay done; the button makes a new plan.
5. [ ] Server: ask after the plan, send once, never repeat automatically. A refusal says that the
   password was wrong or that the server asks for more than a password, which Veranda cannot answer.

## Acceptance
- On a disposable VM with NetworkManager and password `sudo`, the first `init` works from Veranda
  with one password prompt for each operation and the reboot in between, on the same computer and as a server. Cancel in the dialog is shown as
  such and repeats nothing.
- A test proves that the password reaches no log, state file or RPC frame.
