#!/usr/bin/env python3
"""The umbrella crate builds under its canonical feature combinations, and the
skia-off world is linted.

P1.10.7 G2 (card w5-69: a cargo build is a gate step, not a test). Each
combination is one `cargo build -p openapp …`, its output logged per attempt
under `<target>/feature-matrix/<label>.log`. The script prints every
combination's exit status and exits 0 only when all of them built. The builds
go into their OWN target dir, `<target>/feature-matrix` — a gate never builds
into the shared profile dirs (docs/build/style-axes/README.md).

Adding a feature flag that changes what compiles means extending
FEATURE_COMBINATIONS; the verdict shape stays the same.

The all-features leg selects every umbrella feature except the other host's
GPU backend: Metal on macOS, Vulkan on Linux/Windows. Cargo's literal
--all-features enables both and cannot describe a supported native build.

Card w5-174: the skia-off world (`--no-default-features`) is BUILT by the
umbrella's combination, but a dead-code warning there failed nothing — so the
matrix also runs clippy with `-D warnings` over the two crates whose code forks
on `skia` (openapp-paint, openapp-text), lib only. A `--` in a combination's
args separates cargo's flags from the lint flags; the gate's `--target-dir`
goes before it.

Card w5-202: every feature world a house alias enables is a leg. The `cargo
xtask` alias (.cargo/config.toml) runs `--features probes`, which compiles
xtask's probe modules; no gate built that world, and it rotted (w5-191). The
`xtask-probes-clippy` leg lints it with its tests. The `workspace-doc` leg is
`cargo doc --workspace --no-deps` (the `ci-doc` alias): exit 0, and its rustdoc
warnings (the sum of every crate's "generated N warnings") at most
WARNING_CEILINGS[label] — lower the ceiling when the count drops.

Card w7-13b: some warning classes have NO ceiling. DENIED_WARNINGS[label] lists
them; one occurrence fails the leg. `workspace-doc` denies rustdoc's
"unresolved link" — a doc link names an item that exists (a retired item is
written as code text, a moved item's link points at its new path).

A development-only feature is REFUSED in a release build by a `compile_error!`
(code hot patching, `hot-patch`: it loads machine code a dev server sends into
the process). RELEASE_REFUSALS lists those worlds with the rationale text the
refusal prints; such a leg passes only when cargo FAILS and its log carries
that text (a build that succeeds, or fails for another reason, is red).
`--refusals-only` runs just these legs.

`--no-docs` omits only workspace HTML generation for routine local finals;
affected-crate documentation checks remain separate. Default CI coverage is unchanged.

`$CARGO` is honoured (a slot wrapper), else `cargo` from PATH.
"""
from __future__ import annotations

import argparse
import json
import os
import re
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent

FEATURE_COMBINATIONS = [
    ("clock-production", ["clippy", "-p", "openapp-clock", "--no-default-features", "--lib", "--", "-D", "warnings"]),
    ("clock-test-support", ["clippy", "-p", "openapp-clock", "--no-default-features", "--features", "__test-support", "--lib", "--", "-D", "warnings"]),
    ("clock-app", ["run", "-p", "app-world-clock"]),
    ("no-default-features", ["build", "-p", "openapp", "--no-default-features"]),
    ("all-features", ["build", "-p", "openapp", "--all-features"]),
    (
        "skia-off-clippy",
        ["clippy", "-p", "openapp-paint", "-p", "openapp-text", "--no-default-features", "--lib",
         "--", "-D", "warnings"],
    ),
    (
        "xtask-probes-clippy",
        ["clippy", "-p", "xtask", "--features", "probes", "--all-targets", "--", "-D", "warnings"],
    ),
    ("workspace-doc", ["doc", "--workspace", "--no-deps"]),
]

# Worlds a release build must refuse: (label, cargo args, text the refusal prints).
# The leg passes only when cargo fails AND its log carries the text (see the module doc).
RELEASE_REFUSALS = [
    ("hot-patch-release", ["check", "-p", "openapp", "--release", "--features", "hot-patch"],
     "Code hot patching loads machine code"),
]

# Card w5-202: a leg's warning count may not exceed its ceiling (see the module doc).
# w7-13b: 872 -> 566 (311 unresolved links -> 9, all inside w5-206's in-flight hunks in list_view.rs,
# table_view.rs and virtual_list/widget.rs; they are denied above, and the ceiling drops to 557 once
# those links are fixed).
WARNING_CEILINGS = {"workspace-doc": 566}

GENERATED_WARNINGS = re.compile(r"generated (\d+) warnings?")

# Card w7-13b: warning classes counted separately and denied outright (see the module doc).
DENIED_WARNINGS = {
    "workspace-doc": [("unresolved intra-doc link", re.compile(r"^warning: unresolved link to ", re.M))],
}


def denied_counts(label: str, log: Path) -> list[tuple[str, int]]:
    """`(class, count)` for every denied warning class of `label` found in `log`."""
    text = log.read_text(errors="replace")
    return [(name, len(pattern.findall(text))) for name, pattern in DENIED_WARNINGS.get(label, [])]


def warning_count(log: Path) -> int:
    """The sum of every crate's "generated N warnings" line in `log`."""
    return sum(int(n) for n in GENERATED_WARNINGS.findall(log.read_text(errors="replace")))


def with_target_dir(args: list[str], target_dir: Path) -> list[str]:
    """`args` with `--target-dir <dir>` among cargo's own flags (before a `--`)."""
    cut = args.index("--") if "--" in args else len(args)
    return [*args[:cut], "--target-dir", str(target_dir), *args[cut:]]


def gate_dir(cargo: str) -> Path:
    """`<target>/feature-matrix`: the build's own target dir and its logs."""
    out = subprocess.run(
        [cargo, "metadata", "--format-version", "1", "--no-deps"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout
    return Path(json.loads(out)["target_directory"]) / "feature-matrix"


def host_all_features(cargo: str) -> list[str]:
    metadata = subprocess.run(
        [cargo, "metadata", "--format-version", "1", "--no-deps", "--locked"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    )
    umbrella = next(p for p in json.loads(metadata.stdout)["packages"] if p["name"] == "openapp")
    # Every umbrella feature builds on every host: the GPU backends are
    # per-target dependency tables, never umbrella features.
    features = sorted(set(umbrella["features"]))
    return ["build", "-p", "openapp", "--no-default-features", "--features", ",".join(features)]


def check_release_refusals(cargo: str, logs: Path) -> list[str]:
    """Run every RELEASE_REFUSALS leg; the labels that did not refuse as required."""
    failed = []
    for label, args, rationale in RELEASE_REFUSALS:
        log = logs / f"{label}.log"
        print(f"[feature-matrix] {label}: {cargo} {' '.join(args)} (must FAIL with the rationale)", flush=True)
        try:
            with open(log, "w") as out:
                code = subprocess.run(
                    [cargo, *with_target_dir(args, logs)],
                    cwd=ROOT, stdout=out, stderr=subprocess.STDOUT, check=False,
                ).returncode
        except OSError as error:
            print(f"[feature-matrix] {label}: could not run cargo: {error}", file=sys.stderr)
            failed.append(label)
            continue
        if code == 0:
            print(f"[feature-matrix] {label}: COMPILED — a release build with this world must not (log: {log})",
                  file=sys.stderr)
            failed.append(f"{label} (compiled)")
        elif rationale not in log.read_text(errors="replace"):
            print(f"[feature-matrix] {label}: exit {code} without the rationale {rationale!r} — "
                  f"it failed for another reason (log: {log})", file=sys.stderr)
            failed.append(f"{label} (no rationale)")
        else:
            print(f"[feature-matrix] {label}: refused with the rationale (exit {code})", flush=True)
    return failed


def check_app_worlds(cargo: str, logs: Path) -> int:
    """Check the production clock graph and four executor worlds independently.

    Full matrix calls this after its combinations; continuation workflows can
    recover these missing worlds while retaining earlier combination receipts.
    """
    failed = []
    # w5-46: prove the umbrella-only production graph does not compile test
    # support, and that its shared-clock member really participates.
    graph = subprocess.run([cargo, "tree", "-p", "app-world-clock", "-e", "normal",
                            "--prefix", "none", "-f", "{p}|{f}"],
                           cwd=ROOT, capture_output=True, text=True, check=False)
    (logs / "clock-app-graph.txt").write_text(graph.stdout + graph.stderr)
    clock_rows = [row for row in graph.stdout.splitlines() if row.startswith("openapp-clock ")]
    forbidden = [row for row in graph.stdout.splitlines()
                 if "__test-support" in row.partition("|")[2].split(",")
                 or row.startswith(("openapp-test-worker ", "openapp-widgets-testkit "))]
    if graph.returncode or not clock_rows or forbidden:
        print(f"[feature-matrix] clock-app graph FAIL: clock={clock_rows}, test surfaces={forbidden}", file=sys.stderr)
        return 1
    print("[feature-matrix] clock-app graph PASS: shared clock, no __test-support", flush=True)
    # w5-92: isolated app worlds, not umbrella tests whose dev-dependencies
    # would silently enable Tokio. Run the real local task in all four worlds.
    for label, features in [("async-neither", []), ("async-smol", ["smol"]),
                            ("async-tokio", ["tokio"]), ("async-both", ["tokio,smol"])]:
        args = ["run", "-p", "app-world-async", "--no-default-features"]
        if features:
            args += ["--features", features[0]]
        with (logs / f"{label}.log").open("w") as out:
            code = subprocess.run([cargo, *args, "--target-dir", str(logs)],
                                  cwd=ROOT, stdout=out, stderr=subprocess.STDOUT, check=False).returncode
        print(f"[feature-matrix] {label}: exit {code}", flush=True)
        if code:
            failed.append(label)
    if failed:
        print(f"[feature-matrix] FAIL: {', '.join(failed)}", file=sys.stderr)
        return 1
    print("[feature-matrix] PASS: production clock graph and 4 app executor worlds", flush=True)
    return 0


def selected_combinations(no_docs: bool) -> list[tuple[str, list[str]]]:
    """Retain every compile world, optionally omitting workspace HTML output."""
    return [(label, args) for label, args in FEATURE_COMBINATIONS
            if not (no_docs and label == "workspace-doc")]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--no-docs", action="store_true",
                        help="omit only full-workspace HTML docs; run relevant affected docs separately")
    parser.add_argument("--refusals-only", action="store_true",
                        help="run only the RELEASE_REFUSALS legs")
    options = parser.parse_args()
    cargo = os.environ.get("CARGO", "cargo")
    if options.refusals_only:
        logs = gate_dir(cargo)
        logs.mkdir(parents=True, exist_ok=True)
        refused = check_release_refusals(cargo, logs)
        if refused:
            print(f"[feature-matrix] FAIL: {', '.join(refused)}", file=sys.stderr)
            return 1
        print(f"[feature-matrix] PASS: {len(RELEASE_REFUSALS)} release refusal(s)")
        return 0
    combinations = selected_combinations(options.no_docs)
    if options.no_docs:
        print("[feature-matrix] workspace-doc omitted by routine finals policy; affected docs checked separately", flush=True)
    logs = gate_dir(cargo)
    logs.mkdir(parents=True, exist_ok=True)
    failed = []
    for label, args in combinations:
        if label == "all-features":
            args = host_all_features(cargo)
        log = logs / f"{label}.log"
        print(f"[feature-matrix] {label}: {cargo} {' '.join(args)}", flush=True)
        try:
            with open(log, "w") as out:
                code = subprocess.run(
                    [cargo, *with_target_dir(args, logs)],
                    cwd=ROOT, stdout=out, stderr=subprocess.STDOUT, check=False,
                ).returncode
        except OSError as error:
            print(f"[feature-matrix] {label}: could not run cargo: {error}", file=sys.stderr)
            failed.append(label)
            continue
        print(f"[feature-matrix] {label}: exit {code} (log: {log})", flush=True)
        if code != 0:
            failed.append(label)
        elif label in WARNING_CEILINGS:
            count, ceiling = warning_count(log), WARNING_CEILINGS[label]
            print(f"[feature-matrix] {label}: {count} warning(s), ceiling {ceiling}", flush=True)
            if count > ceiling:
                failed.append(f"{label} ({count} warnings > ceiling {ceiling})")
        if code == 0:
            for name, found in denied_counts(label, log):
                print(f"[feature-matrix] {label}: {found} {name} warning(s), denied", flush=True)
                if found:
                    failed.append(f"{label} ({found} {name} warnings; the class is denied)")
    failed += check_release_refusals(cargo, logs)
    if failed:
        print(f"[feature-matrix] FAIL: {', '.join(failed)}", file=sys.stderr)
        return 1
    if check_app_worlds(cargo, logs):
        return 1
    print(f"[feature-matrix] PASS: {len(combinations)} combinations, {len(RELEASE_REFUSALS)} release refusal(s) "
          "and 4 app executor worlds")
    return 0


if __name__ == "__main__":
    sys.exit(main())
