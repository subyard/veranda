# Apps of a yard

One page answers "why does my yard not appear in the app". The page explains itself once: "Apps that open
this yard: agent workspaces and editors on your computer."

## Row

Name and switch; one sentence with at most one main button; a line that opens the checks. The switch is the
service in the yard. VS Code has none, because nothing runs in the yard for it. The sentence is the first
thing that is wrong, or the success. While a change is being checked, keep previously known
switch positions visible and disable the switches. Clean readiness can predate a service stopping.
Only a finding from the host explains an unexpected stop.

| State | Sentence | Button |
| --- | --- | --- |
| Not possible in this yard (`unsupported`) | Herdr works with container yards only. | none |
| Yard stopped | Start the yard to see its apps. | Start yard |
| Off (not `selected`) | Not set up in this yard. | the switch |
| Being set up | Setting up Herdr in this yard… | Details |
| Selected, `down`, cause unknown | Not running in this yard. | the switch |
| The host reports an unexpected stop | Herdr stopped by itself. | Start Herdr |
| A finding | the text of the first finding | Repair, when it has a `repair` |
| `up`, app not on this computer | Ready in this yard. Herdr is not installed on this computer. | Get Herdr |
| `up`, Veranda never connected it | Ready in this yard. Veranda has not connected it to Herdr on this computer yet. | Connect |
| `up`, connected once, Herdr not asked since | Ready in this yard. Veranda connected it to Herdr on this computer before. | Check Herdr |
| `up`, not connected | Ready in this yard. Not connected to Herdr on this computer yet. | Connect |
| `up`, a check between this computer and the yard failed | its cause | its fix |
| Connected | Connected as "NAME" · 3 projects. Orca: Paired with Orca on this computer · 3 projects. | Open Herdr |
| The start of the yard was refused | The yard could not be started. It may be gone. | Start yard; Refresh |
| `unknown`, or a kind Veranda does not know | Veranda cannot tell the state of this app. | none |

Check again refreshes the page. Save report writes the checks to a file.
The menu of a row has "Connect a phone or another computer…" and, once connected, "Disconnect this computer…".
While Veranda does something on this computer the sentence says what; a result that needs the user stays
below it until the next try.

Asking Herdr starts it, so Veranda asks only after a press: Connect, Check Herdr, Check again. Opening the page
reads the files of Veranda, tries the login and asks Orca.

## Computers with access

The last group of the page lists the computers that the yard lets in: name, "This computer", fingerprint, and
what is wrong with an entry. Remove… is a plan that names the computer and says that its apps cannot log in any more.
"Allow another computer…" shows what the other device has to enter and takes its name and public key; letting it in
is a plan with the fingerprint. If the yard accepts keys that the list leaves out, the page says so.

## Checks

Checks use neutral titles, an icon and a result in words. Each failed check offers its available
fix unless the first problem already has that button above the checks. Passed yard checks stay
hidden. An unavailable check says so. The groups appear in the same order for every app.

| Group | Check | Fix | Source |
| --- | --- | --- | --- |
| This computer | App installed; Remote - SSH extension of VS Code | Get …; Install extension | Veranda checks for each desktop app separately from its command line tools |
| Yard | Running; turned on; service up | Start yard; the switch; Start | `resource.list` |
| Yard | Stays running after logout, right version, clean start | Repair | `yard.readiness` |
| Route | Herdr, VS Code: the yard accepts the key of this computer | Allow computer…; Use the other key…, if the SSH agent does not have that of the way | `access.list`, the keys here, a login |
| Route | Herdr, VS Code: the yard answers through its server | Reconnect, if the server failed; Restart yard…, if the yard closed the connection; both, if nothing tells which | a login |
| Route | Orca: the server has a Tailscale address; its port answers | none; one sentence | `client.endpoint`; Veranda tries the port |
| In the app | Herdr lists the yard and can log in; Orca is paired | Connect; Remove entry…; End service… | `hc machine ls --json`; `orca-ide status --environment NAME --json` |
| In the app | Projects are visible | Refresh projects (`sync`) | `yard.readiness` |

Whether the yard runs is the boolean `running` of `resource.list`; the state in the inventory is only shown.
While the yard is stopped or the app is off, that check comes first with its Start, and no other check offers
Connect: connecting would start the service that the user turned off. No typed fact tells a deleted yard: it is
only not running. If its Start is refused, the row says that the yard may be gone and adds Refresh.

`init` does not start SSH in the yard again; a stop and a start do, unless SSH is turned off there. Restarting ends
the work in the yard, so say it and offer it only if the yard may be the cause. The words of `ssh` tell:

- On the own host "Connection closed by 127.0.0.1 port N", with the port of the way, is the yard: Restart yard.
  The same after a restart means that SSH is turned off inside the yard, which Veranda cannot change.
- Over a server the last line is always "Connection closed by UNKNOWN port 65535". With a line of the first
  connection before it (refused, another host key, permission denied, forwarding prohibited) it is the server:
  Reconnect. Alone it can be either: Reconnect, then Restart yard. After a restart the text names both causes.

While Herdr has only the entry of the earlier yard, connecting adds nothing: that entry goes first. A new SSH agent
may have another key than the way. The user chooses it, allows it and the way is prepared again; it never changes
by itself. Only a key in the agent or the one that Veranda made is offered: another file may need a passphrase.
If the agent did not answer or has more keys than Veranda reads, the row says that and offers no other key.

Herdr keeps the SSH agent of the login that first started its service. Its answer `needs_login`, while Veranda
can log in, means an earlier agent: close Herdr, `hc server stop`, open it again. This ends the terminals that
Herdr runs on this computer, so say it and do it only on a click. An open Herdr starts its service again at once with
the old agent, and `hc` has no look that surely starts nothing (`server status` can start it), so the button says to
close Herdr first and the next check decides.

## Create yard

Show the apps found here that the host offers, selected by default. Keep choices across a
temporary loss of the profile list and a renewed creation review. After creation, open Apps
once if the user stayed. List the chosen apps until they run or the user dismisses the notice.
Include unsupported apps and explain why in their rows. A stopped yard offers Start yard.
Only the user opens a review, through the ordinary button or switch.

## Turning on and off

- On: a plan for the `bringUp` verb. It normally needs no administrator password in a ready container yard.
- Off: a plan for `shutdown`. It ends the sessions inside Herdr or the agents of Orca; the plan says so and
  the safe button has the focus.
- A connected Herdr, of any computer, blocks turning Herdr off and stopping or deleting the yard. If it is the
  one of this computer, offer to disconnect it before the plan, or to go on anyway. For others show the text of the
  refusal; "Disconnect Herdr here…" stands beside it.
- Offer only verbs in `plannable`.
- Keep Herdr and Orca under Environments if the host lacks the resource list. When the yard
  lists them as apps, their switches are on Apps alone.
- Coding tools are the second group of the page: a switch for each, state from `integration.status`.
  Signing in to a tool happens in the app, not in Veranda.

## Connect

By `client.kind`; an app of a known kind needs no new screen, only how to find and open it here. An app of an
unknown kind is listed with its switch and "Connect this app from the app itself".

**`ssh-machine` (Herdr)**

1. If the yard does not accept the key of this computer: plan `access add`, with the fingerprint.
   If Veranda does not find the key of an earlier connection, the row says that and offers "Create key".
2. `session.prepare` with kind `ssh`: user, relay port on the server, pinned key of the yard. The host that
   the user already trusts reports the key, so there is no question about it.
3. A private SSH alias through the pinned connection to the server, in a file of Veranda. `~/.ssh/config` is
   neither read nor changed, so the user allows nothing there and Orca does not list the alias as a server.
4. `hc machine add --name NAME --via "ssh -F FILE -T ALIAS" --json`, only while the app is `up`. Herdr keeps
   this command as the target of the machine, so the file keeps its place and the yard its alias.
   `NAME` is `client.name`; when it is absent, ask for one: at most 32 characters of `a-z`, `0-9`, `.`,
   `_`, `-`.

Read `hc machine ls --json` first; `hc` starts a stopped Herdr on this computer. Cases:

- The yard is already listed under another name: nothing is changed. It counts as connected if Herdr says so.
- The name belongs to another machine: ask for another name.
- An entry of an earlier yard with the same address: show it and replace it only after confirmation
  (`hc machine rm`). Veranda removes only entries that it added itself: the target is the recorded command.
- Only the state `connected` of Herdr counts as connected. While it is connecting, the page says so.

The ID of the Herdr service tells an earlier yard from one that cannot be reached, and names an entry that the
user made. It comes from the yard and proves nothing, so it never permits a change: `id` in `hc machine ls --json` against `id` in
`~/.local/state/herdr-core/default/core.json` of the yard, read over the alias. `herdr-core server status` is not
asked, because it starts a stopped service. `hc` writes its errors as JSON to the error output; the texts in
`why` are not a contract. A yard that was created anew can keep its own ID and gets a new one for Herdr.

**`pairing-link` (Orca)**

- Only with `route` `tailscale`. Otherwise: "Orca connects only through Tailscale", no button.
- `client.verb` issues the link over a protected stream. It is never shown. Orca takes it only as an
  argument of `orca-ide environment add --name NAME --pairing-code LINK --json`, not as an opened URL.
- Success is `reachable: true` from `orca-ide status --environment NAME --json`, not the exit status of
  `add`. `NAME` gets an ending that no other server has, so that the new entry is known by it. Say that the
  link is still valid only if Orca never got it; otherwise name the entry to look for and say nothing about
  the link.
- "Copy pairing link" copies it for one paste and takes it out of the clipboard after a minute or
  when Veranda closes or restarts after an update, unless something else was copied.
- Disconnect: `orca-ide environment rm` here. The yard keeps the permission: `orca-ide pair revoke ID` in the yard is
  not in the contract.
- Issuing the link restarts Orca in the yard and ends the agents inside its service: the plan says so.

**VS Code** needs no Connect: a project opens it. It needs the accepted key of this computer.

## Failures that nobody reports today

Each needs a visible cause on this page.

- The yard was created and no app was turned on, or was turned on and never connected.
- A second yard never appears, because a new yard has no apps.
- The yard was created anew and the app keeps the old entry.
- The service stops when nobody is logged in to the yard.
- The yard did not start with its host.
- The yard is listed without its projects.
- Orca is paired and Tailscale rules block the port.
- VS Code cannot sign in because the yard does not know the key.
- A yard cannot be stopped because an app is connected: refusal `yard-ssh-active`.
