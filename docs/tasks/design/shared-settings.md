# Settings on several hosts

One list of shared settings, kept in the user's private Git repository; every connected host follows it. A host can
differ in two ways: by an **exception** written in the shared settings, or by a value **saved on the host**, which hides
the shared one without telling. The page finds the second.

The page shows all hosts together. Every change is one plan of one host, opened from the row of that host.

## Pages

- **Settings:** rows are the settings that may be shared (scope `shared`, `syncable`), columns the hosts. Up to three
  hosts as columns with values, up to five as glyphs with names, more as glyphs with counts in words.
- **Hosts:** who follows the shared settings, who is behind, not connected or unreachable.
- **One setting:** a sentence, then the hosts; a host unfolds to its yards, with advanced details to all layers. Hosts
  that need attention come first.
- The Repository section of a host links here, and so does the dialog of a setting that may be shared.
- File settings show only whether a host takes the file from the shared settings. Secrets never appear.

## States of a host

| Label | Meaning | From | Action |
| --- | --- | --- | --- |
| Shared | follows the shared value | effective layer: Git, shared | none |
| Exception | own value in the shared settings; needs no attention | effective layer: Git, this host | Use shared value… |
| Own value | hides the shared one | effective layer: saved on the host | Use shared value… |
| Yard differs | a yard has its own value | the layers of that yard | Use shared value… |
| Differs from the shared copy | both sides have changes, or files were changed by hand | `host.sync.status`, `host.sync.history` | Take the shared version… |
| Not received | the host is behind | `host.sync.history`, `host.sync.status` | Receive…; also Keep this host's value |
| Not applied | saved, a yard runs with the old value | `settings.applied` | Apply… |
| Not sent | something saved on the host is not on the Git server; also said beside every other state | `host.sync.status`, `host.sync.history` | the page Repository of the host |
| Not known | its Subyard does not have the setting | absent in `settings.list` | Update Subyard… |
| Unknown | the host does not answer; last value in grey | connection | none |

Three things are kept apart in a row: whether its value can be compared with other hosts, what is outstanding, and the one
action that is suggested. What is not sent goes before removing a value in the way and before applying.

**Cannot tell whether newer settings wait:** the host has no fresh answer of the Git server and knew of nothing at its last look. The row says this sentence, not that the host is behind, and
has "Receive…". A value in the way is offered for removal only after a receive, also one that had nothing to do. That
holds until the page is refreshed or Veranda changes the shared settings on another host.

Layers, weakest first: default; Git shared, host, yard; saved on the host for all yards, host, yard. A value can be hidden
by several of them. `ENVIRONMENT_PROFILES_ADD` and `ENVIRONMENT_PROFILES_REMOVE` add up over the layers instead, so none
replaces another.

## Changing a setting

- **Save** asks where: only on this host, or on all hosts that share these settings. The second receives newer settings and
  saves in one plan, and says of each other host of the same repository what is known: it takes the value when it
  receives, keeps its own value, has a yard with its own value, has something unsent and cannot receive before that, or
  nothing is known. One line for each kind, the warnings first, and one for the hosts that are still being read.
- The host is read again when the dialog opens and before the plan. If the setting changed in a yard, or Veranda cannot
  tell, the dialog says which of the two and does not go on: the plan names a replaced value only if it arrives with that
  plan. "Review again" after a plan that is over or lost makes the same comparison with what the dialog showed.
  If the user opens another dialog meanwhile, it does not go on by itself and stays in the bar.
- Only an answer of the Git server that the host has something unsent, or differs, closes the way for all hosts. The
  host's own count can be old: the dialog has the server asked once, and without an answer the plan of the host decides.
- "It did not reach the Git server" is said only if the list of what the host has not sent names the setting with the
  saved value. Otherwise the end of the operation stays, with the general warning; an unknown end has it in a line of
  its own. The list is asked for after a save that failed or whose end is unknown, and on the page "Shared settings"
  as long as that host has something unsent. Both lead to the page Repository, and follow each later answer of the
  host.
- A draft ends only when a save of exactly that value ended or is known to be on the host. A removal never ends one.
- **Receive** takes everything that is new; the plan lists it. **Apply** takes everything that waits in the yard.
- **Keep this host's value** saves the value in force on the host before it receives. It is offered only if no yard gets
  another value by it; otherwise the row names the yards that would change.
- **Use shared value** empties the weakest place in the way, and is offered again until none is left.
- **Take the shared version** sets the host's own changes aside on that host. Nothing is deleted or sent.
- **Remove the shared value** on one host; the others receive. The page says what each host has afterwards,
  and where that is not known: a yard that was not read, or values that add up.
- After each operation the host is read again, and the next row that needs attention has the suggested button. Nothing
  is stored: a host that was off shows what it lacks when it answers.
- After an operation that wrote to the Git server, also a failed one, every connected host of the repository is read again
  with a fresh look at the server, whichever page is open. Until its answer a row says "Checking…".

## Rules

- A row comes from the latest answer of its own host. An operation on the host discards that answer, and also one that was
  asked for before it. Only a current answer "not connected" leaves a host out.
- Unknown, unreachable, a yard that was not read and a value that is not shown in full are never "the same", in whatever
  state the row is. The sentence of the setting says how many hosts could not be compared.
- "Not received" needs the host's own answer that it is behind, with a list that names the setting or is not whole.
- "Applied" needs `settings.applied` of the same answer. It covers only the settings in `tracked`, takes seconds and
  does not compare stopped yards. For the others say that it is not known.
- While a host removes what is in the way, its value stays as it was until it is the shared one, never a third.
- Hosts are compared and counted only within one repository address.
- Another host never forbids a change. Where it matters, a sentence says so.
- Changes that wait on a host are sent only from its page Repository, which shows all of them.

## Limits

- What a host knows of the Git server without a fresh look can be old. "As of the last look" says so, or the
  time of an earlier look. Such an answer ends with any operation on the host, with any change on its Git server,
  and when the host names another repository or host ID.
- A newer question to a host also asks for what the last one had asked and got no answer to. A host that was away after a
  change on the Git server is read when it is back.
- Subyard does not show an address that is a path on the host, so such hosts are not compared.
- Open coding tool sessions keep the old value until they are restarted. One sentence says so.

## Setting up and joining

One dialog connects a host, from this page and from the Repository page of the host. Each host has a plan of its own.

- **No repository yet:** the user creates an empty private repository at the Git service and enters its address. One
  host is chosen and starts the list there. No value changes.
- **What is in the repository** is a question to the user when no known host follows the address: the refusals of
  Subyard do not tell an empty one from another.
- **The next host:** the page offers the hosts that are not connected one after another, with the address of the last
  one. Subyard shows an address without the name of its user, so after a restart the dialog says that it may be missing.
- A host that joins keeps its own values, which are stronger. The dialog says so before the plan, names the settings
  whose shared value stays hidden, and lists every value in force that changes. The list stands in the plan too.
- The dialog reads every host anew when it opens, takes one host that knows all that is shared and compares the values.
- The offer is closed with a reason while that list cannot be made: a yard was not read, or no connected host knows all
  that is shared. It stays open, with a sentence on what is not known, if no host is known to follow the address, and for a
  setting with a value from a place that Veranda does not know.
- Exceptions that the shared settings kept for a host of this name come back with it. Only the plan shows that, by
  its file; the dialog says so.
- **Leaving in the middle** needs no note: the page offers what the answers of the hosts leave open. An address that was
  entered stays as a draft, and the first page names it and its host. 
- **A copy that cannot be used** has the same words on both pages. One that is gone can be connected again. One without
  a repository, as after a first change that the server refused, is not offered again: no operation of Subyard repairs it.
  Another host can start the list; if none is left, the page says so and has no button for it.
- A host signs in to the Git server with its own key. "auth" as the reason of a failure can also be a locked key.
- A host needs a Git identity (`user.name`, `user.email`) before it can start the list or save. The refusal
  has no typed reason, and no plan sets them: the dialog says it before, and a refusal names it as a likely cause.
- The host ID is the host name unless it was chosen when the host connected. Two hosts with one ID share one set of
  exceptions, and Subyard does not notice. Saved connections have different IDs, so the only pair that Veranda can see is
  this computer and one server. It does not connect the second one while the first one says that it is connected, or said so
  in its last answer. A repository with another name, the last part of its address, does not count; the rest of two addresses
  can differ for one repository. If the first one is silent, the offer stays open and the dialog names it: it can be the
  same machine under another address.
