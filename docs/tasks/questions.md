# Operator questions

Open questions only. Delete a question once it is answered and the answer is recorded where it
belongs (a decision in `docs/decisions.md`, a step in a task file).

## Required checks for `master`

The `master` ruleset requires no status checks. Proposed, all within about 4 minutes and running in
parallel (about 5 minutes for a pull request): `secrets`, `public-content`, `workflows`,
`Native client on ubuntu-24.04`, `Native client on ubuntu-24.04-arm`,
`Native client on windows-2022`, `Linux GTK desktop`, `Linux Debian package lifecycle`, and the
`e2e.yml` lanes `x11`, `wayland`, `x11-previous`. Not proposed: CodeQL `Analyze (rust)` (about
4 minutes, findings arrive as code scanning alerts). Lane names carry no engine version, so a bump
in `dev/engines.json` keeps them. Which checks become required is an operator setting.
