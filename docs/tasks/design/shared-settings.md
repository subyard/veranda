# Settings on several hosts

One list of shared settings, kept in the user's private Git repository; every connected host follows it. A host can
differ in two ways: by an **exception** written in the shared settings, or by a value **saved on the host**, which hides
the shared one without telling. The page finds the second.

For each setting and host three questions, in this order: is the value written in the shared settings, has the host
received it, is it applied in its yards. A host that cannot be read is unknown and never counts as the same.

## Pages

- **Settings:** rows are the settings that may be shared (scope `shared`, `syncable`), columns the hosts. Up to three
  hosts as columns with values, up to five as glyphs with names, more as glyphs with counts in words.
- **Hosts:** who follows the shared settings, who is behind, not connected or unreachable.
- **One setting:** a sentence with one action, then the hosts; a host unfolds to its yards, with advanced details to all
  layers. Hosts that need attention come first.
- The Repository section of a host links here, and so does the dialog of a setting that may be shared.
- File settings show only whether a host takes the file from the shared settings. Secrets never appear.

## States of a host

| Label | Meaning | From | Action |
| --- | --- | --- | --- |
| Shared | follows the shared value | effective layer: Git, shared | none |
| Exception | own value in the shared settings | effective layer: Git, this host | none |
| Own value | hides the shared one | effective layer: saved on the host | Use shared value… |
| Yard differs | a yard has its own value | the layers of that yard | Use shared value… |
| Not received | the host is behind | `host.sync.history`, `host.sync.status` | Receive… |
| Not applied | saved, a yard runs with the old value | `settings.applied` | Apply… |
| Not known | its Subyard does not have the setting | absent in `settings.list` | Update Subyard… |
| Unknown | the host does not answer; last value in grey | connection | none |

Layers, weakest first: default; Git shared, host, yard; saved on the host for all yards, host, yard. A value can be hidden
by several of them.

`settings.applied` covers only the settings in `tracked`, takes seconds and does not compare stopped yards. For the others
say that it is not known.

## Make the same

1. Value: one that exists on a host. Hosts: ticks. Each host says what changes on it.
2. Only when a host is not ticked: **share, and the others keep theirs as exceptions** (default), or **do not share and save
   the value on each chosen host**. Subyard has no value for a group of hosts, and Veranda keeps no groups.
3. One review of the whole intent: who saves, what is removed where, in how many yards it is applied, how many
   confirmations follow.
4. The run: a list by host. Each step has the plan of its host, confirmed once. "Apply in N yards" is one confirmation for N
   plans. Applying takes everything that waits in the yard, not only this setting.
5. "In line: N of M". A host counts after it was read again.

### Order

1. Read every chosen host again. Unreachable: "when it answers". Setting not known: skipped with the reason.
2. Exceptions of the hosts that are not chosen, before the shared value exists. So no value in force changes early.
3. The shared value, once, by a chosen reachable host; this computer first.
4. Each chosen host: receive, remove what is in the way, apply. The host that saved does not receive.

Every save leaves the other hosts one change behind, and a host that is behind cannot save. A save after a save by another
host therefore uses `--pull`: it receives and saves in one plan, and the review names both.

| Run | Confirmations |
| --- | --- |
| Two hosts, both chosen | 4 |
| Two hosts, one not chosen | 3 |
| Three hosts, all chosen | 6 |
| Three hosts, one not chosen | 5 |
| Stop sharing, each keeps the value, two hosts | 3 |
| Stop sharing, each keeps the value, three hosts | 4 |
| Stop sharing, back to the default, two hosts | 4 |

The numbers are for the values in the mockup; a host without a value in the way or without a change needs fewer.

**Stop sharing.** Each host keeps the value: every host writes it as its own, this computer last, which then removes the shared
value. Back to the default: one host removes it, the others receive and apply. Exceptions stay.

**Changed later on another host.** "Receive here" or "Change back". The host that is up to date saves, so this computer does not
take the unwanted value first. The history names the time and, as the commit states it, the host.

## Failures

| Case | Behaviour |
| --- | --- |
| A host cannot receive | It stays as it was; the others go on. Typed reason; "auth" also names a locked key. "Try again…" is a new plan |
| An exception cannot be written | The shared value is held back |
| The host that is not chosen is unreachable | The review warns: the shared value can reach it before its exception |
| Somebody else saved meanwhile (`plan_stale`) | Nothing changed; plan again |
| Saved, but not sent to the Git server | The change waits on the host; offer to send it |
| A plan expired | Back to "Review plan…" |
| Connection lost during a step | Read the host before offering anything |
| The user leaves, or Veranda restarts | "Not finished" on the overview with Continue; what is left comes from the hosts, not from a log |
| A yard is stopped | Saved; not compared until it runs |
| Open coding tool sessions | One sentence: they keep the old rule until they are restarted |

## Setting up and joining

- **No repository yet:** the address of an empty private repository that the user creates at the Git service, and the hosts.
  The first host starts the list, the others connect. No value changes.
- **A host joins:** before the plan show what changes on it (no value of its own) and what stays (its own value is stronger). Each
  difference: use the shared value, keep as an exception, decide later. Each choice is a later step.
- A host signs in to the Git server with its own key.
