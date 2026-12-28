# Update Veranda from Veranda

**Goal:** the user sees in Veranda that a newer version exists, agrees once, and Veranda downloads it, installs it over the old
one and opens again. When something fails, the old version keeps working.
**Status:** not started

## Facts
- Veranda has no release yet; the first one for Linux comes when the operator starts it. Everything that needs a published release is
  checked after it. The DEB package `subyard-veranda` is built in `native.yml`; upgrade and rollback of the package are
  tested there. Replacing a package needs administrator rights, which the desktop asks for in its own dialog (polkit).
- Checking that a file was built by the release workflow, the proxy of the desktop and a limited download exist for Subyard
  ([p3-first-run.md](p3-first-run.md)) and are used here too.
- A release of Veranda for macOS and Windows does not exist; there Veranda only names the new version.

## Steps
1. [ ] Design pass: who installs with administrator rights, so that exactly the checked file is installed although other programs of
   the user run at the same time; what happens on a failure in each step; how the old version comes back. Record in `docs/decisions.md`.
2. [ ] What a release must contain for the update: names, sizes, notes, signed origin. Written down for
   [p2-linux-release-gates.md](p2-linux-release-gates.md), which builds and publishes the first release.
3. [ ] Check for a newer release: after the start, at most once a day, and "Check for updates" in the menu. It can be turned off. Being
   offline is no error message.
4. [ ] The question: version, what is new, download size, "Veranda closes and opens again". Later, Skip this version, Download and install.
   Nothing is downloaded before.
5. [ ] Download with progress and cancel; continue or repeat after a lost connection. Check origin, package name, architecture and that
   the version is newer. A file that fails is deleted and the reason is said.
6. [ ] Install: wait for running operations, name unsaved drafts; the system asks for the administrator password; Veranda opens again on
   the same page and says which version runs now.
7. [ ] Failure: refused password, no space, busy package manager, power loss in the middle, a new version that does not start. The old version stays or
   comes back with one button; nobody needs a terminal.

## Acceptance
- Before the first release: on fresh Ubuntu 24.04 and Debian 13 an older test package updates itself to a newer one from a local test source
  and opens again; settings, servers and drafts are kept. The signature check runs against stored examples.
- For each failure of step 7 a test or a VM run shows that Veranda still starts and says what happened.
- A changed, foreign or older package is never installed.
- An installation without the DEB package is told how to get the new version and offers no button that cannot work.
- After the first release, in a task file of its own (`check-self-update-after-release.md`): the update from the first to the second real
  release, with the real signature, the real download and the notes.
