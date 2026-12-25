"""Resource benchmark for eyeline. Measures from outside the process with ps.

    python3 bench/bench.py --bin target/release/eyeline [--secs 30] [--soak-min 0]

Writes a JSON result next to a Markdown table on stdout. Each scenario samples
the engine's RSS and CPU time once a second; CPU% is percent of one core.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import statistics
import subprocess
import sys
import threading
import time
import urllib.request

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "clients", "python"))
from eyeline import Eyeline  # noqa: E402

PORT = 7979


def ps_sample(pid: int) -> tuple[float, float]:
    """(rss_mb, cpu_seconds) of pid."""
    out = subprocess.check_output(["ps", "-o", "rss=,time=", "-p", str(pid)], text=True).split()
    rss_kb, t = int(out[0]), out[1]
    secs = 0.0
    for part in t.replace("-", ":").split(":"):
        secs = secs * 60 + float(part)
    return rss_kb / 1024, secs


class Sampler(threading.Thread):
    def __init__(self, pid: int):
        super().__init__(daemon=True)
        self.pid, self.rows, self.stop = pid, [], threading.Event()

    def run(self):
        while not self.stop.is_set():
            self.rows.append((time.monotonic(), *ps_sample(self.pid)))
            self.stop.wait(1.0)

    def summary(self) -> dict:
        rows = self.rows
        rss = [r[1] for r in rows]
        cpu = 100 * (rows[-1][2] - rows[0][2]) / (rows[-1][0] - rows[0][0]) if len(rows) > 1 else 0.0
        slope = 0.0
        if len(rows) > 10:  # RSS trend over the run, MB per minute, least squares
            ts = [r[0] - rows[0][0] for r in rows]
            mt, mr = statistics.fmean(ts), statistics.fmean(rss)
            den = sum((t - mt) ** 2 for t in ts)
            slope = 60 * sum((t - mt) * (r - mr) for t, r in zip(ts, rss)) / den if den else 0.0
        return {"rss_mb_median": round(statistics.median(rss), 1), "rss_mb_max": round(max(rss), 1),
                "cpu_pct": round(cpu, 2), "rss_slope_mb_per_min": round(slope, 2), "samples": len(rows)}


def scenario(name: str, pid: int, secs: float, body=None) -> dict:
    s = Sampler(pid)
    s.start()
    extra = {}
    t_end = time.monotonic() + secs
    if body:
        extra = body(t_end) or {}
    else:
        time.sleep(secs)
    s.stop.set()
    s.join()
    return {"scenario": name, **s.summary(), **extra}


def http_poll(eye: Eyeline, preset: str, fps: float, min_change: float):
    def body(t_end):
        n, nbytes, last, lat = 0, 0, None, []
        while time.monotonic() < t_end:
            t0 = time.monotonic()
            f = eye.frame(after=last, wait_ms=1000, preset=preset, min_change=min_change)
            if f:
                lat.append(1000 * (time.monotonic() - t0))
                n, nbytes, last = n + 1, nbytes + len(f.jpeg), f.seq
            time.sleep(max(0.0, 1 / fps - (time.monotonic() - t0)))
        return {"frames": n, "jpeg_kb_avg": round(nbytes / n / 1024, 1) if n else 0}
    return body


def ws_stream(eye: Eyeline, **cfg):
    def body(t_end):
        st = eye.stream(**cfg)
        st.sock.settimeout(1.0)
        n, nbytes = 0, 0
        while time.monotonic() < t_end:
            try:
                f = st.next()
            except (TimeoutError, OSError):
                continue
            n, nbytes = n + 1, nbytes + len(f.jpeg)
        st.close()
        return {"frames": n, "jpeg_kb_avg": round(nbytes / n / 1024, 1) if n else 0}
    return body


def encode_latency(eye: Eyeline, runs: int = 15) -> dict:
    """Time to get an immediate frame at a size not in the cache (forces a fresh encode)."""
    lat = []
    for i in range(runs):
        t0 = time.monotonic()
        eye.frame(max_w=1000 + i, q=70)
        lat.append(1000 * (time.monotonic() - t0))
    lat.sort()
    return {"scenario": "encode_latency", "p50_ms": round(lat[len(lat) // 2], 1),
            "max_ms": round(lat[-1], 1), "runs": runs}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default="target/release/eyeline")
    ap.add_argument("--secs", type=float, default=30)
    ap.add_argument("--soak-min", type=float, default=0)
    ap.add_argument("--out", default="bench/results.json")
    a = ap.parse_args()

    proc = subprocess.Popen([a.bin, "--port", str(PORT)], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    eye = Eyeline(f"http://127.0.0.1:{PORT}")
    for _ in range(50):
        try:
            eye.health()
            break
        except Exception:
            time.sleep(0.1)
    try:
        res = [scenario("idle_no_client", proc.pid, a.secs)]
        eye.frame(wait_ms=3000)  # warm: first frame
        res.append(encode_latency(eye))
        res.append(scenario("http_claude_1fps_on_change", proc.pid, a.secs, http_poll(eye, "claude", 1, 0.002)))
        res.append(scenario("ws_local_2fps", proc.pid, a.secs, ws_stream(eye, preset="local", fps=2, min_change=0.0)))
        res.append(scenario("ws_stress_10fps_native", proc.pid, a.secs,
                            ws_stream(eye, max_w=1920, max_h=1200, q=80, fps=10, min_change=0.0)))
        time.sleep(4)  # let the last Demand expire
        res.append(scenario("idle_after_clients", proc.pid, a.secs))
        if a.soak_min:
            res.append(scenario("soak_ws_2fps", proc.pid, a.soak_min * 60,
                                ws_stream(eye, preset="local", fps=2, min_change=0.0)))
        stats = eye.stats()
    finally:
        proc.terminate()
        proc.wait(5)

    meta = {"machine": f"{platform.system()} {platform.release()} {platform.machine()}",
            "cpus": os.cpu_count(), "load_avg_end": os.getloadavg(), "binary_mb": round(os.path.getsize(a.bin) / 1048576, 2),
            "engine_stats_end": stats, "secs_per_scenario": a.secs}
    with open(a.out, "w") as fh:
        json.dump({"meta": meta, "results": res}, fh, indent=2)

    print(f"{meta['machine']}, {meta['cpus']} cores, load {meta['load_avg_end'][0]:.2f}, binary {meta['binary_mb']} MB\n")
    print("| scenario | RSS median MB | RSS max MB | CPU % of a core | frames | JPEG KB | RSS slope MB/min |")
    print("|---|---|---|---|---|---|---|")
    for r in res:
        if r["scenario"] == "encode_latency":
            continue
        print(f"| {r['scenario']} | {r['rss_mb_median']} | {r['rss_mb_max']} | {r['cpu_pct']} | "
              f"{r.get('frames', '')} | {r.get('jpeg_kb_avg', '')} | {r['rss_slope_mb_per_min']} |")
    lat = next(r for r in res if r["scenario"] == "encode_latency")
    print(f"\nFresh-encode latency: p50 {lat['p50_ms']} ms, max {lat['max_ms']} ms over {lat['runs']} requests")


if __name__ == "__main__":
    main()
