# Guide a new user from an installed Veranda to a working yard

**Goal:** a user who installed only Veranda gets a yard that is visible in their app, without a
terminal.
**Status:** in progress: the client library verifies, installs and updates Subyard locally and over
pinned SSH. The first page and dialogs remain.

## Facts
- Design: [design/first-run.md](design/first-run.md), scenes in [design/README.md](design/README.md#mockup).
- The installers of 0.44.0 and 0.43.0 have a fixed form for clients: `--check --json` reports the planned changes,
  missing tools and refusals and changes nothing; `--yes` installs from files that the client
  delivers. The installation itself needs no administrator rights. It compares checksums only, so
  Veranda downloads the release and verifies its attestation and the installer.
- `host.check` (`host-check-v1`) returns the checks of the host as data, also before a yard exists.
- An operation reports `host-reboot-required`, `new-login-required` and `reconnect-required` as typed
  follow-ups.
- Veranda signs in to servers with keys from the SSH agent; a new user may have none.
- Veranda cannot set up Tailscale. Putting the first key on a server happens in the provider's web
  console.

## Steps
1. [ ] Supply the desktop proxy and show the installation review, progress and result. Check
   `release.readiness` even when the version matches. An interrupted update can leave the new
   version active but still recovering, including on an account that has never set up a yard.
2. [ ] Handle updates that need an administrator password without a terminal. The local password
   helper requires a live RPC session and its running operations. The standalone installer needs a
   way to request authorization, identify the operation and report this outcome explicitly. A server
   needs its own protected prompt. Keep passwords out of installer input and logs.
3. [ ] Assistant: where, install, check, create the first yard with the apps found on this computer
   selected, connect. It continues after a restart.
4. [ ] Create an SSH key for this computer; Veranda starts the system tools and never reads the
   private key.
5. [ ] Include installations in the window’s close check. `Client::executing()` does not cover an
   installation, so the window can close without asking.
6. [ ] Run `dev/e2e/veranda-install.sh` on disposable machines in CI. No workflow runs it yet.

## Acceptance
- On clean disposable VMs with Ubuntu 24.04 and Debian 13 the assistant ends with a working yard, on
  the same computer and on a server.
- Depends on [p2-apps-connect.md](p2-apps-connect.md).
