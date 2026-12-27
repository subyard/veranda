#!/usr/bin/env bash
# Known vulnerabilities in the locked Rust dependencies (OSV-Scanner). Needs the network.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
scanner="$(bash dev/pinned-tool.sh osv-scanner)"
"$scanner" scan source --lockfile client/Cargo.lock --lockfile desktop/Cargo.lock --lockfile measurement/Cargo.lock
