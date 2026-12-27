#!/usr/bin/env bash
# Fails if the default desktop build links the measurement crate, or if that is not known.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

tree() {
  cargo tree --manifest-path desktop/Cargo.toml --locked --edges normal,build --prefix none "$@"
}
links_measurement() {
  grep -q '^subyard-veranda-measurement ' <<< "$1"
}

# A failed query ends the script here, outside of any condition.
measured="$(tree --features measurement)"
shipped="$(tree)"

if ! links_measurement "$measured"; then
  echo 'The feature measurement does not link the measurement crate, so this check proves nothing.' >&2
  exit 1
fi
if links_measurement "$shipped"; then
  echo 'The default desktop build links the measurement crate.' >&2
  exit 1
fi
echo 'The default desktop build has no measurement crate.'
