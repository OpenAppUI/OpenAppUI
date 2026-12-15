#!/usr/bin/env python3
"""scripts/bench_report.py — per-test timing report from nextest JSON output.

Phase 4.1 follow-on (the "procure a benchmark that measures how long each
test takes" deliverable). `scripts/bench_tests.sh` runs the suite with
nextest's experimental machine-readable stream
(`--message-format libtest-json-plus`, gated by
`NEXTEST_EXPERIMENTAL_LIBTEST_JSON=1`) and saves it as JSONL. Each test
emits a line like:

    {"type":"test","event":"ok","name":"crate::binary$mod::test","exec_time":1.23}

This script parses those lines and emits a report sorted by per-test
wallclock so the long-pole tests are obvious.

Usage:
    scripts/bench_report.py [JSONL] [--top N] [--json] [--wall SECONDS]

  JSONL       path to the captured nextest JSON stream. Defaults to
              $CARGO_TARGET_DIR/bench-timing.jsonl, falling back to the
              target directory cargo reports (`cargo metadata`), which
              honours .cargo/config.toml.
  --top N     show the N slowest tests (default 30).
  --json      emit machine-readable JSON instead of the text table.
  --wall S    record the externally-measured total wallclock (e.g. from
              /usr/bin/time) so the report can show test-exec vs. wall gap.

The per-test `exec_time` is execution wallclock as nextest saw it. Summed
across the suite it is the *serial* test time; actual wallclock is lower
because nextest runs tests in parallel. Both are reported: the sum is the
total work, the wall is the loop cost, and the ratio is how well the
suite parallelizes.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys


REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def resolve_target_dir() -> str:
    """The target dir cargo really uses: $CARGO_TARGET_DIR, else `cargo metadata`'s
    `target_directory` (honours .cargo/config.toml), else <repo>/target.

    Linux-port lbuild-04: this used to fall back to the literal macOS path, which
    is wrong on every other machine; on the owner's Mac the result is unchanged.
    """
    env = os.environ.get("CARGO_TARGET_DIR")
    if env:
        return env
    try:
        out = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            cwd=REPO_ROOT, capture_output=True, text=True, check=True,
        ).stdout
        return json.loads(out)["target_directory"]
    except (OSError, subprocess.CalledProcessError, ValueError, KeyError):
        return os.path.join(REPO_ROOT, "target")


def default_jsonl_path() -> str:
    target = resolve_target_dir()
    return os.path.join(target, "bench-timing.jsonl")


def split_name(name: str):
    """`crate::binary$mod::path::test` -> (binary, testpath)."""
    if "$" in name:
        left, right = name.split("$", 1)
        return left, right
    return "?", name


def parse(path: str):
    tests = []
    with open(path) as f:
        for line in f:
            line = line.strip()
            if not line or not line.startswith("{"):
                continue
            try:
                ev = json.loads(line)
            except json.JSONDecodeError:
                continue
            if ev.get("type") != "test":
                continue
            event = ev.get("event")
            if event not in ("ok", "failed", "ignored"):
                continue  # skip "started" (no timing)
            binary, testpath = split_name(ev.get("name", "?"))
            tests.append(
                {
                    "binary": binary,
                    "name": testpath,
                    "full": ev.get("name", "?"),
                    "time": float(ev.get("exec_time", 0) or 0),
                    "status": {"ok": "pass", "failed": "FAIL", "ignored": "skip"}[event],
                }
            )
    return tests


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("jsonl", nargs="?", default=None)
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--wall", type=float, default=None)
    args = ap.parse_args()

    path = args.jsonl or default_jsonl_path()
    if not os.path.exists(path):
        print(f"[bench_report] no JSON stream at {path}", file=sys.stderr)
        print("[bench_report] run scripts/bench_tests.sh first.", file=sys.stderr)
        return 2

    tests = parse(path)
    if not tests:
        print(f"[bench_report] no test events parsed from {path}", file=sys.stderr)
        return 2

    tests.sort(key=lambda d: d["time"], reverse=True)
    total_serial = sum(d["time"] for d in tests)
    n = len(tests)
    failed = [d for d in tests if d["status"] == "FAIL"]
    skipped = [d for d in tests if d["status"] == "skip"]

    if args.json:
        out = {
            "source": path,
            "n_tests": n,
            "n_failed": len(failed),
            "n_skipped": len(skipped),
            "total_serial_secs": round(total_serial, 3),
            "wall_secs": args.wall,
            "slowest": [
                {"name": d["full"], "time": round(d["time"], 3), "status": d["status"]}
                for d in tests[: args.top]
            ],
        }
        print(json.dumps(out, indent=2))
        return 0

    print(f"\n  per-test timing  ·  {path}")
    print("  " + "─" * 72)
    print(f"  tests:            {n}")
    print(f"  failed:           {len(failed)}")
    print(f"  skipped:          {len(skipped)}")
    print(f"  serial test-time: {total_serial:8.1f}s  (sum of all per-test exec_time)")
    if args.wall is not None:
        speedup = total_serial / args.wall if args.wall else 0
        print(f"  measured wall:    {args.wall:8.1f}s  (external /usr/bin/time)")
        print(f"  parallel speedup: {speedup:8.1f}x  (serial / wall)")
    print("  " + "─" * 72)

    print(f"\n  {args.top} slowest tests")
    print(f"  {'#':>3}  {'secs':>8}  {'cum%':>6}  {'st':>4}  test")
    cum = 0.0
    for i, d in enumerate(tests[: args.top], 1):
        cum += d["time"]
        pct = 100 * cum / total_serial if total_serial else 0
        st = {"pass": "ok", "FAIL": "FAIL", "skip": "skip"}[d["status"]]
        print(f"  {i:>3}  {d['time']:8.2f}  {pct:5.1f}%  {st:>4}  {d['full']}")

    head = sum(d["time"] for d in tests[: args.top])
    tail = total_serial - head
    print("  " + "─" * 72)
    print(
        f"  top {args.top} = {head:.1f}s ({100*head/total_serial:.0f}%)  ·  "
        f"remaining {max(0, n-args.top)} tests = {tail:.1f}s ({100*tail/total_serial:.0f}%)"
    )
    if failed:
        print(f"\n  {len(failed)} FAILED (timing still counted):")
        for d in sorted(failed, key=lambda d: d["time"], reverse=True)[:20]:
            print(f"    {d['time']:8.2f}s  {d['full']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
