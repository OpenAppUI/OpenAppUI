#!/usr/bin/env python3
"""Shared-target-dir policy check (P3.3.15b), a `scripts/staff_test.sh` leg.

A cargo build is a gate step, not a test (card w5-68; trybuild left the test
worlds for the same reason, w5-58). This was the test
`openapp-workspace-tests::p3_3_15b_shared_target_dir_concurrency`.

Several checkouts may build into one shared target directory (a `[build]
target-dir` in the user-level `~/.cargo/config.toml`, or `CARGO_TARGET_DIR`);
cargo's own lock on that directory makes concurrent invocations safe. The
repository's `.cargo/config.toml` sets no target directory. Checked:

  1. two concurrent cargo invocations against one fixture target dir both
     succeed;
  2. cargo honours `CARGO_TARGET_DIR`: a synthetic crate builds into it;
  3. the fixture cleanup is idempotent.

The cargo that runs is `$CARGO` when set (a slot wrapper), else `cargo`.
Exit 0 = pass; any failure exits 1.
"""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading


def cargo() -> str:
    return os.environ.get("CARGO", "cargo")


def concurrent_invocations(fixture: Path) -> list[str]:
    barrier = threading.Barrier(2)
    results: list[subprocess.CompletedProcess] = []

    def run() -> None:
        barrier.wait()
        results.append(subprocess.run([cargo(), "--version"], capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_TARGET_DIR=str(fixture))))

    threads = [threading.Thread(target=run) for _ in range(2)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    return [f"concurrent cargo --version failed: {r.stderr.strip()}"
            for r in results if r.returncode != 0]


def honours_target_dir(work: Path) -> list[str]:
    crate, target = work / "synth", work / "synth-target"
    crate.mkdir()
    (crate / "Cargo.toml").write_text('[package]\nname = "p3_3_15b_synth"\nversion = "0.0.1"\n'
                                      'edition = "2021"\n\n[lib]\npath = "lib.rs"\n')
    (crate / "lib.rs").write_text("// synth\n")
    run = subprocess.run([cargo(), "build", "--manifest-path", str(crate / "Cargo.toml")],
                         capture_output=True, text=True,
                         env=dict(os.environ, CARGO_TARGET_DIR=str(target)))
    if run.returncode != 0:
        return [f"cargo build of the synthetic crate failed: {run.stderr.strip()}"]
    if not target.is_dir():
        return [f"cargo did not build into CARGO_TARGET_DIR {target}"]
    return []


def cleanup_is_idempotent(work: Path) -> list[str]:
    fixture = work / "cleanup"
    fixture.mkdir()
    shutil.rmtree(fixture)
    shutil.rmtree(fixture, ignore_errors=True)
    return [f"fixture {fixture} survived its cleanup"] if fixture.exists() else []


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="p3_3_15b_") as tmp:
        work = Path(tmp)
        fixture = work / "shared-target"
        fixture.mkdir()
        problems = (concurrent_invocations(fixture) + honours_target_dir(work)
                    + cleanup_is_idempotent(work))
    for problem in problems:
        print(f"[shared target dir] FAIL {problem}", file=sys.stderr)
    if not problems:
        print("[shared target dir] PASS concurrent invocations, CARGO_TARGET_DIR, cleanup")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
