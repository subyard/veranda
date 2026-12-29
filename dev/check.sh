#!/usr/bin/env bash
# All local repository checks. Runs every check and reports each failure.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
failed=()
for check in check-secrets check-repo check-commits lint-workflows; do
  printf '== %s\n' "$check"
  bash "dev/$check.sh" || failed+=("$check")
done
printf '== check-links\n'
python3 dev/check-links.py || failed+=("check-links")
printf '== check-display-tests\n'
python3 dev/check-display-tests.py || failed+=("check-display-tests")
printf '== e2e-scripts-test\n'
python3 -I -B dev/ci/e2e-scripts-test.py || failed+=("e2e-scripts-test")
printf '== lint-workflows --self-test\n'
bash dev/lint-workflows.sh --self-test || failed+=("lint-workflows --self-test")
[ "${#failed[@]}" -eq 0 ] || { printf 'failed: %s\n' "${failed[*]}" >&2; exit 1; }
printf 'all checks passed\n'
