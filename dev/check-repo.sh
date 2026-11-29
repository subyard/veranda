#!/usr/bin/env bash
# Public repository rules for tracked and untracked files. Reports every violation.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export LC_ALL=C.UTF-8
# shellcheck source=dev/public-patterns.sh
. dev/public-patterns.sh
mapfile -d '' files < <(git ls-files -z --cached --others --exclude-standard)
status=0
fail() { # file, message[, line]
  if [ -n "${3:-}" ]; then
    printf '::error file=%s,line=%s::%s\n' "$1" "$3" "$2"
  else
    printf '::error file=%s::%s\n' "$1" "$2"
  fi
  status=1
}

for f in "${files[@]}"; do
  [ -f "$f" ] || continue
  case "${f##*/}" in
    *.pem|*.key|*.p12|*.pfx|*.jks|*.keystore|*.gpg|*.asc|id_rsa*|id_ecdsa*|id_ed25519*|\
    known_hosts|authorized_keys|.env|.env.*|.netrc|*.kdbx)
      fail "$f" "keys, credentials and local config must not be in the repository" ;;
    *.deb|*.rpm|*.AppImage|*.flatpak|*.exe|*.dll|*.so|*.so.*|*.dylib|*.msi|*.dmg|*.pyc|*.pyo)
      fail "$f" "build outputs must not be in the repository" ;;
  esac
  if [ "$(stat -c %s "$f")" -gt 1048576 ]; then
    fail "$f" "file is larger than 1 MiB"
  fi
done

# Dependency updates must be switched on in the same change that adds the manifest.
listing="$(printf '%s\n' "${files[@]}")"
tracked() { grep -qE -- "$1" <<< "$listing"; }
dependabot() {
  grep -qE "^[[:space:]]*-?[[:space:]]*package-ecosystem:[[:space:]]*[\"']?$1[\"']?[[:space:]]*(#.*)?\$" \
    .github/dependabot.yml 2>/dev/null || fail .github/dependabot.yml "Dependabot must cover the $1 ecosystem"
}
if tracked '(^|/)Cargo\.toml$'; then dependabot cargo; fi
if tracked '(^|/)go\.mod$'; then dependabot gomod; fi

# Text rules (docs/ci.md#public-content). git grep exits 1 for no match; anything else is an error.
grep_hits() { # git grep options, pattern and pathspecs; prints file:line:text
  local rc=0
  git grep -nI --untracked "$@" || rc=$?
  [ "$rc" -le 1 ] || { printf '::error::git grep failed (exit %s): %s\n' "$rc" "$*"; return 1; }
}
scan() { # message, then grep_hits arguments
  local message="$1" hits hit rest; shift
  hits="$(grep_hits "$@")" || { status=1; return; }
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    rest="${hit#*:}"
    fail "${hit%%:*}" "$message: ${rest#*:}" "${rest%%:*}"
  done <<< "$hits"
}
scan "non-English (Cyrillic) text" -P '\p{Cyrillic}' -- .
# Allowed strings (dev/public-allow.txt) are removed from a hit before the rule is applied again.
mapfile -t allowed < <(grep -v -e '^#' -e '^[[:space:]]*$' dev/public-allow.txt 2>/dev/null || true)
hits="$(grep_hits -E "$DEV_PATH_RE" -- . ':!dev/public-allow.txt')" || status=1
while IFS= read -r hit; do
  [ -n "$hit" ] || continue
  rest="${hit#*:}"
  text="${rest#*:}"
  for a in "${allowed[@]}"; do text="${text//"$a"/}"; done
  grep -qE "$DEV_PATH_RE" <<< "$text" && fail "${hit%%:*}" "development machine path: ${rest#*:}" "${rest%%:*}"
done <<< "$hits"
# Binary files embed paths too (bytecode, archives, frames); check their printable runs.
for f in "${files[@]}"; do
  [ -f "$f" ] && [ -s "$f" ] && ! grep -qI . "$f" 2>/dev/null || continue
  while IFS= read -r text; do
    for a in "${allowed[@]}"; do text="${text//"$a"/}"; done
    if grep -qE "$DEV_PATH_RE" <<< "$text"; then
      fail "$f" "binary file contains a development machine path"
      break
    fi
  done < <(LC_ALL=C grep -aoE '[[:print:]]{4,}' "$f" || true)
done
scan "link into the private overlay" -E \
  '\]\((\./)?(\.\./)*private/|^[[:space:]]*\[[^]]+\]:[[:space:]]*<?(\./)?(\.\./)*private/' -- .
# Task files and docs record facts, not who produced them.
scan "agent, model or session name in documentation" -iE "$AGENT_RE" -- docs

hits="$(grep_hits -E "$EMAIL_RE" -- . ':!LICENSE')" || status=1
while IFS= read -r hit; do
  [ -n "$hit" ] || continue
  rest="${hit#*:}"
  emails="$(personal_emails <<< "${rest#*:}")"
  [ -z "$emails" ] || fail "${hit%%:*}" "e-mail address: $(tr '\n' ' ' <<< "$emails")" "${rest%%:*}"
done <<< "$hits"

# Names, hosts and addresses only the operator knows (AGENTS.md#local-overlay). CI cannot see
# this list; GitHub push protection custom patterns cover CI.
patterns="$(leak_patterns)"
if [ -n "$patterns" ]; then
  hits="$(grep_hits -iF -f - -- . ':!private' <<< "$patterns")" || status=1
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    rest="${hit#*:}"
    fail "${hit%%:*}" "matches private/leak-patterns.txt" "${rest%%:*}"
  done <<< "$hits"
fi
exit "$status"
