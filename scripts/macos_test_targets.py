#!/usr/bin/env python3
"""scripts/macos_test_targets.py — the test targets that need a macOS host.

Linux-first CI runs the WHOLE suite on Linux (1x minutes). Test code outweighs
library code ~3:1, so what the macOS job (10x minutes) compiles is decided by
which test TARGETS it builds — nextest's `-E` only filters what RUNS, cargo
still compiles every test binary of a selected package. This script names the
targets, per package, that must run on macOS:

  1. AUTOMATIC — any test target whose source tree mentions
     `target_os = "macos"` (a macOS-gated module or arm), and the lib unit tests
     of any package whose `src/` does. A new macOS-gated test is picked up with
     no list to maintain.
  2. LINUX-RED — every target holding an entry of
     `scripts/known_red_tests.txt [linux]`: a test that is red on Linux (host font
     metrics, CoreText goldens, the Cmd accelerator, ...) is verified only on the
     Mac until its linux-port card lands and deletes the entry, which shrinks
     this selection with no second list to maintain.

Usage:
    scripts/macos_test_targets.py --list            # what would run, per package
    scripts/macos_test_targets.py --run [ARGS...]   # cargo nextest run per package
                                                    # (ARGS pass through, e.g. --no-fail-fast)

`--run` exits non-zero if any package's run fails (all packages still run).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
from known_red import REGISTRY, registry as red_registry
LINUX_REDS = REGISTRY
MACOS_CFG = re.compile(r'target_os\s*=\s*"macos"')


def mentions_macos(path: Path) -> bool:
    files = [path] if path.is_file() else sorted(path.rglob("*.rs"))
    for f in files:
        try:
            if MACOS_CFG.search(f.read_text(encoding="utf-8", errors="replace")):
                return True
        except OSError:
            continue
    return False


def workspace_packages() -> list[dict]:
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=REPO_ROOT, capture_output=True, text=True, check=True,
    ).stdout
    return json.loads(out)["packages"]


def load_linux_reds() -> dict[str, set[str]]:
    """package -> test targets ("" = the lib unit tests) with a Linux-registry entry.

    Entries are nextest binary ids: `<package>::<target>`, or a bare `<package>`
    for its lib unit tests (same format as scripts/known_red_gate.py reads)."""
    reds: dict[str, set[str]] = {}
    # Was: a third allowed-red text parser and a separate Linux file.
    for entry in red_registry(LINUX_REDS, ("linux",)):
        binary_id = entry.split()[0]
        pkg, _, target = binary_id.partition("::")
        reds.setdefault(pkg, set()).add(target)
    return reds


def default_filtered_binaries() -> set[str]:
    """Test binaries the nextest default filter leaves out whole (`not binary(NAME)`).

    A plain `cargo nextest run` of such a target runs nothing and exits with
    "no tests to run"; they run only where a step names them."""
    text = (REPO_ROOT / ".config" / "nextest.toml").read_text(encoding="utf-8")
    line = next((l for l in text.splitlines() if l.startswith("default-filter")), "")
    return set(re.findall(r"not binary\((\w+)\)", line))


def enabled_features() -> dict[str, set[str]]:
    """package -> the features its test build has on (the workspace resolution, which
    a `-p` build matches: scripts/check_feature_drift.py)."""
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1"],
        cwd=REPO_ROOT, capture_output=True, text=True, check=True,
    ).stdout
    meta = json.loads(out)
    names = {p["id"]: p["name"] for p in meta["packages"]}
    members = set(meta["workspace_members"])
    return {names[n["id"]]: set(n["features"]) for n in meta["resolve"]["nodes"] if n["id"] in members}


def selection() -> dict[str, dict]:
    """package -> {"lib": bool, "tests": sorted target names}"""
    reds = load_linux_reds()
    filtered = default_filtered_binaries()
    enabled = enabled_features()
    known: dict[str, set[str]] = {}
    sel: dict[str, dict] = {}
    for pkg in workspace_packages():
        name = pkg["name"]
        manifest_dir = Path(pkg["manifest_path"]).parent
        lib = False
        tests: set[str] = set()
        for t in pkg["targets"]:
            kinds = set(t["kind"])
            src = Path(t["src_path"])
            if "test" in kinds:
                known.setdefault(name, set()).add(t["name"])
                # A consolidated target is a directory (tests/<name>/main.rs);
                # scan the whole directory, not just main.rs.
                root = src.parent if src.name == "main.rs" and src.parent.name == t["name"] else src
                # A target whose required features a plain run does not turn on does not
                # build (cargo refuses the whole command, so none of the package's targets
                # would run); its feature leg builds it. One the default filter leaves out
                # runs nothing.
                missing = set(t.get("required-features") or ()) - enabled.get(name, set())
                if missing or t["name"] in filtered:
                    continue
                if mentions_macos(root):
                    tests.add(t["name"])
            elif kinds & {"lib", "proc-macro"}:
                known.setdefault(name, set()).add("")
                if mentions_macos(manifest_dir / "src"):
                    lib = True
        for target in reds.get(name, set()):
            if target == "":
                lib = True
            else:
                tests.add(target)
        if lib or tests:
            sel[name] = {"lib": lib, "tests": sorted(tests)}
    # A registry entry naming no real target is a stale list, not a no-op.
    stale = [f"{p}::{t}" if t else p for p, ts in reds.items() for t in ts if t not in known.get(p, set())]
    if stale:
        sys.exit(f"macos_test_targets: {LINUX_REDS.name} names no such test target: {sorted(stale)}")
    return sel


def run_command(pkg: str, s: dict) -> list[str]:
    """The `cargo nextest run` argv for one package's selection (also read by
    scripts/feature_test_coverage.py, which audits what CI legs compile)."""
    cmd = ["cargo", "nextest", "run", "-p", pkg]
    if s["lib"]:
        cmd.append("--lib")
    for t in s["tests"]:
        cmd += ["--test", t]
    return cmd


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument("--list", action="store_true")
    mode.add_argument("--run", action="store_true")
    args, passthrough = ap.parse_known_args()

    sel = selection()
    if args.list:
        total = 0
        for pkg, s in sorted(sel.items()):
            parts = (["--lib"] if s["lib"] else []) + s["tests"]
            total += len(parts)
            print(f"{pkg}: {' '.join(parts)}")
        print(f"# {total} test binaries across {len(sel)} packages", file=sys.stderr)
        return

    rc = 0
    for pkg, s in sorted(sel.items()):
        cmd = run_command(pkg, s) + passthrough
        print("macos_test_targets: $ " + " ".join(cmd), file=sys.stderr, flush=True)
        r = subprocess.run(cmd, cwd=REPO_ROOT, env=os.environ)
        if r.returncode != 0:
            rc = 1
    sys.exit(rc)


if __name__ == "__main__":
    main()
