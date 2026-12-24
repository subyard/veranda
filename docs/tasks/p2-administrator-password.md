# Ask for the administrator password in Veranda

**Goal:** an operation with administrator steps works from Veranda on a computer where `sudo` asks
for a password.
**Status:** blocked: Subyard needs a way to authorize these steps without a terminal

## Facts
- The engine runs `sudo -v` on its own terminal. Under Yard RPC it has none, so it refuses unless
  `sudo` needs no password (`prepareSudoPrivileges` in Subyard's `internal/cli/cli.go`).
- This affects the first `init`, `update` and turning on an app. By the engine's code it also refuses
  the ordinary start of a stopped yard while NetworkManager is active.
- That start needs these rights only to read NetworkManager's configuration, which can be read
  without them where the files are readable (checked on Debian 13, not on Ubuntu). It is a separate
  Subyard defect and needs no password dialog. A virtual machine yard with a CPU weight still needs
  the rights.
- Turning on an app in an initialized container yard asks for these rights without needing them. This
  also belongs to Subyard and needs no password dialog.
- Secrets are not allowed in RPC parameters. A server that asks for a password needs a separate
  protected channel from Subyard.

## Steps
1. [ ] Agree with Subyard: a password helper named by the client, a sign in the plan that a password
   will be needed, and typed refusals.
2. [ ] Until then, explain the refusal in plain words.
3. [ ] Password dialog: the operation, its administrator steps, one field; a wrong password can be
   repeated. The password goes only to `sudo`; it is never stored, logged or sent over RPC.
4. [ ] For a server that asks for a password, say so until the protected channel exists.

## Acceptance
- On a disposable VM with NetworkManager and password `sudo`, the first `init` works from Veranda
  with one password prompt. Cancel leaves nothing changed.
- A test proves that the password reaches no log, state file or RPC frame.
