#!/usr/bin/env python3
"""Run one runner's share of the nightly mutation testing, and report what the tests missed.

cargo-mutants changes one expression or function body at a time and runs the crate's tests.
A change that no test notices is a "missed" mutant: a place where the tests would not notice a bug.
Only the crate's own tests run, so a test in another crate may still notice a missed mutant.

The workspace has about 100,000 possible mutants, far more than one night can test. RUNNERS gives
each runner its own crates, cut into slices of about one run each. There are two runs a night. A
runner takes its next slice in every run and starts again after its last one. Which slice is next
comes from the date and the run's number, so nothing has to be stored between runs.

    scripts/nightly_mutants.py plan                      # every runner's slices
    scripts/nightly_mutants.py run --runner 0 --part 2   # its slice in tonight's second run
    scripts/nightly_mutants.py run --runner 0 --crate openapp-grid    # a fifth of one crate
"""
import argparse
from collections import Counter
import datetime
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parent.parent

# One list per runner, of (crates, slices). Crates listed together are small and share a slice.
# Not listed: test support crates, xtask, and the procedural macro crates, whose code runs inside
# the compiler and is tested through other crates.
# The slice counts come from trial runs on GitHub's runners, at about 12 seconds per mutant for
# openapp-platform, 30 for openapp-text, 50 for openapp-paint and 70 for openapp-widget. The full tests
# of openapp-widgets take most of an hour, so its slices are small, even samples of the whole crate.
RUNNERS = [
    [(["openapp-a11y", "openapp-async", "openapp-clock", "openapp-env", "openapp-icons",
       "openapp-layout", "openapp-trace"], 1),
     (["openapp-civil", "openapp-geo"], 1),
     (["openapp-grid", "openapp-i18n"], 1),
     (["openapp-net", "openapp-scene"], 1),
     (["openapp-signals"], 1),
     (["openapp"], 1),
     (["openapp-style"], 2),
     (["openapp-model"], 2),
     (["openapp-platform-services"], 3),
     (["openapp-platform"], 3)],
    [(["openapp-text"], 36)],
    [(["openapp-widget"], 60)],
    [(["openapp-paint"], 22),
     (["openapp-devtools"], 10)],
    [(["openapp-widgets"], 1600)],
]

# Runs a night, and the UTC hour from which a run counts as the second. The clock decides, not the
# schedule's name: the first run that started at 07:47 did not carry the 07:47 schedule's name.
PARTS = 2
SECOND_RUN_HOUR = 7

# Some changes make a loop collect values without end (`row + 1` to `row * 1` in openapp-grid's
# `iter_tsv` does it in three tests at once). That can use up a runner's 16 GB, and GitHub then shuts
# the runner down, so each test process gets this much address space and fails beyond it.
TEST_MEMORY = 3 * 1024**3

# Helpers for tests that live among the source files: a mutant there says nothing about the product.
TEST_CODE = ["**/test_support/**", "**/test_support.rs", "**/*_tests.rs"]


def slices(runner):
    """The runner's (crates, slice index, slice count), one per run."""
    return [(crates, index, count) for crates, count in RUNNERS[runner] for index in range(count)]


def part_at(now):
    return 1 if now.hour < SECOND_RUN_HOUR else 2


def tonight(day, part, runner):
    """The slice for run `part` (1 to PARTS) of `day`: consecutive runs take consecutive slices."""
    turns = slices(runner)
    return turns[(day.toordinal() * PARTS + part - 1) % len(turns)]


def sources_read(folder, root=ROOT):
    """The workspace source files the compiler read, from the dep-info files in a target folder."""
    found = set()
    for info in folder.glob("*.d"):
        for line in info.read_text(encoding="utf-8").splitlines():
            for name in re.split(r"(?<!\\)\s+", line.partition(": ")[2]):
                path = root / name.replace("\\ ", " ")  # workspace files are named relative to the root
                if path.suffix == ".rs" and path.is_relative_to(root):
                    found.add(str(path.relative_to(root)))
    return found


def never_built(crates):
    """Files with mutants that these crates' Linux tests never compile: code for macOS or Windows, and
    code behind features that are off. Every mutant there would be reported as missed. The build
    is the one cargo-mutants needs anyway."""
    for crate in crates:
        subprocess.run(["cargo", "nextest", "run", "--no-run", "--package", crate], cwd=ROOT, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    built = sources_read(target / "debug" / "deps")
    packages = [part for crate in crates for part in ("--package", crate)]
    listed = subprocess.run(["cargo", "mutants", "--list-files", *packages], cwd=ROOT,
                            stdout=subprocess.PIPE, text=True, check=True).stdout.split()
    if not built.intersection(listed):
        raise RuntimeError(f"no source file of {crates} in the dep-info files of {target}")
    return sorted(set(listed) - built)


def command(crates, index, count, output, skipped, listing=False):
    line = ["cargo", "mutants", "--sharding", "round-robin", "--shard", f"{index}/{count}"]
    for crate in crates:
        line += ["--package", crate]
    for glob in [*TEST_CODE, *skipped]:
        line += ["--exclude", glob]
    if listing:
        return line + ["--list", "--json"]
    # The slice is cut first and shuffled after, so a time limit does not always skip the same files.
    # Caught mutants are printed too, so the log still tells the result if the runner is lost.
    return line + ["--shuffle", "--caught", "--unviable", "--in-place", "--test-tool", "nextest", "--timeout-multiplier", "3",
                   "--minimum-test-timeout", "60", "--output", str(output), "--", "--fail-fast"]


def run_for(line, seconds):
    """Run `line`; after `seconds`, interrupt it as Ctrl-C would. Returns (exit code, stopped)."""
    env = dict(os.environ, CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER=f"prlimit --as={TEST_MEMORY} --core=0")
    process = subprocess.Popen(line, cwd=ROOT, env=env, start_new_session=True)
    try:
        return process.wait(timeout=seconds), False
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGINT)
    try:
        return process.wait(timeout=120), True
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        return process.wait(), True


def read_outcomes(folder):
    """(counts by summary, missed mutant names, timed out mutant names, tests passed unmutated)."""
    path = folder / "mutants.out" / "outcomes.json"
    if not path.exists():
        return Counter(), [], [], False
    counts, missed, timeouts, baseline = Counter(), [], [], False
    for outcome in json.loads(path.read_text(encoding="utf-8"))["outcomes"]:
        if outcome["scenario"] == "Baseline":
            baseline = outcome["summary"] == "Success"
            continue
        counts[outcome["summary"]] += 1
        name = outcome["scenario"]["Mutant"]["name"]
        if outcome["summary"] == "MissedMutant":
            missed.append(name)
        elif outcome["summary"] == "Timeout":
            timeouts.append(name)
    return counts, sorted(missed), sorted(timeouts), baseline


def report(label, planned, counts, missed, timeouts, stopped):
    tested = sum(counts.values())
    noticed = counts["CaughtMutant"] + counts["Timeout"]
    judged = noticed + counts["MissedMutant"]
    lines = [f"### {label}", ""]
    if judged:
        lines.append(f"The tests noticed **{noticed} of {judged}** changes ({100 * noticed / judged:.1f}%). "
                     "Only the crate's own tests ran.")
    lines += ["", "| planned | tested | caught | missed | timed out | did not compile |",
              "| --- | --- | --- | --- | --- | --- |",
              f"| {planned} | {tested} | {counts['CaughtMutant']} | {counts['MissedMutant']} "
              f"| {counts['Timeout']} | {counts['Unviable']} |", ""]
    if stopped:
        lines += [f"Stopped at the time limit with {planned - tested} mutants left.", ""]
    for title, names in (("Missed", missed), ("Timed out", timeouts)):
        if names:
            shown = names[:500]
            lines += [f"<details><summary>{title} ({len(names)})</summary>", "", "```", *shown]
            if len(names) > len(shown):
                lines.append(f"... and {len(names) - len(shown)} more in the uploaded results")
            lines += ["```", "", "</details>", ""]
    return "\n".join(lines) + "\n"


def run(args):
    # Slices are dealt round-robin, so a larger count with the same index is an even sample.
    if args.crate:
        crates, index, count = [args.crate], args.runner, len(RUNNERS) * args.sample
    else:
        crates, index, count = tonight(args.date, args.part, args.runner)
        count *= args.sample
    label = f"{', '.join(crates)}, slice {index + 1} of {count}"
    print(label, flush=True)
    started = time.monotonic()
    skipped = never_built(crates)
    print(f"not built by these tests on Linux, so skipped: {', '.join(skipped) or 'nothing'}", flush=True)
    listed = subprocess.run(command(crates, index, count, args.output, skipped, listing=True), cwd=ROOT,
                            stdout=subprocess.PIPE, check=True)
    planned = len(json.loads(listed.stdout))
    if not planned:
        print("no mutants in this slice")
        return 0
    args.output.mkdir(parents=True, exist_ok=True)
    left = max(60, args.minutes * 60 - (time.monotonic() - started))
    code, stopped = run_for(command(crates, index, count, args.output, skipped), left)
    counts, missed, timeouts, baseline = read_outcomes(args.output)
    text = report(label, planned, counts, missed, timeouts, stopped)
    print(text, f"{(time.monotonic() - started) / 60:.0f} minutes, cargo-mutants exit {code}", sep="\n")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as out:
            out.write(text)
    if not baseline:
        print("the unchanged tests did not pass, so no mutant was judged", file=sys.stderr)
        return 1
    # 0: all caught, 2: some missed, 3: some timed out. Missed mutants are the result, not a failure.
    return 0 if stopped or code in (0, 2, 3) else 1


def main(argv=None):
    now = datetime.datetime.now(datetime.timezone.utc)
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="do", required=True)
    commands.add_parser("plan")
    one = commands.add_parser("run")
    one.add_argument("--runner", type=int, required=True, choices=range(len(RUNNERS)))
    one.add_argument("--part", type=int, choices=range(1, PARTS + 1), default=part_at(now),
                     help="which of tonight's runs (default: by the clock)")
    one.add_argument("--crate", help="split this crate over the runners instead of taking tonight's slices")
    one.add_argument("--minutes", type=float, default=300, help="stop after this long, builds included, and report")
    one.add_argument("--sample", type=int, default=1, help="test one mutant in this many")
    one.add_argument("--date", type=datetime.date.fromisoformat, default=now.date())
    one.add_argument("--output", type=Path, default=ROOT / "target" / "nightly-mutants")
    args = parser.parse_args(argv)
    if args.do == "plan":
        for runner in range(len(RUNNERS)):
            print(f"runner {runner}: {len(slices(runner))} runs")
            for crates, count in RUNNERS[runner]:
                print(f"  {count:4} {', '.join(crates)}")
        return 0
    if args.sample < 1:
        parser.error("--sample must be at least 1")
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
