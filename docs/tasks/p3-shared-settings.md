# Keep the same settings on several hosts

**Goal:** a user sees which settings differ between hosts, makes a chosen setting the same on chosen
hosts and sees that it is in force there.
**Status:** blocked: waits for Subyard 0.43.0

## Facts
- Design: [design/shared-settings.md](design/shared-settings.md), scenes in [design/README.md](design/README.md#mockup).
- Settings can live in one Git repository that several hosts are connected to. A value is for all
  connected hosts (`shared`) or for one host (`hosts/<HostID>`); there is nothing between. A value
  saved only on a host hides both.
- A host writes only the shared layer and its own, and is refused while its copy is behind. After any
  write every other host must receive before it writes.
- `settings.list` shows the value in force and its layer, also for another yard of the same host
  (`settings-list-yard-v1`): one session per host, one call per yard.
- `settings.applied` says in which yards a saved value is not applied yet. It covers a named set of
  settings and is slow: read it when a page opens and after a change, never in the background.
- `config set --git --pull` receives newer settings and saves the value in one plan, so a host that is
  behind needs no separate step (`config-set-pull-v1`).
- `host.sync.history` shows which settings changed, when and, as the commit states it, on which host.
  It can look at the Git server without changing anything. A failure has a typed reason: network,
  sign-in, locked key, host key. A locked key can also be reported as a failed sign-in.
- A diverged or changed checkout is refused with the repair `config sync pull --set-aside`.
- Plans belong to one host. A change over several hosts can succeed on one and fail on another.
- Still missing in Subyard: a way to enter the passphrase of a host's key; one plan per host that also
  removes values in the way and applies; labels for the values of a setting.

## Steps
1. [ ] Read model: per host the value, its source and state. A host that cannot be read is unknown and
   never counts as the same.
2. [ ] "Shared settings" in the navigator: a table of settings by host, one setting on all hosts, and
   the hosts with their connection. Read-only.
3. [ ] "Make the same": value, hosts, one review, then steps host by host, each with its host's plan.
   Saving receives newer settings in the same plan. Veranda reads the host again after each step and
   counts it as in line only when the value is also applied, or says that this is unknown.
4. [ ] Partial result and continuing later, worked out from what the hosts report.
5. [ ] Hosts that are not chosen keep their value as an exception, written before the shared value. A
   host that connects later follows the shared value.
6. [ ] Stop sharing, a host joining with values of its own, first setup of the repository.
7. [ ] "Take the shared version" for a host whose settings have diverged, sent only from the repair
   that Subyard offers.

## Acceptance
- With two hosts and one repository a differing setting becomes the same in Veranda alone, including
  a value saved on one host that hides the shared one.
- When one host fails or is unreachable, the other one finishes and the result says so.
- Veranda does not lend this computer's key to a host.
- Depends on [p2-window-layout.md](p2-window-layout.md) and
  [p2-contract-revision-7.md](p2-contract-revision-7.md).
