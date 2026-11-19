#!/usr/bin/env bash
# Render fixtures with the real @excalidraw/excalidraw (headless Chromium) into tests/reference/.
# Usage: scripts/reference.sh [fixture...]    e.g. scripts/reference.sh synthetic/diagram
# With no arguments, renders every tests/fixtures/**/*.excalidraw.
set -euo pipefail
cd "$(dirname "$0")/../tools/reference"
if [ ! -d node_modules ]; then
  echo "installing tools/reference dependencies (pnpm install --frozen-lockfile)..."
  pnpm install --frozen-lockfile
fi
exec node src/reference.mjs "$@"
