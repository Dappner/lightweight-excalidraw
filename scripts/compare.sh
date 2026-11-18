#!/usr/bin/env bash
# Compare exrender output with the Excalidraw reference renders in tests/reference/.
# Usage: scripts/compare.sh [--skip-render] [--strict] [fixture...]
# Writes out/compare/<name>.{ours,side,diff}.png and appends scores to out/compare/scores.txt.
# Run scripts/reference.sh first if tests/reference/ is missing or the fixtures changed.
set -euo pipefail
cd "$(dirname "$0")/../tools/reference"
if [ ! -d node_modules ]; then
  echo "installing tools/reference dependencies (pnpm install --frozen-lockfile)..."
  pnpm install --frozen-lockfile
fi
exec node src/compare.mjs "$@"
