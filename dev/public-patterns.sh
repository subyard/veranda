# Patterns shared by dev/check-repo.sh and dev/check-commits.sh (sourced, not run).
# shellcheck shell=bash disable=SC2034
# The groups keep these lines from matching themselves.
DEV_PATH_RE='/srv/(workspaces)/|/(home)/[a-z_][a-z0-9_.-]*([/`'"'"'")[:space:]]|$)|/(Users)/[A-Za-z][A-Za-z0-9_.-]*([/`'"'"'")[:space:]]|$)|[Cc]:\\(Users)\\|/tmp/(claude)-'
AGENT_RE='\b(claude|codex|fable|opus|sonnet|haiku|chatgpt|gpt-[0-9]|gemini|copilot|anthropic|openai)\b|\bsrc-[0-9a-f]{2}\b'
EMAIL_RE='[A-Za-z0-9._%+-]+@[A-Za-z][A-Za-z0-9-]*(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}'
# Addresses that are not personal: GitHub noreply, SSH clone URLs, the address Dependabot signs off
# with, reserved example domains.
EMAIL_OK_RE='@users\.noreply\.github\.com$|^noreply@github\.com$|^git@github\.com$|^support@github\.com$|@example\.(com|org|net)$|\.(example|invalid|test|localhost)$'

# Personal addresses in the text on stdin, one per line.
personal_emails() {
  { grep -oE "$EMAIL_RE" || true; } | { grep -vE "$EMAIL_OK_RE" || true; }
}

# Fixed strings from the gitignored overlay, one per line; none when it is absent.
leak_patterns() {
  [ -f "$ROOT/private/leak-patterns.txt" ] || return 0
  grep -v -e '^#' -e '^[[:space:]]*$' "$ROOT/private/leak-patterns.txt" || true
}
