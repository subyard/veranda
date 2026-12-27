#!/usr/bin/env bash
# Fails if the default desktop build links the measurement crate.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

links_measurement() {
  local tree
  tree="$(cargo tree --manifest-path desktop/Cargo.toml --locked --edges normal,build --prefix none "$@")" || exit 1
  grep -q '^subyard-veranda-measurement ' <<< "$tree"
}

if ! (links_measurement --features measurement); then
  echo 'The feature measurement does not link the measurement crate, so this check proves nothing.' >&2
  exit 1
fi
if (links_measurement); then
  echo 'The default desktop build links the measurement crate.' >&2
  exit 1
fi
echo 'The default desktop build has no measurement crate.'
