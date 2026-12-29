# Guide a new user from an installed Veranda to a working yard

**Goal:** a user who installed only Veranda gets a yard that is visible in their app, without a
terminal.
**Status:** in progress: the part without the window is written and reviewed, but not merged; the
dialogs and the first page remain.

## Facts
- Design: [design/first-run.md](design/first-run.md), scenes in [design/README.md](design/README.md#mockup).
- The installer of 0.43.0 has a fixed form for clients: `--check --json` reports the planned changes,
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
1. [ ] Choose how Veranda verifies the attestation; measure what it adds to the package.
2. [ ] Install and update Subyard by one fixed action: known release address, verified files, no text
   supplied by the interface; on this computer and over the pinned SSH connection.
3. [ ] Assistant: where, install, check, create the first yard with the apps found on this computer
   selected, connect. It continues after a restart.
4. [ ] Create an SSH key for this computer; Veranda starts the system tools and never reads the
   private key.

## Acceptance
- On clean disposable VMs with Ubuntu 24.04 and Debian 13 the assistant ends with a working yard, on
  the same computer and on a server.
- Depends on [p2-administrator-password.md](p2-administrator-password.md) and
  [p2-apps-connect.md](p2-apps-connect.md).
