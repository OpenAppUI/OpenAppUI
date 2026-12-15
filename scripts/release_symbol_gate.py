#!/usr/bin/env python3
"""DevTools release symbol gate: a release build WITHOUT devtools ships no DevTools code.

A cargo build is a gate step, not a test (card w5-68; trybuild left the test
worlds for the same reason, w5-58). This was the test
`openapp-devtools::seam_p4_16_release_symbol_absence`; it is now one step of
`scripts/devtools_gate.py` with its own exit code.

Arms (all hard failures, no skip):
  negative  `-p openapp-devtools --no-default-features` release rlib: ZERO
            openapp_devtools code symbols (the `[features] devtools = []` gate);
  positive  `-p openapp-devtools --features devtools` release rlib: >=1 (the
            matcher matches, so the negative arm cannot pass vacuously);
  umbrella  `-p openapp` without `--features devtools`: the devtools rlib the
            umbrella graph links (if any) carries ZERO code symbols; with the
            feature, >=1.

Every arm reads the EXACT rlib its build produced (cargo's JSON
`compiler-artifact` record), never a directory scan of the shared target,
where stale rlibs of other builds lie.

`nm` runs WITHOUT `-g`: a release rlib carries the crate's code as LOCAL
(`t`/`T`) symbols. The builds go to their OWN directory,
`<cargo metadata target_directory>/release-symbol-gate/<worktree key>` (never
the worktree path, never the shared `release/`): a gate must not depend on the
shared target's history (w5-68 found rustc-1.94 artifacts there that 1.96
cargo treats as fresh). ONE DIRECTORY PER WORKTREE: the slot wrappers make
crate hashes worktree-independent and a fingerprint's source paths are
relative, so a gate run from another worktree left an rlib of ITS tree that
cargo treated as fresh here (w5-68: `to_local` "missing" in a release build of
a tree that has it; earlier, an rlib vanishing between cargo's JSON and nm). The price is one cold release build of the dep graph. The cargo that runs is `$CARGO` when set (a slot wrapper), else `cargo`.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import command_path

ROOT = Path(__file__).resolve().parent.parent
V0_PATTERN = "16openapp_devtools"
LEGACY_PATTERN = "_ZN16openapp_devtools"


def cargo() -> str:
    return os.environ.get("CARGO", "cargo")


def worktree_key(root: Path) -> str:
    """A stable key for `root`: one release-gate directory per worktree."""
    return hashlib.sha256(str(root.resolve()).encode()).hexdigest()[:16]


def gate_target_dir() -> Path:
    out = subprocess.run(command_path.resolve([cargo(), "metadata", "--format-version", "1", "--no-deps"]),
                         cwd=ROOT, check=True, capture_output=True, text=True).stdout
    return (Path(json.loads(out)["target_directory"]) / "release-symbol-gate"
            / worktree_key(ROOT))


def resolve_nm() -> str:
    if os.environ.get("NM"):
        return os.environ["NM"]
    rustc = os.environ.get("RUSTC", "rustc")
    try:
        sysroot = subprocess.run([rustc, "--print", "sysroot"], check=True,
                                 capture_output=True, text=True).stdout.strip()
        version = subprocess.run([rustc, "-vV"], check=True, capture_output=True, text=True).stdout
        host = next(line.split(": ", 1)[1] for line in version.splitlines()
                    if line.startswith("host: "))
        tool = Path(sysroot) / "lib/rustlib" / host / "bin" / ("llvm-nm.exe" if os.name == "nt" else "llvm-nm")
        if tool.is_file():
            return str(tool)
    except (OSError, subprocess.CalledProcessError, StopIteration):
        pass
    return "nm"


def build(package: str, *extra: str, target: Path, linked: bool = True, member: str = "openapp_devtools") -> Path | None:
    """Build and return the openapp_devtools rlib THIS build produced; with
    `linked=False` the build may link none (then `None`)."""
    args = [cargo(), "build", "--release", "-p", package, "--message-format", "json",
            "--target-dir", str(target), *extra]
    print(f"[release symbol gate] {' '.join(args[1:])}", flush=True)
    run = subprocess.run(command_path.resolve(args), cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True)
    rlibs = []
    for line in run.stdout.splitlines():
        if not line.startswith("{"):
            continue
        record = json.loads(line)
        if (record.get("reason") == "compiler-artifact"
                and record.get("target", {}).get("name") == member):
            rlibs += [Path(f) for f in record.get("filenames", []) if f.endswith(".rlib")]
    if not linked and not rlibs:
        return None
    if len(rlibs) != 1:
        raise RuntimeError(f"`{' '.join(args[1:])}` produced {len(rlibs)} {member} "
                           f"rlibs, want exactly 1: {rlibs}")
    return rlibs[0]


def hits(nm: str, artifact: Path) -> int:
    run = subprocess.run(command_path.resolve([nm, str(artifact)]), capture_output=True, text=True)
    if run.returncode != 0:
        raise RuntimeError(f"{nm} failed on {artifact}: {run.stderr.strip()}")
    return sum(1 for line in run.stdout.splitlines()
               if (" T " in line or " t " in line)
               and (V0_PATTERN in line or LEGACY_PATTERN in line))


def clock_hits(nm: str, artifact: Path) -> int:
    run = subprocess.run([nm, str(artifact)], capture_output=True, text=True)
    if run.returncode:
        raise RuntimeError(f"{nm} failed on {artifact}: {run.stderr.strip()}")
    return sum(1 for line in run.stdout.splitlines()
               if (" T " in line or " t " in line) and "openapp_clock" in line
               and any(name in line for name in ("clock_scope", "ClockOwner", "Domain", "State")))


def clock_verdict(nm: str, target: Path) -> None:
    negative = clock_hits(nm, build("openapp-clock", "--no-default-features", target=target, member="openapp_clock"))
    positive = clock_hits(nm, build("openapp-clock", "--features", "__test-support", target=target, member="openapp_clock"))
    umbrella = clock_hits(nm, build("openapp", target=target, member="openapp_clock"))
    if negative or not positive or umbrella:
        raise RuntimeError(f"clock symbols: off={negative}, on={positive}, umbrella={umbrella}; want 0, positive, 0")
    print(f"[release symbol gate] clock PASS off=0 on={positive} umbrella=0", flush=True)


def main() -> int:
    nm = resolve_nm()
    target = gate_target_dir()
    problems = []
    clock_verdict(nm, target)

    negative = hits(nm, build("openapp-devtools", "--no-default-features", target=target))
    if negative:
        problems.append(f"negative: the no-features release rlib carries {negative} "
                        "openapp_devtools code symbol(s) — DevTools ships in release")

    positive = hits(nm, build("openapp-devtools", "--features", "devtools", target=target))
    if not positive:
        problems.append("positive: the --features devtools release rlib carries ZERO "
                        "openapp_devtools code symbols — the matcher matches nothing")

    off = build("openapp", target=target, linked=False)
    umbrella_off = hits(nm, off) if off else 0
    umbrella_on = hits(nm, build("openapp", "--features", "devtools", target=target))
    if umbrella_off:
        problems.append(f"umbrella: `-p openapp` without devtools links a devtools rlib with "
                        f"{umbrella_off} code symbol(s) — DevTools ships in the release umbrella")
    if not umbrella_on:
        problems.append("umbrella: `-p openapp --features devtools` links a devtools rlib with "
                        "ZERO code symbols — the umbrella matcher matches nothing")

    if problems:
        for problem in problems:
            print(f"[release symbol gate] FAIL {problem}", file=sys.stderr)
        return 1
    print(f"[release symbol gate] PASS negative=0 positive={positive} umbrella off=0 "
          f"on={umbrella_on} (reader {nm})")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError, subprocess.CalledProcessError, KeyError, ValueError) as error:
        print(f"[release symbol gate] FAIL {error}", file=sys.stderr)
        sys.exit(1)
