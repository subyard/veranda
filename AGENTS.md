# Veranda — agent instructions

Veranda is the native desktop client for [Subyard](https://github.com/subyard/subyard), written in
Rust with gtk4-rs. It talks to the Subyard engine only through the published Yard RPC contract.
Accepted decisions are in [docs/decisions.md](docs/decisions.md).

## Public repository

- Everything here is public: code, docs, task files, commits, pull requests, issues. Write it in
  English and keep it generic.
- Never add secrets, credentials, personal data (names, e-mail addresses, hostnames, account or
  machine identifiers), development machine paths or internal notes. Use example values:
  `example.com`, RFC 5737 addresses, `$HOME` instead of a home directory path.
- No attribution to agents or models in files, commits or pull requests, and no `Co-authored-by`
  trailers. Commit author and committer e-mail is a GitHub noreply address.
- `bash dev/check.sh` enforces what a script can see ([docs/ci.md](docs/ci.md)). Passing it does
  not make content safe to publish: read what you add.

## Local overlay

An operator may keep local rules and notes in `private/`, which is gitignored and never committed.
If `private/AGENTS.md` exists, read and follow it as well. `private/leak-patterns.txt` lists fixed
strings (names, hosts, addresses) that the repository and commit checks reject. Never copy overlay
content into tracked files, and never link to it.

## Development workflow

Develop with the [dev-flow](https://github.com/Dmitry-Borodin/dev-flow) skill. If it is not
loaded, stop and ask the operator. Parameters:

- **Tasks:** public task files in [docs/tasks/](docs/tasks/README.md), changed in the pull request
  that does the work.
- **Operator questions:** [docs/tasks/questions.md](docs/tasks/questions.md).
- **Commits:** the coordinator commits the accepted candidate, pushes its branch and opens the pull
  request. Merge only with operator consent.
- **Checks:**

  | dev-flow kind | Veranda |
  | --- | --- |
  | Local | `bash dev/check.sh` |
  | Base CI | `ci.yml` and `codeql.yml`, on every pull request and push to `master` |

- **Pull requests:** an imperative English title; the body says what changed and why, how it was
  verified and its limits. Defect fixes get the `bug` label. Code areas: `product`, `tests`,
  `tools`, `documentation`.

## Subyard boundary

Change only this repository. Engine and contract changes are proposed in subyard/subyard. Tests use
published Subyard releases, never Subyard source.
