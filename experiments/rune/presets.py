"""Profile real macOS canvas zooms with each saved rendering preset, in rotating order."""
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


def run(folder, mode, binary):
    folder.mkdir()
    script = folder / "actions"
    script.write_text("pause 1.5\nstats startup\n" +
                      "key Equals cmd\npause 0.15\nkey Minus cmd\npause 0.15\n" * 12 +
                      "pause 0.25\nstats zoom\npause 6.5\nstats idle\npause 1\nquit\n")
    config = folder / "config.json"
    config.write_text(json.dumps({"settings": {"rendering": mode}}))
    drawing = folder / "diagram.excalidraw"
    drawing.write_bytes((ROOT / "tests/fixtures/synthetic/diagram.excalidraw").read_bytes())
    env = dict(os.environ, LIGHTWEIGHT_EXCALIDRAW_CONFIG_DIR=str(folder), LWX_AUTOPILOT=str(script))
    env.pop("LWX_GPU_CANVAS", None)
    log = folder / "app.log"
    with log.open("w") as stream:
        proc = subprocess.Popen([binary, drawing], env=env, stdout=stream, stderr=stream)
        try:
            readings = []
            for phase in ("startup", "zoom", "idle"):
                deadline = time.monotonic() + 15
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
    assert ("GPU (direct wgpu)" in trace) == (mode == "performance")
    assert "GPU canvas failed" not in trace
    ms = re.search(r"STATS zoom .*render_ms\[n=24 .*?median=([\d.]+)", trace)
    assert ms, trace
    return [*readings, round(elapsed, 2), float(ms[1])]


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True, parents=True)
    folder = Path(tempfile.mkdtemp(dir=OUT, prefix="presets-"))
    print(folder, flush=True)
    binary = ROOT / "target/release/lightweight-excalidraw"
    results = {mode: [] for mode in MODES}
    for i in range(3):
        for mode in MODES[i:] + MODES[:i]:
            print(f"Round {i + 1}/3 {mode}", flush=True)
            row = run(folder / f"{i}-{mode}", mode, binary)
            results[mode].append(row)
            print(row, flush=True)
    print("Mode, active MB, idle MB, process CPU seconds, worker median ms")
    for mode, rows in results.items():
        print(mode, *map(median, zip(*rows)))
