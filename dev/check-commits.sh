#!/usr/bin/env bash
# Public rules for commit metadata in a range: authors, committers and messages.
# Usage: dev/check-commits.sh [RANGE]   (default: origin/master..HEAD)
#        dev/check-commits.sh --text FILE [LABEL]   (a pull request title and body)
# Reports every violation.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export LC_ALL=C.UTF-8
# shellcheck source=dev/public-patterns.sh
. dev/public-patterns.sh
status=0
fail() { printf '::error::%s: %s\n' "$1" "$2"; status=1; }
mapfile -t patterns < <(leak_patterns)

# Rules for text that becomes part of a commit message on master.
check_text() { # label, text
  local label="$1" text="$2" trailer emails p
  grep -qP '\p{Cyrillic}' <<< "$text" && fail "$label" "non-English (Cyrillic) text"
  grep -qiE "$AGENT_RE" <<< "$text" && fail "$label" "names an agent, model or session"
  # GitHub adds Co-authored-by trailers to squash merges; the e-mail and name rules cover them.
  while IFS= read -r trailer; do
    grep -qE '<[^>]*(@users\.noreply\.github\.com|^noreply@github\.com)>[[:space:]]*$' <<< "$trailer" ||
      fail "$label" "Co-authored-by trailer without a GitHub noreply address"
  done < <(grep -iE '^co-authored-by:' <<< "$text" || true)
  grep -qE "$DEV_PATH_RE" <<< "$text" && fail "$label" "development machine path"
  emails="$(personal_emails <<< "$text")"
  [ -z "$emails" ] || fail "$label" "e-mail address: $(tr '\n' ' ' <<< "$emails")"
  for p in "${patterns[@]}"; do
    grep -qiF -- "$p" <<< "$text" && fail "$label" "matches private/leak-patterns.txt"
  done
  return 0
}

# The pull request title and body become the squash commit message.
if [ "${1:-}" = --text ]; then
  check_text "${3:-text}" "$(cat -- "${2:?usage: check-commits.sh --text FILE [LABEL]}")"
  exit "$status"
fi

range="${1:-origin/master..HEAD}"
# A range that does not resolve must fail, not pass as "no commits".
list="$(git rev-list "$range")" || { printf '::error::cannot list commits in %s\n' "$range"; exit 1; }
mapfile -t commits <<< "$list"
[ -n "$list" ] || commits=()
for c in "${commits[@]}"; do
  short="commit ${c:0:12}"
  for email in "$(git show -s --format=%ae "$c")" "$(git show -s --format=%ce "$c")"; do
    grep -qE '@users\.noreply\.github\.com$|^noreply@github\.com$' <<< "$email" ||
      fail "$short" "author or committer e-mail is not a GitHub noreply address"
  done
  check_text "$short" "$(git show -s --format='%an%n%cn%n%B' "$c")"
done
printf 'checked %d commit(s) in %s\n' "${#commits[@]}" "$range"
exit "$status"
