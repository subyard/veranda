# Guide a new user from an installed Veranda to a working yard

**Goal:** a user who installed only Veranda gets a yard that is visible in their app, without a
terminal.
**Status:** blocked: needs additions in Subyard's installer and RPC

## Facts
- Today a terminal is needed to install Subyard, run `yard init` and connect Herdr.
- The installer accepts `--yes` but shows its planned changes only as text. Checks of the host
  (`yard check --host`) have no RPC route.
- The first `init` can need a restart of the computer; the engine reports it only as text.
- Veranda signs in to servers with keys from the SSH agent; a new user may have none.
- Veranda cannot set up Tailscale. Putting the first key on a server happens in the provider's web
  console.

## Steps
1. [ ] Agree with Subyard: planned changes and missing packages of the installer as data, host checks
   over RPC, typed "restart required" and "new login required".
2. [ ] Install and update Subyard by one fixed action: known release address, verified checksum, no
   text supplied by the interface; on this computer and over the pinned SSH connection.
3. [ ] Assistant: where, install, check, create the first yard with the apps found on this computer
   selected, connect. It continues after a restart.
4. [ ] Create an SSH key for this computer; Veranda starts the system tools and never reads the
   private key.

## Acceptance
- On clean disposable VMs with Ubuntu 24.04 and Debian 13 the assistant ends with a working yard, on
  the same computer and on a server.
- Depends on [p2-administrator-password.md](p2-administrator-password.md) and
  [p3-apps-connect.md](p3-apps-connect.md).
