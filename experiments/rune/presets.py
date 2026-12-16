"""Profile real macOS canvas zooms with each saved rendering preset, in rotating order."""
import argparse
import json
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "out/direct"
MODES = ["low_memory", "balanced", "performance"]


def cpu(pid):
    stamp = subprocess.check_output(["ps", "-p", str(pid), "-o", "time="], text=True)
    minutes, seconds = stamp.strip().split(":")
    return 60 * int(minutes) + float(seconds)


def diagram(side):
    original = ROOT / "tests/fixtures/synthetic/diagram.excalidraw"
    if side == 1:
        return original.read_bytes()
    doc = json.loads(original.read_text())
    tiles = []
    for i in range(side ** 2):
        def copy(value):
            if isinstance(value, list):
                return [copy(item) for item in value]
            if isinstance(value, dict):
                return {key: f"{i}-{item}" if item and key in ("id", "containerId", "elementId")
                        else copy(item) for key, item in value.items()}
            return value

        for element in copy(doc["elements"]):
            element["x"] += i % side * 2500
            element["y"] += i // side * 1100
            tiles.append(element)
    doc["elements"] = tiles
    return json.dumps(doc).encode()


def run(folder, mode, binary, data, args):
    steps, interval = args.steps, args.interval
    folder.mkdir()
    script = folder / "actions"
    script.write_text("pause 1.5\n" + "key Equals cmd\npause 0.35\n" * steps + "stats startup\n" +
                      f"key Equals cmd\npause {interval}\nkey Minus cmd\npause {interval}\n" * 12 +
                      "pause 0.25\nstats zoom\npause 6.5\nstats idle\npause 1\nquit\n")
    config = folder / "config.json"
    config.write_text(json.dumps({"settings": {"rendering": mode}}))
    drawing = folder / "diagram.excalidraw"
    drawing.write_bytes(data)
    env = dict(os.environ, LIGHTWEIGHT_EXCALIDRAW_CONFIG_DIR=str(folder), LWX_AUTOPILOT=str(script))
    env.pop("LWX_GPU_CANVAS", None)
    log = folder / "app.log"
    with log.open("w") as stream:
        proc = subprocess.Popen([binary, drawing], env=env, stdout=stream, stderr=stream)
        try:
            readings = []
            for phase in ("startup", "zoom", "idle"):
                deadline = time.monotonic() + 15 + max(steps * 0.35, 24 * interval)
                while f"STATS {phase} " not in log.read_text():
                    if proc.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError(log.read_text())
                    time.sleep(0.04)
                if phase == "startup":
                    start = cpu(proc.pid)
                    continue
                if phase == "zoom":
                    elapsed = cpu(proc.pid) - start
                    print("  zoom complete, waiting for idle cleanup", flush=True)
                report = subprocess.check_output(["heap", "-H", str(proc.pid)], text=True, timeout=8)
                (folder / f"{phase}.heap").write_text(report)
                readings.append(float(re.search(r"Physical footprint:\s+([\d.]+)M", report)[1]))
            assert proc.wait(timeout=8) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait()
    assert json.loads(config.read_text())["settings"]["rendering"] == mode
    trace = log.read_text()
    transitions = re.findall(r"Canvas renderer: (.*)", trace)
    if mode == "performance":
        if args.side == 1 and not steps:
            assert "GPU (direct wgpu)" in transitions, trace
        assert transitions, trace
        print("  renderer", " → ".join(transitions))
    else:
        assert not transitions, trace
    assert "GPU canvas failed" not in trace
    ms = re.search(r"STATS zoom .*render_ms\[n=24 .*?median=([\d.]+)", trace)
    assert ms, trace
    return [*readings, round(elapsed, 2), float(ms[1])]


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--side", type=int, default=1, help="side of square grid of diagram copies")
    parser.add_argument("--steps", type=int, default=0, help="zoom in this many times before sampling")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--interval", type=float, default=0.15, help="seconds between measured zooms")
    args = parser.parse_args()
    if min(args.side, args.rounds) < 1 or args.steps < 0 or args.interval <= 0:
        parser.error("expected positive side, interval and rounds, nonnegative steps")
    data = diagram(args.side)
    OUT.mkdir(exist_ok=True, parents=True)
    folder = Path(tempfile.mkdtemp(dir=OUT, prefix="presets-"))
    print(folder, flush=True)
    binary = ROOT / "target/release/lightweight-excalidraw"
    results = {mode: [] for mode in MODES}
    for i in range(args.rounds):
        offset = i % len(MODES)
        for mode in MODES[offset:] + MODES[:offset]:
            print(f"Round {i + 1}/{args.rounds} {mode}", flush=True)
            row = run(folder / f"{i}-{mode}", mode, binary, data, args)
            results[mode].append(row)
            print(row, flush=True)
    print("Mode, active MB, idle MB, process CPU seconds, worker median ms")
    for mode, rows in results.items():
        print(mode, *map(median, zip(*rows)))
