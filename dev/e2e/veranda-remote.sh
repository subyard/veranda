#!/usr/bin/env bash
# GUI-free SSH transport and typed trust against a locked release, in private local state.
# Usage: veranda-remote.sh ENGINE_VERSION
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
[ "$#" = 1 ] || { echo 'usage: veranda-remote.sh ENGINE_VERSION' >&2; exit 2; }
exec python3 "$root/dev/e2e/veranda-remote.py" "$1"
