# Design of the open tasks

What the tasks in this directory need beyond their own files: the mockup, the rules of the window and
the flows. A task file wins over these notes, and both win over the mockup. The last task that uses
this folder deletes it; rules that stay valid move to [docs/veranda/](../../veranda/README.md) before.

- [window.md](window.md): sections, checks, plans, wording, sizes, widgets, source files.
- [apps.md](apps.md): Herdr, Orca and VS Code of a yard: states, checks, connecting.
- [first-run.md](first-run.md): from an installed Veranda to a working yard; the dialogs it uses.
- [shared-settings.md](shared-settings.md): one setting on several hosts: states, actions, rules.
- [mockup/index.html](mockup/index.html): clickable mockup with the colours and state icons.

## Mockup

Open `mockup/index.html` in a browser; it needs no server and makes no external requests. A link to a
state is `index.html#s=SCENE&t=light|dark&w=wide|narrow&m=1&x=0`: `m` shows the data marks, `x` turns
on "Show advanced details". The notes under the window explain the scene.

- **Dotted mark, `0.43.0`:** the data or plan needs contract revision 7.
- **Dashed mark, `RPC` or `verify`:** missing in Subyard, or not confirmed in its contract.
- The Apps section and the page "Shared settings" need 0.43.0 as a whole; marks stand only at single parts.
- All names are invented. The coding tools are called Lathe, Plumb and Chisel; the real names and their
  number come from the engine.
- Texts are proposals for the wording. Values, times and lists are examples.

| Task | Scenes |
| --- | --- |
| [Window](window.md) (built) | `hosts` `large` `host` `yard` `search` `settings` `setting-edit` `host-settings` `envs` `repo` `repo-connect` `trust` `trust-revoke` `subyard-add` `network` `yard-invalid` `op-plan` `op-run` `op-unknown` `connect` `connect-key` `connect-done` `err-key` `err-unreachable` `err-missing` |
| [Wording](window.md#wording) (built) | `setting-file` `no-subyard`; any scene with `x=0` and `x=1` |
| [p2-no-terminal-actions](../p2-no-terminal-actions.md) | `add-project` `op-fail` `yard`; the menus of a host and a yard |
| [Administrator password](../../development.md#administrator-password) (built) | `op-password` `op-password-wrong` `fr-password` `fr-server-password` |
| [p2-apps-section](../p2-apps-section.md) | `apps` `apps-off` `apps-working` `apps-ready` `apps-attn` `apps-vm` `apps-stopped` |
| [p2-apps-connect](../p2-apps-connect.md) | `journey` `apps-ready` `apps-attn2` `apps-projects` `apps-remote` `apps-orca` |
| [p3-first-run](../p3-first-run.md) | `first-run` and all `fr-*`; `connect-nokey` `connect-nosubyard` `connect-old` `install` |
| [p3-secrets-and-github](../p3-secrets-and-github.md) | `secret` `github` `trust` |
| [p3-shared-settings](../p3-shared-settings.md) | all `sh-*`; `repo-diverged` |

The scenes of the shared settings that are marked "not built" show one review for several hosts. Veranda changes one
host at a time ([shared-settings.md](shared-settings.md)); they stay only for the look of the pages.

## Where the data comes from

The contract is `api/yard-rpc/v1` in Subyard; [contract/](../../../contract/yard-rpc/v1/) mirrors the
locked release.

| Shown | Source |
| --- | --- |
| Hosts, yards, state, projects | `owner.inventory` |
| Settings, their layers and descriptions | `settings.list`; `summary` since revision 7 |
| Is a saved value in force in the yards | `settings.applied` (7) |
| Settings that do not load | `settings.validate` (7) |
| Problems of a yard with cause and repair | `yard.readiness` (7) |
| Apps of a yard | `resource.list` (7) |
| Coding tools of a yard | `integration.status` |
| Environments; fields of the GitHub setup | `profile.list` |
| Is the host ready for a yard | `host.check` (7) |
| Can Subyard on the host change anything | `release.readiness` |
| Shared settings of a host, changed files | `host.sync.status`; `git.paths` since revision 7 |
| History, looking at the Git server | `host.sync.history` (7) |
| Trust and credentials | `credential.status`, `credential.list`; fingerprints since revision 7 |
| Servers that a host knows | `host.list` (7) |
| Computers with access to a yard | `access.list` (7) |
| Network of a host | `network.status` (7) |
| Administrator rights that a plan needs | `privilege` of the plan (7) |
| Apps on this computer, reachable ports, name of a server in Veranda | Veranda itself |

Each query is offered by a capability. A part whose capability is absent says which side needs an update
([development.md](../../development.md#functions-and-versions)); it never shows a passed check.

## Not in Subyard yet

The mockup marks these as dashed. Leave them out or say in one sentence what is missing.

- Progress of single steps while an operation runs; only its start and end are reported.
- Contents of file settings; descriptions of environments; labels for the values of a setting.
- The passphrase of a locked SSH key of a host.
- One plan per host that receives, removes values in the way and applies.
- A log excerpt for "Save report"; the report holds the checks and codes that Veranda has.

Confirm on a released engine before building on it:

- `--host-id` and `--init` of `config sync connect`: the contract has a fixture only for the address.
- Copying a folder from a computer without Subyard into a yard.
- Pairing a phone or another computer with Herdr or Orca.
- `profile enable|disable` with a scope over RPC.
