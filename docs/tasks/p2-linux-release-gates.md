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
   them with what [p2-self-update.md](p2-self-update.md) needs. The operator starts each release.

## Acceptance
- Every gate passes on the same release candidate on X11 and Wayland.
