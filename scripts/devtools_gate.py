#!/usr/bin/env python3
"""Run the entire DevTools feature world and adjudicate exact documented reds.

JSONL is nextest's libtest-json-plus format, already used by bench_tests.sh.
Only exit 100 (test failures) may be excused. No filtering, retries, or ignored
annotations are added. Missing/malformed/truncated reports always fail closed.

The world's clippy (`--workspace --all-targets` under the same features,
`-D warnings`) is part of the verdict (card w5-68 (g)): any non-zero exit fails
the gate; no lint is ever registered.

So is the release symbol gate (`scripts/release_symbol_gate.py`: a release
build without devtools ships no DevTools code). It was a test that spawned
`cargo build --release`; a cargo build is a gate step, not a test (card w5-68).
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import command_path

HERE = Path(__file__).resolve().parent


# Was: this frontend owned a separate JSON registry and JSONL parser.
from known_red import REGISTRY, registry as shared_registry, read_jsonl, judge

def registry(path):
    return shared_registry(path, ("devtools",))

def read_report(path, roster=None):
    return read_jsonl(path, roster).results


CLIPPY = ["cargo", "clippy", "--workspace", "--all-targets",
          "--features", "devtools,widget-body", "--", "-D", "warnings"]


RELEASE_SYMBOL_GATE = [sys.executable, str(HERE / "release_symbol_gate.py")]


def release_symbol_verdict(exit_code):
    if exit_code != 0:
        raise ValueError(f"release symbol gate exited {exit_code}: DevTools code in a release "
                         "build without devtools (or a broken matcher) is never registered")
    print("[devtools gate] release symbol gate PASS")


def clippy_verdict(exit_code):
    if exit_code != 0:
        raise ValueError(f"devtools-world clippy exited {exit_code}: `-D warnings` is part of "
                         "the gate and is never registered")
    print("[devtools gate] clippy PASS (-D warnings)")


def adjudicate(report, exit_code, allowed, roster=None):
    # Was: a second known-red verdict implementation.
    parsed = read_jsonl(report, roster)
    now_green = judge(parsed, exit_code, allowed, require_all=True)
    for key in sorted(parsed.failed):
        print(f'[devtools gate] KNOWN RED {key}: {allowed[key]["reason"]}')
    for key in now_green:
        print(f"[devtools gate] NOW GREEN: remove reviewed registry entry: {key}")
    print(f"[devtools gate] PASS: {parsed.total} tests reported, {len(parsed.failed)} documented reds")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--registry", type=Path, default=REGISTRY)
    parser.add_argument("--report", type=Path, help="adjudicate an existing complete JSONL report")
    parser.add_argument("--roster", type=Path, help="frozen pre-run nextest identity/ignored listing")
    parser.add_argument("--exit-code", type=int, help="original nextest process exit status")
    parser.add_argument("--clippy-exit-code", type=int,
                        help="exit status of the world's clippy run (with --report)")
    parser.add_argument("--release-symbol-exit-code", type=int,
                        help="exit status of scripts/release_symbol_gate.py (with --report)")
    args = parser.parse_args()
    supplied = [x is not None for x in (args.report, args.exit_code, args.clippy_exit_code,
                                        args.release_symbol_exit_code)]
    if any(supplied) and not all(supplied):
        parser.error("--report, --exit-code, --clippy-exit-code and --release-symbol-exit-code "
                     "must be supplied together")
    if args.roster and args.report is None:
        parser.error("--roster requires an existing --report")
    try:
        allowed = registry(args.registry)
        report, code = args.report, args.exit_code
        clippy, release = args.clippy_exit_code, args.release_symbol_exit_code
        if report is None:
            # Unique files prevent stale or concurrent reports being mistaken for this run.
            fd, name = tempfile.mkstemp(prefix="openapp-devtools-", suffix=".jsonl")
            report = Path(name)
            print(f"[devtools gate] report: {report}", flush=True)
            env = dict(os.environ, NEXTEST_EXPERIMENTAL_LIBTEST_JSON="1")
            with os.fdopen(fd, "w") as output:
                code = subprocess.run(
                    command_path.resolve(["cargo", "nextest", "run", "-p", "openapp-devtools",
                     "--features", "devtools,widget-body", "--no-fail-fast", "--retries", "0",
                     # The native lifecycle probes need a GUI session: they run
                     # in scripts/staff_test.sh's OPENAPP_NATIVE_E2E leg, never
                     # here (card w5-68). A LITERAL list: the feature-coverage
                     # audit reads this argv from the AST (string constants only).
                     "--ignore-default-filter", "-E", "not binary(native_lifecycle)",
                     "--message-format", "libtest-json-plus"]),
                    cwd=HERE.parent, env=env, stdout=output, check=False,
                ).returncode
            clippy = subprocess.run(command_path.resolve(CLIPPY), cwd=HERE.parent, check=False).returncode
            release = subprocess.run(RELEASE_SYMBOL_GATE, cwd=HERE.parent, check=False).returncode
        problems = []
        for verdict in (lambda: adjudicate(report, code, allowed, args.roster), lambda: clippy_verdict(clippy),
                        lambda: release_symbol_verdict(release)):
            try:
                verdict()
            except ValueError as error:
                problems.append(str(error))
        if problems:
            raise ValueError("\n".join(problems))
        return 0
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        print(f"[devtools gate] FAIL: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
