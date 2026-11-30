# Operator questions

Open questions only. Delete a question once it is answered and the answer is recorded where it
belongs (a decision in `docs/decisions.md`, a step in a task file).

## Required checks for `master`

The `master` ruleset requires no status checks. Proposed: `Native client on ubuntu-24.04`,
`Native client on ubuntu-24.04-arm`, `Native client on windows-2022`, `Linux GTK desktop`,
`Linux Debian package lifecycle`, `Analyze (rust)`, `public-content`, `secrets`, `workflows`, and
the `e2e.yml` lanes `x11 on 0.33.0`, `wayland on 0.33.0`, `x11-previous on 0.32.0`. Lane check
names contain the engine version, so they change when `dev/engines.json` moves. Which checks
become required is an operator setting.
