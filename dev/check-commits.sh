#!/usr/bin/env bash
# Public rules for commit metadata in a range: authors, committers and messages.
# Usage: dev/check-commits.sh [RANGE]   (default: origin/master..HEAD). Reports every violation.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export LC_ALL=C.UTF-8
# shellcheck source=dev/public-patterns.sh
. dev/public-patterns.sh
range="${1:-origin/master..HEAD}"
status=0
fail() { printf '::error::commit %s: %s\n' "$1" "$2"; status=1; }

# A range that does not resolve must fail, not pass as "no commits".
list="$(git rev-list "$range")" || { printf '::error::cannot list commits in %s\n' "$range"; exit 1; }
mapfile -t commits <<< "$list"
[ -n "$list" ] || commits=()
mapfile -t patterns < <(leak_patterns)
for c in "${commits[@]}"; do
  short="${c:0:12}"
  for email in "$(git show -s --format=%ae "$c")" "$(git show -s --format=%ce "$c")"; do
    grep -qE '@users\.noreply\.github\.com$|^noreply@github\.com$' <<< "$email" ||
      fail "$short" "author or committer e-mail is not a GitHub noreply address"
  done
  message="$(git show -s --format='%an%n%cn%n%B' "$c")"
  grep -qP '\p{Cyrillic}' <<< "$message" && fail "$short" "non-English (Cyrillic) text in the message"
  grep -qiE "$AGENT_RE" <<< "$message" && fail "$short" "the message names an agent, model or session"
  # GitHub adds Co-authored-by trailers to squash merges; the e-mail and name rules cover them.
  while IFS= read -r trailer; do
    grep -qE '<[^>]*(@users\.noreply\.github\.com|^noreply@github\.com)>[[:space:]]*$' <<< "$trailer" ||
      fail "$short" "Co-authored-by trailer without a GitHub noreply address"
  done < <(grep -iE '^co-authored-by:' <<< "$message" || true)
  grep -qE "$DEV_PATH_RE" <<< "$message" && fail "$short" "development machine path in the message"
  emails="$(personal_emails <<< "$message")"
  [ -z "$emails" ] || fail "$short" "e-mail address in the message: $(tr '\n' ' ' <<< "$emails")"
  for p in "${patterns[@]}"; do
    grep -qiF -- "$p" <<< "$message" && fail "$short" "the message matches private/leak-patterns.txt"
  done
done
printf 'checked %d commit(s) in %s\n' "${#commits[@]}" "$range"
exit "$status"
