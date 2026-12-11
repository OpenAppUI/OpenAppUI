#!/usr/bin/env python3
"""Measure workspace nextest compilation after replaying a real framework edit.

The checkout starts with the patch already applied. Reverse it, warm the cache,
then reapply it and time a full `cargo nextest run --workspace --no-run`.
No tests are filtered out, and test execution is outside the measured interval.
Run configurations sequentially against the same patch and machine.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_PATCH = ROOT / "scripts/fixtures/compile-framework-edit.patch"
OPTIMIZATION_PATHS = (
    "Cargo.toml",
    "crates/openapp-test-worker/src/lib.rs",
    "crates/openapp-widget/src/runtime.rs",
)


def run(command, log=None):
    if log is None:
        return subprocess.check_output(command, cwd=ROOT, text=True)
    with log.open("w") as output:
        start = time.monotonic()
        result = subprocess.run(command, cwd=ROOT, stdout=output, stderr=subprocess.STDOUT)
        elapsed = time.monotonic() - start
    if result.returncode:
        raise RuntimeError(f"command exited {result.returncode}; see {log}")
    return elapsed


def inventory(command, output):
    # nextest's actual test list, including ignored/default-filtered tests.
    data = json.loads(run(command))
    output.write_text(json.dumps(data, indent=2) + "\n")
    tests = test_cases(data)
    return {
        "tests": len(tests),
        "binaries": len(data["rust-suites"]),
        "sha256": hashlib.sha256(json.dumps(tests).encode()).hexdigest(),
    }


def test_cases(data):
    return sorted(
        (suite["package-name"], suite["binary-name"], name, case["ignored"])
        for suite in data["rust-suites"].values()
        for name, case in suite["testcases"].items()
    )


def additional_tests(baseline, current):
    before, after = set(test_cases(baseline)), set(test_cases(current))
    missing = before - after
    if missing:
        raise RuntimeError(f"comparison lost {len(missing)} original tests: {sorted(missing)[:5]}")
    return sorted(after - before)


def control_source_digest(optimization):
    """Hash the actual before-state, so different candidates can share a control."""
    with tempfile.TemporaryDirectory(prefix="openapp-compile-control-") as temporary:
        directory = Path(temporary)
        present = [path for path in OPTIMIZATION_PATHS if (ROOT / path).is_file()]
        for path in present:
            destination = directory / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes((ROOT / path).read_bytes())
        subprocess.run(["git", "apply", "--reverse", str(optimization)], cwd=directory,
                       check=True, capture_output=True, text=True)
        digest = hashlib.sha256()
        for path in present:
            digest.update(path.encode() + b"\0" + (directory / path).read_bytes() + b"\0")
        return digest.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--label", required=True)
    parser.add_argument("--output", type=Path, required=True,
                        help="new directory for logs, timings, inventory and report")
    parser.add_argument("--patch", type=Path, default=DEFAULT_PATCH)
    parser.add_argument("--config", action="append", default=[],
                        help="Cargo --config override; repeat for an experiment")
    parser.add_argument("--compare", type=Path, help="previous report.json")
    parser.add_argument("--baseline", action="store_true",
                        help="temporarily revert the checked-in optimization patch")
    args = parser.parse_args()
    if "CARGO_INCREMENTAL" in os.environ and any(
            value.split("=", 1)[0].strip().endswith(".incremental") for value in args.config):
        parser.error("unset CARGO_INCREMENTAL: it overrides Cargo incremental profile settings")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    patch = args.patch.resolve()
    patch_bytes = patch.read_bytes()
    # Restrict the benchmark's mutations to existing framework Rust sources.
    paths = re.findall(r"^diff --git a/(\S+) b/\1$", patch_bytes.decode(), re.M)
    if (not paths or len(paths) != patch_bytes.count(b"diff --git ")
            or re.search(rb"^(new file|deleted file|rename from|rename to) ", patch_bytes, re.M)
            or any(not p.startswith("crates/") or not p.endswith(".rs") or ".." in Path(p).parts
                   or not (ROOT / p).is_file() for p in paths)):
        raise ValueError("patch must modify existing Rust files under crates/")
    run(["git", "apply", "--reverse", "--check", str(patch)])
    optimization = ROOT / "scripts/fixtures/test-compile-optimization.patch"
    optimization_bytes = optimization.read_bytes() if optimization.exists() else None
    if args.baseline:
        if optimization_bytes is None:
            raise ValueError("baseline optimization fixture is missing")
        optimization_paths = re.findall(r"^diff --git a/(\S+) b/\1$", optimization_bytes.decode(), re.M)
        if not optimization_paths or not set(optimization_paths) <= set(OPTIMIZATION_PATHS):
            raise ValueError("optimization fixture must modify only the test profile, worker and runtime")
        run(["git", "apply", "--reverse", "--check", str(optimization)])
    cargo_config = [item for value in args.config for item in ("--config", value)]
    build = ["cargo", "nextest", "run", "--workspace", "--no-run", "--locked",
             "--offline", "--timings", *cargo_config]
    listing = ["cargo", "nextest", "list", "--workspace", "--locked", "--offline",
               "--message-format", "json", *cargo_config]
    report = {
        "label": args.label,
        "revision": run(["git", "rev-parse", "HEAD"]).strip(),
        "rustc": run(["rustc", "--version"]).strip(),
        "command": build,
        "baseline_mode": args.baseline,
        "optimization_patch_sha256": (hashlib.sha256(optimization_bytes).hexdigest()
                                      if optimization_bytes is not None else None),
        "control_source_sha256": (control_source_digest(optimization)
                                  if optimization_bytes is not None else None),
        "patch_sha256": hashlib.sha256(patch_bytes).hexdigest(),
        "edited_files": paths,
        "patch_numstat": run(["git", "apply", "--numstat", str(patch)]),
        "environment": {key: os.environ[key] for key in (
            "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "CARGO_PROFILE_DEV_DEBUG",
            "CARGO_PROFILE_TEST_DEBUG", "CARGO_PROFILE_TEST_OPT_LEVEL",
            "CARGO_PROFILE_TEST_CODEGEN_UNITS", "CARGO_TARGET_DIR",
        ) if key in os.environ},
    }
    reversed_patch = False
    optimization_reversed = False
    try:
        if args.baseline:
            run(["git", "apply", "--reverse", str(optimization)])
            optimization_reversed = True
        # The two fixtures may modify different regions of the same file.
        # Compare the replay with this configuration's source, before its edit.
        originals = {p: (ROOT / p).read_bytes() for p in paths}
        run(["git", "apply", "--reverse", str(patch)])
        reversed_patch = True
        print(f"{args.label}: warming full workspace before edit", flush=True)
        report["warm_seconds"] = run(build, output / "warm.log")
        metadata = json.loads(run(["cargo", "metadata", "--no-deps", "--format-version", "1",
                                   "--locked", "--offline", *cargo_config]))
        timings = Path(metadata["target_directory"]) / "cargo-timings/cargo-timing.html"
        shutil.copyfile(timings, output / "warm-timing.html")
        run(["git", "apply", "--check", str(patch)])
        run(["git", "apply", str(patch)])
        reversed_patch = False
        if any((ROOT / p).read_bytes() != original for p, original in originals.items()):
            raise RuntimeError("patch replay did not reproduce original source exactly")
        print(f"{args.label}: compiling full workspace after edit", flush=True)
        report["compile_seconds"] = run(build, output / "compile.log")
        shutil.copyfile(timings, output / "cargo-timing.html")
        report["inventory"] = inventory(listing, output / "nextest-list.json")
        if args.compare:
            previous = json.loads(args.compare.read_text())
            for key in ("patch_sha256", "control_source_sha256", "revision", "rustc", "environment"):
                if previous[key] != report[key]:
                    raise RuntimeError(f"comparison differs in {key}")
            added = additional_tests(
                json.loads((args.compare.parent / "nextest-list.json").read_text()),
                json.loads((output / "nextest-list.json").read_text()))
            report["comparison"] = {
                "baseline": str(args.compare.resolve()),
                "baseline_seconds": previous["compile_seconds"],
                "reduction_percent": 100 * (1 - report["compile_seconds"] /
                                             previous["compile_seconds"]),
                "additional_tests": added,
            }
        (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))
    finally:
        # A failed warm build must not leave the regression fixture reversed.
        # Check the forward patch first so concurrent source edits are retained.
        if reversed_patch:
            run(["git", "apply", "--check", str(patch)])
            run(["git", "apply", str(patch)])
        if optimization_reversed:
            run(["git", "apply", "--check", str(optimization)])
            run(["git", "apply", str(optimization)])


if __name__ == "__main__":
    main()
