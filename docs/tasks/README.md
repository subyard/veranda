# Tasks

One Markdown file per task in this directory. Task files are public: English, no private data,
no names of people, agents or models, no history.

[design/](design/README.md) holds the mockup and the design notes that the open tasks use, with the
scenes of each task.

## Names

The file name is the task slug with a priority prefix, as in dev-flow:

- `pN-<slug>.md`: executable work, `N` is the priority (0 is highest).
- `bpN-<slug>.md`: a defect fix; `bp0` blocks development (red `master`, flaky CI, broken tools).
- `plan-<slug>.md`: open decisions; the prefix is dropped once they are settled.

The branch for a task is its slug without prefixes.

## Format

```markdown
# Short task title

**Goal:** what must be true when the task is finished.
**Status:** not started | in progress | blocked: reason | awaiting merge: PR link

## Facts
- Current facts the work relies on: code locations, measurements, links. No history.

## Steps
1. [ ] An agent step with the check that proves it.

## Acceptance
- How the result is verified.
```

Keep the status and remaining steps current; remove finished steps. The pull request that meets
the goal deletes the task file. Operator decisions are questions in
[questions.md](questions.md), not steps.
