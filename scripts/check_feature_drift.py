#!/usr/bin/env python3
"""Feature-world drift gate.

Cargo (resolver 2) unifies features over the SELECTED packages only, so
`cargo test -p X` and `cargo test --workspace` can compile the same crate
with different feature sets. Every such difference is a second full
compiled world in the shared target (openapp-widget + everything
downstream + all test binaries rebuilt on every switch between the two
command shapes). The fix is to make each crate's [dev-dependencies]
request the workspace feature set of every crate in its closure; this
gate FAILS when any `-p X` resolution drifts from `--workspace` again
(typically after a new example enables a feature nobody's dev-deps ask
for). Fix by extending the affected dev-dependency `features = [...]`.

Usage: python3 scripts/check_feature_drift.py [--target <triple>]   # exit 1 on drift

Windows-port Wave 0 (dev-04): portable entry point of the former bash gate
(`scripts/check_feature_drift.sh` is now a shim). `--target` lets the macOS
box check the Windows resolution, where the macOS-only dependency tables
vanish on both sides of the comparison.
"""
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION_RE = re.compile(r" v[0-9][^|]*\|")
STAR_RE = re.compile(r" \(\*\)\s*$")


def normalise_tree_lines(text: str) -> list[str]:
    """`openapp-x v0.1.0 (path)|a,b (*)` -> `openapp-x|a,b`; only openapp* rows; sorted unique."""
    rows = set()
    for line in text.splitlines():
        if not line.startswith("openapp"):
            continue
        line = VERSION_RE.sub("|", line, count=1)
        line = STAR_RE.sub("", line)
        rows.add(line)
    return sorted(rows)


def tree(args: list[str], target: str | None) -> list[str]:
    cmd = ["cargo", "tree"] + args + ["-e", "normal,dev", "--prefix", "none", "-f", "{p}|{f}"]
    if target:
        cmd += ["--target", target]
    # No colour: with CARGO_TERM_COLOR=always (CI sets it) cargo wraps the ` (*)`
    # repeat marker in escape codes, and the marker is then not recognised.
    env = dict(os.environ, CARGO_TERM_COLOR="never")
    run = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT, check=True, env=env)
    return normalise_tree_lines(run.stdout)


def members() -> list[str]:
    meta = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        capture_output=True, text=True, cwd=ROOT, check=True,
    ).stdout
    packages = json.loads(meta)["packages"]
    clock = next(p for p in packages if p["name"] == "openapp-clock")
    normal = {d["name"] for d in clock["dependencies"] if d["kind"] is None}
    if normal != {"web-time"}:
        raise ValueError(f"openapp-clock must be a leaf with only web-time, found {normal}")
    return [p["name"] for p in packages if p["name"].startswith("openapp")]


def drift(ws_rows: list[str], pkg_rows: list[str]) -> list[tuple[str, str, str]]:
    """(pkg, feats_under_-p, feats_under_--workspace) for every mismatch."""
    ws: dict[str, str] = {}
    for row in ws_rows:
        pkg, _, feats = row.partition("|")
        ws.setdefault(pkg, feats)  # first match wins (awk `exit` in the bash gate)
    out = []
    for row in pkg_rows:
        pkg, _, feats = row.partition("|")
        if not pkg:
            continue
        wsf = ws.get(pkg, "")
        if feats != wsf:
            out.append((pkg, feats, wsf))
    return out


def main(argv: list[str]) -> int:
    target = None
    if len(argv) >= 2 and argv[0] == "--target":
        target = argv[1]
    os.chdir(ROOT)
    mem = members()
    ws = tree(["--workspace"], target)
    rc = 0
    for x in mem:
        for pkg, feats, wsf in drift(ws, tree(["-p", x], target)):
            print(f"DRIFT: cargo -p {x} resolves {pkg} with [{feats}], --workspace resolves [{wsf}]")
            rc = 1
    if rc == 0:
        print(f"feature-world drift gate: OK ({len(mem)} crates match --workspace resolution)")
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
