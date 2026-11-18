#!/usr/bin/env bash
# Edit every fixture with crates/edit, save it, and open the result with the real
# @excalidraw/excalidraw (`restore` + `exportToSvg`) to see what it drops or repairs.
# Usage: scripts/edit-check.sh
set -euo pipefail
cd "$(dirname "$0")/.."
echo "editing and saving fixtures into out/edit-check/ ..."
cargo run --release --example save_samples
cd tools/reference
if [ ! -d node_modules ]; then
  echo "installing tools/reference dependencies (pnpm install --frozen-lockfile)..."
  pnpm install --frozen-lockfile
fi
exec node src/restore-check.mjs "$@"
