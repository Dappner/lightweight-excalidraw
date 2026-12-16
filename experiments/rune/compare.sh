#!/usr/bin/env bash
# Run both optimized binaries sequentially on the same idle machine.
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo test --workspace --release --locked --no-run
cargo build --workspace --release --locked --manifest-path experiments/rune/Cargo.toml
target=$(cargo metadata --manifest-path experiments/rune/Cargo.toml --format-version 1 --no-deps |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
mkdir -p out/rune out/direct
native_canvas() {
    LWX_CAPTURE="$PWD/out/direct" LWX_GPU_CANVAS="$1" cargo test --workspace --release --locked canvas_benchmark -- --ignored --nocapture
}
rune_canvas() {
    "$target/release/lwx-rune" "$1"
}
for round in 1 2 3; do
    echo "Round $round / 3"
    case "$round" in
        1) order=(1 retained direct --bench --bench-cpu) ;;
        2) order=(--bench-cpu --bench direct 1 retained) ;;
        3) order=(retained --bench-cpu 1 --bench direct) ;;
    esac
    for mode in "${order[@]}"; do
        echo "Running $mode"
        if [[ $mode == --bench* ]]; then
            rune_canvas "$mode"
        else
            native_canvas "$mode"
        fi
    done | tee "out/rune/round-$round.log"
done
python3 - <<'PY'
import re
from collections import defaultdict
from statistics import median
from pathlib import Path
samples = defaultdict(list)
for i in range(1, 4):
    log = Path(f'out/rune/round-{i}.log').read_text()
    rows = re.findall(r'^(\w+) (\dx) (CPU|GPU|Retained|Direct|RuneCPU|RuneGPU) median=([\d.]+) p95=([\d.]+) ms$', log, re.M)
    assert len(rows) == 64, f'Incomplete round {i}'
    for drawing, scale, backend, p50, p95 in rows:
        samples[drawing,scale,backend].append((float(p50),float(p95)))
print("drawing scale backend median_ms p95_ms")
for key, data in sorted(samples.items()):
    assert len(data) == (9 if key[-1] == "CPU" else 3)
    print(*key, *(median(column) for column in zip(*data)))
PY
