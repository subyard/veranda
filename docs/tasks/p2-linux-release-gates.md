# First Linux GUI release

**Goal:** a deliverable Veranda GUI for Linux that passes the release gates below, with the
approved UX and resource budgets.
**Status:** paused until the operator resumes it.
Windows and macOS platform acceptance are deferred.

## Facts
- Earlier native and package evidence was made on older source and must be redone on the current
  build.
- The gates are run with the new window ([design](design/window.md)), which changes what
  they check.
- Budgets and the UX contract: [docs/veranda/README.md](../veranda/README.md).
- Resource budgets are measured on disposable VMs, not hosted runners (too noisy).
- Start time, memory, CPU and growth are measured from outside on the installed package. Latencies
  come from the [measurement build](../../desktop/README.md#measurement-build) of the same source;
  its `reconnect` starts at the client's attempt, so the network restore needs a clock outside.

## Steps
1. [ ] Wayland focus: find why the focused field is empty before the IME scenario, then rerun
   `wayland-ime`.
2. [ ] Resource measurement for the actual app: installed binary matches the package payload,
   default GSK renderer, renderer evidence; missing evidence is reported as unknown.
3. [ ] Gate 1 — local and saved remote fleet, navigation and restore, one GUI process, I/O off the
   main thread, bounded updates, cancel and closing of owned children.
4. [ ] Gate 2 — connect and repair through the system SSH agent with typed trust: first-key
   consent, exact pins, matching protocol and capabilities, owner discovery, atomic private
   metadata. No private keys, passphrases or tokens in the GUI, state or logs.
5. [ ] Gate 3 — all host and yard pages per the UX contract, with plan, review, confirm,
   single-use execute and cancel; drafts survive; an unknown outcome is never retried
   automatically. Scenarios: unknown settings result, cancel, host sync over Git and SSH, stress.
6. [ ] Gate 4 — keyboard, focus, accessibility, IME, Unicode, RTL, fonts and scaling; real local
   and SSH terminal and editor sessions.
7. [ ] Gate 5 — budgets: idle RSS 128/256 MiB and peak 256/384 MiB (target/limit); idle CPU
   0.1/0.5 % of one logical CPU over 120 s; 30 fresh starts with p95 ≤ 2 s; latency targets for
   switching, local requests, events and reconnect; ordinary and stress fleets.
8. [ ] Gate 6 — 20 measured recovery cycles: retained RSS 5/10 MiB, no growth of descriptors,
   threads, sessions or orphans; network restore to a fresh fleet p95 ≤ 5 s; suspend and resume;
   release GUI `--growth` and `--wayland-growth` run on their required disposable VM platform
   (Debian 13, Weston 14, four CPUs), after updating their stale button names (e.g. `Reconcile yard`).
9. [ ] Gate 7 — DEB package: fresh install, upgrade and rollback; desktop file, AppStream data,
   notices, crash diagnostics; owner and permissions of the password helper; compressed 20/40 MiB and
   installed 40/80 MiB.

10. [ ] Release workflow: a version tag builds the packages for amd64 and arm64, signs their origin and publishes
   them under the release contract below. The operator starts each release.

## Release contract for installed copies

- Protect `v*` tag creation. Use a new stable `vMAJOR.MINOR.PATCH` above every earlier release.
  The package version is the tag without the v. Build on a GitHub-hosted runner in
  `subyard/veranda/.github/workflows/release.yml` at that tag.
- Attach `subyard-veranda_VERSION_amd64.deb` and `subyard-veranda_VERSION_arm64.deb` (each at
  most 40 MiB) and `update.json` (at most 64 KiB). Its form is
  `{"schema":1,"version":"0.1.0","notes":"Plain text","size":{"amd64":123,"arm64":456}}`,
  with actual package sizes in bytes.
- Attach `subyard-veranda_VERSION.sigstore.json` (at most 256 KiB), the public Sigstore bundle
  from actions/attest with one SLSA v1 build statement naming all three files and their SHA-256.
  Keep these names, schema, tag form and workflow path stable for installed clients.
- Before publishing the complete draft as an immutable release selected by `releases/latest`,
  run the new package's unprivileged `update check` against the files on each architecture.
  From the second release on, require the previous release's helper to accept them too.

- Preserve the restart protocol between releases. The previous version starts the
  replacement with `--gapplication-replace`. Once its first window is visible, the
  replacement writes one line, `started VERSION`, to standard output within 30 seconds.

## Acceptance
- Every gate passes on the same release candidate on X11 and Wayland.
