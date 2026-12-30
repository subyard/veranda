# Veranda — agent instructions

Veranda is the native desktop client for [Subyard](https://github.com/subyard/subyard), written in
Rust with gtk4-rs. It talks to the Subyard engine only through the published Yard RPC contract.
Accepted decisions are in [docs/decisions.md](docs/decisions.md).

## Public repository

Everything here is in English. `bash dev/check.sh` enforces the public content rules, including a
GitHub noreply address as commit author and committer e-mail ([docs/ci.md](docs/ci.md)).

## Private overlay

An operator may keep private rules, task plans and notes in `private/`, a separate repository
ignored here. If `private/AGENTS.md` exists, read and follow it in addition to this file.
The operator runs the shared [private-sync](https://github.com/Dmitry-Borodin/dev-flow/blob/master/skills/private-sync/SKILL.md)
skill manually to sync `private/`; agents must never invoke it on their own.
If the overlay is missing and no other instructions say where task plans and notes live,
ask the operator.

`private/leak-patterns.txt` lists fixed strings (names, hosts, addresses) that the repository and
commit checks reject. Never copy overlay content into tracked files, and never link to it.

@private/AGENTS.md

## Development workflow

Develop with the [dev-flow](https://github.com/Dmitry-Borodin/dev-flow) skill. If it is not
loaded, stop and ask the operator. Parameters:

- **Tasks and instructions:** the private overlay above, tasks in `private/tasks/`.
- **Commits:** the coordinator commits the accepted candidate, pushes its branch and opens the pull
  request.
- **Checks:**

  | dev-flow kind | Veranda |
  | --- | --- |
  | Local | `bash dev/check.sh`; `python3 dev/check-veranda.py` and the GTK desktop checks in [desktop/README.md](desktop/README.md) for code changes |
  | Base CI | `ci.yml`, `native.yml` (native client, GTK desktop and Linux Debian package lifecycle), `codeql.yml` on every pull request and push to `master`; `e2e.yml` (physical GUI lanes, [docs/development.md](docs/development.md#physical-lanes)) on every pull request and daily |
  | Extended CI | `macos.yml`, daily or by dispatch; the manual `e2e.yml` lanes by dispatch |

- **Pull requests:** defect fixes get the `bug` label. Code areas for the statistics:
  [dev/pr-areas](dev/pr-areas).

## Subyard boundary

Change only this repository. Engine and contract changes are proposed in subyard/subyard. Tests use
published Subyard releases, never Subyard source.
