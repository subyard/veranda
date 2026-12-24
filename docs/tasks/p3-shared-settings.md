# Keep the same settings on several hosts

**Goal:** a user sees which settings differ between hosts, makes a chosen setting the same on chosen
hosts and sees that it is in force there.
**Status:** not started

## Facts
- Settings can live in one Git repository that several hosts are connected to. A value is for all
  connected hosts (`shared`) or for one host (`hosts/<HostID>`); there is nothing between. A value
  saved only on a host hides both.
- A host writes only the shared layer and its own, and is refused while its copy is behind. After any
  write every other host must receive before it writes.
- `settings.list` shows the value in force and its layer for the yard of the session, and
  `host.sync.status` the cached state of the repository. Both work on contract revision 6.
- Plans belong to one host. A change over several hosts can succeed on one and fail on another.
- Missing in Subyard, most useful first: whether a value is applied in a yard; the reason why a host
  cannot reach the Git server and a way to enter its key's passphrase; one plan per host for
  receiving, removing values in the way and applying; the settings of all yards of a host in one
  read; history of the shared settings.

## Steps
1. [ ] Read model: per host the value, its source and state. A host that cannot be read is unknown and
   never counts as the same.
2. [ ] "Shared settings" in the navigator: a table of settings by host, one setting on all hosts, and
   the hosts with their connection. Read-only.
3. [ ] "Make the same": value, hosts, one review, then steps host by host, each with its host's plan.
   Veranda reads the host again after each step.
4. [ ] Partial result and continuing later, worked out from what the hosts report.
5. [ ] Hosts that are not chosen keep their value as an exception, written before the shared value. A
   host that connects later follows the shared value.
6. [ ] Stop sharing, a host joining with values of its own, first setup of the repository.
7. [ ] "Take the shared version" for a host whose settings have diverged, once Subyard offers it as a
   plan. Until then the host's Repository section shows both sides and says that it cannot help yet.

## Acceptance
- With two hosts and one repository a differing setting becomes the same in Veranda alone, including
  a value saved on one host that hides the shared one.
- When one host fails or is unreachable, the other one finishes and the result says so.
- Veranda does not lend this computer's key to a host.
- Depends on [p2-window-layout.md](p2-window-layout.md).
