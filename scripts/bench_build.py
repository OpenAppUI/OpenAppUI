#!/usr/bin/env python3
"""Measure a fixed multi-crate edit across the entire Cargo workspace.

Run after activating the host's Cargo environment. Sources are restored even
when Cargo fails. Do not edit the selected sources concurrently with this tool.
"""
import argparse
import atexit
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parent.parent
PRESET = (
    "crates/openapp-geo/src/affine.rs",
    "crates/openapp-signals/src/signal.rs",
    "crates/openapp-text/src/doc_layout.rs",
    "crates/openapp-widget/src/arena.rs",
    "crates/openapp-widgets/src/button.rs",
    "examples/counter/src/lib.rs",
)


def measure(root, paths, command, environment, output, rounds):
    originals = {root / p: (root / p).read_bytes() for p in paths}
    if any(b"__openapp_build_benchmark_probe" in data for data in originals.values()):
        raise ValueError("benchmark probe already present; restore the selected sources first")
    output.mkdir(parents=True, exist_ok=True)
    knobs = ("CARGO_INCREMENTAL", "CARGO_BUILD_JOBS", "CARGO_PROFILE_DEV_DEBUG",
             "CARGO_PROFILE_TEST_DEBUG", "CARGO_PROFILE_DEV_OPT_LEVEL",
             "CARGO_PROFILE_TEST_OPT_LEVEL", "CARGO_PROFILE_DEV_CODEGEN_UNITS",
             "CARGO_PROFILE_TEST_CODEGEN_UNITS", "OPENAPP_LINK_THREADS",
             "OPENAPP_LINK_ENGINE")
    report = {"command": command, "edits": list(paths),
              "environment": {key: environment[key] for key in knobs if key in environment},
              "runs": []}

    def run(label):
        log = output / (label + ".log")
        start = time.monotonic()
        with log.open("w") as stream:
            with subprocess.Popen(command, cwd=root, env=environment,
                                  stdout=stream, stderr=subprocess.STDOUT,
                                  start_new_session=os.name == "posix") as process:
                try:
                    rc = process.wait()
                except BaseException:
                    # Stop Cargo AND its compilers before restoring sources.
                    if os.name == "posix":
                        try:
                            os.killpg(process.pid, signal.SIGTERM)
                        except ProcessLookupError:
                            pass
                    else:
                        process.terminate()
                    process.wait()
                    raise
        row = {"phase": label, "seconds": round(time.monotonic() - start, 3),
               "exit_code": rc, "log": str(log)}
        report["runs"].append(row)
        (output / "results.json").write_text(json.dumps(report, indent=2) + "\n")
        try:
            print(json.dumps(row), flush=True)
        except BrokenPipeError:
            # A detached terminal must not abort an already authorized run.
            # Results and compiler logs remain available in the output folder.
            sys.stdout = open(os.devnull, "w")
            atexit.register(sys.stdout.close)
        return rc if rc >= 0 else 128 - rc

    try:
        # Prime the exact profile/feature/target world before measuring edits.
        rc = run("prime")
        if rc:
            return rc
        for revision in range(1, rounds + 1):
            for path, original in originals.items():
                # A body change, not just touch/comment churn. The probe is
                # private and never called; no public API or runtime changes.
                probe = ("\n#[allow(dead_code)]\n"
                         "fn __openapp_build_benchmark_probe() -> u64 { "
                         f"{revision}" + " }\n").encode()
                path.write_bytes(original + probe)
            rc = run(f"edit-{revision}")
            if rc:
                return rc
        return 0
    finally:
        for path, original in originals.items():
            # Avoid dirtying Cargo's fingerprints when prime failed.
            if path.read_bytes() != original:
                path.write_bytes(original)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", default="dev")
    parser.add_argument("--all-targets", action="store_true", help="also rebuild every test/example target")
    parser.add_argument("--rounds", type=int, default=2)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--edit", action="append", help="workspace-relative Rust file; repeat for multiple crates")
    parser.add_argument("--incremental", choices=("inherit", "on", "off"), default="inherit")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    paths = list(dict.fromkeys(args.edit or PRESET))
    for path in paths:
        resolved = (ROOT / path).resolve()
        if not resolved.is_relative_to(ROOT) or resolved.suffix != ".rs" or not resolved.is_file():
            parser.error(f"not a workspace Rust source: {path}")
    environment = os.environ.copy()
    if args.incremental != "inherit":
        environment["CARGO_INCREMENTAL"] = "1" if args.incremental == "on" else "0"
    command = ["cargo", "build", "--locked", "--workspace",
               "--profile", args.profile, "--timings"]
    if args.all_targets:
        command.append("--all-targets")
    return measure(ROOT, paths, command, environment, args.output.resolve(), args.rounds)


if __name__ == "__main__":
    def interrupted(signum, frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupted)
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        raise SystemExit(130)
