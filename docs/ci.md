# CI

`.github/workflows/ci.yml` runs on every pull request and every push to `master`; a new push to a
pull request cancels the check of the previous one. `bash dev/check.sh` runs the same checks
locally. Each check reports all violations, not only the first.

| Check | Script | What it catches |
|---|---|---|
| Secrets | `dev/check-secrets.sh` | gitleaks over the full git history and the uncommitted working tree |
| Public content | `dev/check-repo.sh` | the rules in [Public content](#public-content) |
| Commits | `dev/check-commits.sh [RANGE]` | author or committer e-mail that is not a GitHub noreply address; in messages: non-English text, agent, model or session names, `Co-authored-by` trailers without a GitHub noreply address, development machine paths, e-mail addresses and leak patterns. CI checks the pull request's commits or the pushed ones (the whole history without a reachable base); locally `origin/master..HEAD`. With `--text FILE` it applies the message rules to a pull request's title and body, which become the squash commit message; CI reruns it when they are edited |
| Links | `dev/check-links.py` | relative Markdown links whose file or heading does not exist |
| Display tests | `dev/check-display-tests.py` | a GTK display test that no list of `native.yml` runs, and a listed name without a test |
| E2E helpers | `dev/ci/e2e-scripts-test.py` | lane names, metacharacters and the matrix of `plan-e2e.py`; file names `e2e-evidence.py` may write |
| Workflows | `dev/lint-workflows.sh` | actionlint, zizmor and ShellCheck; secrets outside an environment or in a pull request workflow (below) |
| Dependency review | `ci.yml`, pull requests only | a new dependency with a known vulnerability of moderate or higher severity |
| Native client | `.github/workflows/native.yml` | `python3 dev/check-veranda.py` on Linux x86_64 and arm64 and Windows, against the [locked Subyard engines and contract](development.md#contract-and-engines) on Linux; the GTK desktop checks on Linux under Xvfb; not part of `dev/check.sh` |
| Linux Debian package lifecycle | `.github/workflows/native.yml` | builds and validates two stable `.deb` fixture versions on Ubuntu 24.04 amd64, then checks install, upgrade, rollback, app data preservation, isolated X11 GTK launch/close and, with only the dependencies of the package installed, its icons with `dev/e2e/veranda-package.sh`, uploading the fixture logs on failure; SDK-preloaded dependency metrics are not clean-machine costs; not part of `dev/check.sh` |
| Dependency audit | `.github/workflows/dependency-audit.yml` | `dev/audit-deps.sh`: OSV-Scanner over `client/Cargo.lock`, `desktop/Cargo.lock` and `measurement/Cargo.lock`, daily and when a lockfile changes; needs the network, not part of `dev/check.sh` |
| macOS | `.github/workflows/macos.yml` | `python3 dev/check-veranda.py` on macOS, daily and on demand (hosted macOS runners are scarce); not a merge gate |
| E2E | `.github/workflows/e2e.yml` | the GUI-free `remote` lane on current and previous engines, the `release-gui` admission/refusal lane, and the [physical GUI lanes](development.md#physical-lanes) on disposable hosted runners against released engines, on every pull request, daily and on demand; the `x11-remote-ui` and `wayland-ime` lanes only on demand; not part of `dev/check.sh` |
| CodeQL | `.github/workflows/codeql.yml` | code scanning of Rust and the workflows |

Tools (actionlint, zizmor, gitleaks, yq and OSV-Scanner) are official release binaries pinned by version and SHA-256 in `dev/pinned-tool.sh` and cached in `.build/tools/`. Actions are pinned by
commit SHA; Dependabot updates them weekly after a 7-day cooldown.

## Public content

`dev/check-repo.sh` checks tracked and untracked files:

- no keys, credentials or local config files (`.pem`, `.key`, SSH keys, `.env`, `.netrc` and
  similar), no build outputs (packages, executables, shared libraries, Python bytecode), no file
  over 1 MiB;
- English only: no Cyrillic text;
- no development machine paths (home directories, workspace and agent scratch directories),
  except the product conventions and fixtures listed in `dev/public-allow.txt`; binary files are
  checked through their printable strings;
- no e-mail addresses except GitHub noreply addresses, `git@github.com`, `support@github.com`
  (Dependabot's `Signed-off-by`) and reserved example domains;
- no links into the local `private/` overlay, inline or reference-style;
- no agent, model or session names under `docs/`;
- a Dependabot entry for every package ecosystem in use (Cargo, Go modules);
- when the gitignored `private/leak-patterns.txt` exists, none of its fixed strings, one per line,
  case-insensitive. `dev/check-commits.sh` applies the same list to commit messages.

The leak-pattern list exists only on the operator's machine, so CI cannot apply it. The same
strings belong in GitHub secret scanning custom patterns with push protection, which reject a push
that contains them.

## Secrets in workflows

There is no workflow with secrets yet. When one is added, its secrets belong to a GitHub
environment that allows only `master` or release tags and needs a reviewer; that protection is a
repository setting no check here can see. `dev/lint-workflows.sh` enforces the part in the files.
It reads the workflows as YAML with the pinned `yq` and looks for `secrets` in every expression and
every job and step `if` condition; `secrets.GITHUB_TOKEN` alone is exempt.

- A secret is used only inside a job that names its `environment` as a non-empty literal; not in
  workflow-level keys.
- No job passes secrets to a called workflow (`secrets: inherit` or a `secrets` mapping).
- A workflow that pull requests or comments trigger, and every local workflow it calls, uses no
  secret and no `environment`, and calls no workflow from another repository.
- Second opinion: zizmor's auditor-level `secrets-outside-env` audit with its configuration and
  ignore comments switched off.

`dev/lint-workflows.sh --self-test` runs these rules on `dev/testdata/lint-workflows/`: every
`bad/` workflow must be rejected and every `good/` one accepted.

## Repository settings

Settings that no file can enforce; the operator keeps them on:

- secret scanning with push protection, non-provider patterns, validity checks and the custom
  patterns above;
- dependency graph (the dependency review job fails without it), private vulnerability
  reporting, Dependabot alerts and security updates;
- a `master` ruleset: pull requests only, no force push or deletion, CodeQL code scanning, and
  the required checks `secrets`, `public-content`, `workflows`, `dependency-review`,
  `Analyze (actions)` (`ci.yml`, `codeql.yml`), `Native client on ubuntu-24.04`,
  `Native client on ubuntu-24.04-arm`, `Native client on windows-2022`, `Linux GTK desktop`,
  `Linux Debian package lifecycle` (`native.yml`), `x11`, `wayland`, `x11-previous` (`e2e.yml`).
  They take at most about 5 minutes together. `Analyze (rust)` is not required; its findings are
  code scanning alerts;
- merges: squash only, made by an account whose commit e-mail is a GitHub noreply address.
  GitHub adds a `Co-authored-by` trailer for every other commit author in the pull request, so
  every commit author needs a GitHub noreply address too;
- Actions: read-only default token, Actions may not create or approve pull requests, SHA pinning
  required;
- CodeQL default setup disabled, because it rejects the advanced setup's results.

GitHub disables scheduled workflows in a public repository after 60 days without activity; they
have to be enabled again by hand.
