#!/usr/bin/env python3
"""Plan, run and remember the nightly mutation testing.

cargo-mutants changes one expression or function body at a time and runs the crate's tests.
A change that no test notices is a "missed" mutant: a place where the tests would not notice a bug.
Only the crate's own tests run, so a test in another crate may still notice a missed mutant.

The workspace has about 93,000 mutants, far more than one night can test, so the results are kept
and every run goes on where the last one ended:

    plan      lists the mutants, leaves out those with a result, and shares the rest over the
              runners by the time they are expected to take, the quickest crates first
    reach     records which tests reach which mutants, for the crates in PICKED
    run       tests one runner's share, with cargo-mutants or, for those crates, judge_mutants.py
    remember  adds the runners' results to the kept ones and reports the state of the workspace

A result belongs to the text of the function it was found in, wherever in its file that moves to.
Editing the function means its mutants are tested again, before the rest of the first pass. A missed
mutant is also tested again after any change to its crate, because a new test may notice it, but
only when every mutant has a result. A caught mutant stays caught when only tests or other crates
change: testing those again would repeat most of the work after every release.
"""
import argparse
from collections import Counter, defaultdict
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import time

import judge_mutants
import reached_tests

ROOT = Path(__file__).resolve().parent.parent
RUNNERS = 10

# Seconds per mutant, and seconds to build and run the unchanged tests first. These are only the
# starting values: once a crate has results, their measured times are used instead.
# Not listed: test support crates, xtask, and the procedural macro crates, whose code runs inside
# the compiler and is tested through other crates.
CRATES = {
    "openapp": (25, 400),
    "openapp-a11y": (10, 300),
    "openapp-async": (15, 200),
    "openapp-civil": (5, 60),
    "openapp-clock": (5, 60),
    "openapp-devtools": (30, 600),
    "openapp-env": (5, 60),
    "openapp-geo": (8, 100),
    "openapp-grid": (4, 200),
    "openapp-i18n": (14, 200),
    "openapp-icons": (10, 300),
    "openapp-layout": (10, 200),
    "openapp-model": (12, 200),
    "openapp-net": (15, 200),
    "openapp-paint": (50, 310),
    "openapp-platform": (12, 260),
    "openapp-platform-services": (15, 300),
    "openapp-scene": (15, 300),
    "openapp-signals": (20, 200),
    "openapp-style": (15, 300),
    "openapp-text": (31, 390),
    "openapp-trace": (10, 100),
    "openapp-widget": (75, 480),
    "openapp-widgets": (40, 2400),
}

# A share is planned a little too long, so that a runner seldom ends early. What it does not reach
# goes to the next run.
FILL = 1.1

# Some changes make a loop collect values without end (`row + 1` to `row * 1` in openapp-grid's
# `iter_tsv` does it in three tests at once). That can use up a runner's 16 GB, and GitHub then shuts
# the runner down, so each test process gets this much address space and fails beyond it.
TEST_MEMORY = 3 * 1024**3
TEST_RUNNER = f"prlimit --as={TEST_MEMORY} --core=0"

# Helpers for tests that live among the source files: a mutant there says nothing about the product.
TEST_CODE = ["**/test_support/**", "**/test_support.rs", "**/*_tests.rs"]

# Extra cargo options for a crate's tests. The tests that draw with the graphics card compile only with
# this feature; without them every mutant in that code would be missed. They run on the software
# Vulkan driver that .github/actions/setup-rust installs. The program left out is no test harness: it
# opens a window as soon as nextest asks it for its tests.
OPTIONS = {
    "openapp-paint": ("--features", "openapp-paint/__graphite-test-support",
                      "-E", "not binary(compositor_resource_churn)"),
}

# Crates whose mutants are tested with the tests that reach them before all others. That needs a record
# of every test first, which is only worth it where running all tests takes minutes. openapp-grid is
# here because it is quick: the trial run of a pull request tests this way of working with it.
PICKED = ("openapp-grid", "openapp-widgets")

# Crates with other options are tested one after another. The next ones wait for the next run when
# there are fewer minutes left than this: building and running the unchanged tests comes first.
NEXT_CRATES = 30

STATUS = {"CaughtMutant": "caught", "MissedMutant": "missed", "Timeout": "timeout", "Unviable": "unviable"}


def crate_of(name):
    return name.split("/", 2)[1]


def empty_state():
    """results: key -> [status, seconds, crate version, name], oldest first. The status "waiting" is no
    result yet: the tests that reach the mutant did not notice it, and all tests have still to run.
    crates: crate -> {"start": seconds before the first mutant, "unbuilt": files the tests never build}.
    first: crate -> the untested mutants it had when it was first planned; later ones are new code."""
    return {"results": {}, "crates": {}, "first": {}}


# ---- plan ----

def mutant_key(mutant, lines):
    """Names a mutant by its function's text and its place in it, not by its line in the file."""
    span, function = mutant["span"], mutant["function"]
    outer = function["span"] if function else span
    first, last = outer["start"]["line"], outer["end"]["line"]
    place = [span["start"]["line"] - first, span["start"]["column"], span["end"]["line"] - first, span["end"]["column"]]
    parts = [mutant["file"], function["function_name"] if function else "", "\n".join(lines[first - 1:last]),
             place, mutant["genre"], mutant["replacement"]]
    return hashlib.sha256(json.dumps(parts).encode()).hexdigest()[:20]


def own_keys(keys):
    """Number the keys that occur more than once: a file can hold the same function twice, for example
    in one module for each platform. With one key for both, only one of them would be in the plan."""
    counts, seen = Counter(keys), Counter()
    result = []
    for key in keys:
        seen[key] += 1
        result.append(f"{key}-{seen[key]}" if counts[key] > 1 else key)
    return result


def listed_mutants(crates):
    """(key, what cargo-mutants says about it) for every mutant of the source as it is now."""
    line = ["cargo", "mutants", "--list", "--json"]
    for crate in crates:
        line += ["--package", crate]
    for glob in TEST_CODE:
        line += ["--exclude", glob]
    listed = json.loads(subprocess.run(line, cwd=ROOT, stdout=subprocess.PIPE, check=True).stdout)
    texts = {}
    for path in {mutant["file"] for mutant in listed}:
        texts[path] = (ROOT / path).read_text(encoding="utf-8").split("\n")
    return zip(own_keys([mutant_key(mutant, texts[mutant["file"]]) for mutant in listed]), listed)


def list_mutants(crates):
    """crate -> {key: name}"""
    found = {crate: {} for crate in crates}
    for key, mutant in listed_mutants(crates):
        found[mutant["package"]][key] = mutant["name"]
    return found


def crate_versions(crates):
    names = [f"HEAD:crates/{crate}" for crate in crates]
    out = subprocess.run(["git", "rev-parse", *names], cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
    return dict(zip(crates, (line[:12] for line in out.stdout.split()), strict=True))


def costs(state):
    """crate -> (seconds per mutant, seconds before the first one), measured where possible."""
    seconds = defaultdict(list)
    for status, spent, _, name in state["results"].values():
        if status != "waiting":
            seconds[crate_of(name)].append(spent)
    result = {}
    for crate, (each, start) in CRATES.items():
        recent = seconds[crate][-300:]
        if len(recent) >= 20:
            each = max(1, sum(recent) / len(recent))
        result[crate] = (each, state["crates"].get(crate, {}).get("start", start))
    return result


def buildable(current, state):
    """`current` without the mutants in files that the crate's Linux tests are known never to build."""
    return {crate: {key: name for key, name in keys.items()
                    if name.split(":", 1)[0] not in state["crates"].get(crate, {}).get("unbuilt", ())}
            for crate, keys in current.items()}


def to_test(current, versions, state):
    """What to test, in order, each crate -> [key]: new and changed code, the rest of the first pass,
    and missed mutants whose crate has changed since."""
    results = {key: result for key, result in state["results"].items() if result[0] != "waiting"}
    first = {crate: set(keys) for crate, keys in state["first"].items()}
    new = {crate: [key for key in keys if key not in results and key not in first.get(crate, keys)]
           for crate, keys in current.items()}
    rest = {crate: [key for key in keys if key not in results and key in first.get(crate, keys)]
            for crate, keys in current.items()}
    again = {crate: [key for key in keys if key in results and results[key][0] == "missed"
                     and results[key][2] != versions[crate]] for crate, keys in current.items()}
    return new, rest, again


def share_out(rounds, cost, seconds, runners, salt, limit=None):
    """Fill the runners one after another: every round in turn, and in it the quickest crates first.
    Returns up to `runners` shares, crate -> [key]. `limit` is the most mutants per runner."""
    shares, used = [{}], [0.0]
    for work in rounds:
        for crate in sorted(work, key=lambda crate: (cost[crate][0], crate)):
            each, start = cost[crate]
            # A new order in every run: what is tested first is an even sample of the crate, and a
            # mutant that stops a runner does not keep the same others from being tested.
            keys = sorted(work[crate], key=lambda key: hashlib.sha256(f"{salt} {key}".encode()).digest())
            while keys:
                share, begin = shares[-1], 0 if crate in shares[-1] else start
                room = max(0, math.floor((seconds * FILL - used[-1] - begin) / each))
                if limit:
                    room = min(room, limit - sum(map(len, share.values())))
                # Starting a crate is only worth it for a fair number of mutants.
                if not share:
                    room = max(room, 1)
                elif room < 1 or (begin and room < len(keys) and room * each < begin):
                    if len(shares) == runners:
                        break
                    shares.append({})
                    used.append(0.0)
                    continue
                share.setdefault(crate, []).extend(keys[:room])
                used[-1] += begin + min(room, len(keys)) * each
                keys = keys[room:]
    return [share for share in shares if share]


def plan(args):
    state = json.loads(args.state.read_text(encoding="utf-8")) if args.state.exists() else empty_state()
    print(f"{len(state['results'])} results are known")
    crates = [args.crate] if args.crate else list(CRATES)
    current, versions = list_mutants(crates), crate_versions(crates)
    known = buildable(current, state)
    shares = share_out(to_test(known, versions, state), costs(state), args.minutes * 60, RUNNERS, args.salt, args.limit)
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "plan.json").write_text(json.dumps({
        "shares": [{crate: {current[crate][key]: key for key in keys} for crate, keys in share.items()} for share in shares],
        "waiting": [key for key, (status, _, version, name) in state["results"].items()
                    if status == "waiting" and versions.get(crate_of(name)) == version],
        "current": current, "versions": versions, "minutes": args.minutes}), encoding="utf-8")
    (args.output / "state.json").write_text(json.dumps(state), encoding="utf-8")
    for number, share in enumerate(shares):
        print(f"runner {number}: " + ", ".join(f"{len(keys)} of {crate}" for crate, keys in share.items()))
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as out:
            out.write(f"runners={json.dumps(list(range(len(shares))))}\n")
            out.write(f"picked={'+'.join(crate for crate in PICKED if any(crate in share for share in shares))}\n")
    return 0


# ---- reach ----

def reach(args):
    """Write <crate>.json.gz for every planned crate in PICKED, unless it is already there: its tests,
    and its mutants with the tests that reach them."""
    planned = json.loads(args.plan.read_text(encoding="utf-8"))
    args.output.mkdir(parents=True, exist_ok=True)
    for crate in PICKED:
        path = args.output / f"{crate}.json.gz"
        if path.exists() or not any(crate in share for share in planned["shares"]):
            continue
        with tempfile.TemporaryDirectory() as folder:
            reached_tests.record(crate, Path(folder), OPTIONS.get(crate, ()))
            keys, mutants = zip(*listed_mutants([crate]))
            found = reached_tests.match(Path(folder), mutants)
        kept = {key: {name: mutant[name] for name in ("name", "file", "function", "span", "genre", "replacement")}
                | {"reached_by": reached} for key, mutant, reached in zip(keys, mutants, found["reached"], strict=True)}
        numbers = sorted(int(reached, 16).bit_count() for reached in found["reached"])
        print(f"{crate}: {len(found['tests'])} tests; {numbers.count(0)} of {len(numbers)} mutants are reached by none, "
              f"half of them by at most {numbers[len(numbers) // 2]}", flush=True)
        with gzip.open(path, "wt", encoding="utf-8") as out:
            json.dump({"tests": found["tests"], "mutants": kept}, out)
    return 0


def read_reach(path):
    """(tests, mutants) as judge_mutants.Judge takes them."""
    with gzip.open(path, "rt", encoding="utf-8") as file:
        kept = json.load(file)
    for mutant in kept["mutants"].values():
        mutant["reached_by"] = int(mutant["reached_by"], 16)
    return kept["tests"], kept["mutants"]


# ---- run ----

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


def build(crates):
    """Build the crates' tests, which cargo-mutants needs anyway. Returns crate -> its seconds and the
    files with mutants that this never compiles: code for macOS or Windows, and code behind features
    that are off. Every mutant there would be reported as missed."""
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    found = {}
    for crate in crates:
        started = time.monotonic()
        subprocess.run(["cargo", "nextest", "run", "--no-run", "--package", crate, *OPTIONS.get(crate, ())],
                       cwd=ROOT, check=True)
        found[crate] = {"start": time.monotonic() - started}
    built = sources_read(target / "debug" / "deps")
    for crate in crates:
        files = subprocess.run(["cargo", "mutants", "--list-files", "--package", crate], cwd=ROOT,
                               stdout=subprocess.PIPE, text=True, check=True).stdout.split()
        if not built.intersection(files):
            raise RuntimeError(f"no source file of {crate} in the dep-info files of {target}")
        found[crate]["unbuilt"] = sorted(set(files) - built)
    return found


def by_options(crates):
    """The crates in lists that one cargo-mutants run can test, which has the same options for all."""
    groups = defaultdict(list)
    for crate in crates:
        groups[OPTIONS.get(crate, ())].append(crate)
    return list(groups.values())


def test_command(crates, output):
    line = ["cargo", "mutants", *(f"--cargo-arg={option}" for option in OPTIONS.get(crates[0], ()))]
    for crate in crates:
        line += ["--package", crate]
    for glob in TEST_CODE:
        line += ["--exclude", glob]
    # --iterate leaves out the mutants that skip_all_but wrote down. Shuffled, so that a time limit
    # does not always cut off the same files. Caught mutants are printed too, so the log still tells
    # the result if the runner is lost.
    return line + ["--iterate", "--shuffle", "--caught", "--unviable", "--in-place", "--test-tool", "nextest",
                   "--timeout-multiplier", "3", "--minimum-test-timeout", "60", "--output", str(output), "--", "--max-fail=1:immediate"]


def skip_all_but(names, current, output):
    """Write the list that `cargo mutants --iterate` reads: every mutant that is not in this share."""
    folder = output / "mutants.out"
    folder.mkdir(parents=True, exist_ok=True)
    skipped = [name for keys in current.values() for name in keys.values() if name not in names]
    (folder / "caught.txt").write_text("".join(f"{name}\n" for name in skipped), encoding="utf-8")


def run_for(line, seconds):
    """Run `line`; after `seconds`, interrupt it as Ctrl-C would. Returns (exit code, stopped)."""
    env = dict(os.environ, CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER=TEST_RUNNER)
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
    """({name: (status, seconds)}, seconds of the unchanged tests or None if they did not pass)."""
    path = folder / "mutants.out" / "outcomes.json"
    found, baseline = {}, None
    if path.exists():
        for outcome in json.loads(path.read_text(encoding="utf-8"))["outcomes"]:
            seconds = sum(phase["duration"] for phase in outcome["phase_results"])
            if outcome["scenario"] == "Baseline":
                baseline = seconds if outcome["summary"] == "Success" else None
            elif outcome["summary"] in STATUS:
                found[outcome["scenario"]["Mutant"]["name"]] = (STATUS[outcome["summary"]], round(seconds, 1))
    return found, baseline


def percent(counts):
    noticed = counts["caught"] + counts["timeout"]
    judged = noticed + counts["missed"]
    return f"{noticed} of {judged} ({100 * noticed / judged:.1f}%)" if judged else "-"


def folded(title, names):
    if not names:
        return []
    shown = names[:500]
    more = [f"... and {len(names) - len(shown)} more in the uploaded results"] if len(names) > len(shown) else []
    return [f"<details><summary>{title} ({len(names)})</summary>", "", "```", *shown, *more, "```", "", "</details>", ""]


def publish(lines):
    text = "\n".join(lines) + "\n"
    print(text)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as out:
            out.write(text)


def run(args):
    started = time.monotonic()
    planned = json.loads(args.plan.read_text(encoding="utf-8"))
    share, versions = planned["shares"][args.runner], planned["versions"]
    crates = list(share)
    built = build(crates)
    unbuilt = {path for crate in crates for path in built[crate]["unbuilt"]}
    print(f"not built by these tests on Linux, so skipped: {', '.join(sorted(unbuilt)) or 'nothing'}", flush=True)
    keys = {name: key for names in share.values() for name, key in names.items() if name.split(":", 1)[0] not in unbuilt}
    found, codes, broken, stopped = {}, [], [], False
    wanted = dict.fromkeys(map(crate_of, keys))
    # Without a record, cargo-mutants tests such a crate too: it needs longer, but nothing is lost.
    picked = [crate for crate in wanted if args.reach and (args.reach / f"{crate}.json.gz").exists()]
    groups = by_options(crate for crate in wanted if crate not in picked) + [[crate] for crate in picked]
    for number, group in enumerate(groups):
        left = planned["minutes"] * 60 - (time.monotonic() - started)
        if number and left < NEXT_CRATES * 60:
            stopped = True
            break
        if group[0] in picked:
            own = [key for name, key in keys.items() if crate_of(name) == group[0]]
            tests, mutants = read_reach(args.reach / f"{group[0]}.json.gz")
            judge = judge_mutants.Judge(group[0], mutants, tests, TEST_RUNNER, time.monotonic() + max(60, left))
            if ready := judge.check_unchanged():
                found |= {mutants[key]["name"]: result for key, result in judge.run(own, planned["waiting"]).items()}
                stopped = len(judge.results) < len(own) or bool(judge.waiting)
            if not ready or judge.broken:
                broken += group
            built[group[0]]["start"] += judge.full
            continue
        output = args.output / f"part-{number}"
        skip_all_but(keys, {crate: planned["current"][crate] for crate in group}, output)
        code, stopped = run_for(test_command(group, output), max(60, left))
        codes.append(code if not stopped else 0)
        outcomes, baseline = read_outcomes(output)
        found.update(outcomes)
        if baseline is None:
            broken += group
        for crate in group:
            built[crate]["start"] += (baseline or 0) / len(group)
    for crate in crates:
        built[crate]["start"] = round(built[crate]["start"], 1)
    # A name that is not in the share would be a mistake in the skip list; it must not get a result.
    results = {keys[name]: [status, seconds, versions[crate_of(name)], name]
               for name, (status, seconds) in found.items() if name in keys}
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "results.json").write_text(json.dumps({"results": results, "crates": built}), encoding="utf-8")
    counts = Counter(result[0] for result in results.values())
    lines = [f"### {', '.join(crates)}", "",
             f"Tested {len(results) - counts["waiting"]} of {len(keys)} changes"
             + (", then stopped at the time limit" if stopped else "")
             + f". The tests noticed {percent(counts)}. Only the crate's own tests ran."
             + (f" {counts['waiting']} more got past the tests that reach them and wait for a run of all tests."
                if counts["waiting"] else ""), ""]
    for title, status in (("Missed", "missed"), ("Timed out", "timeout")):
        lines += folded(title, sorted(result[3] for result in results.values() if result[0] == status))
    publish(lines)
    print(f"{(time.monotonic() - started) / 60:.0f} minutes, cargo-mutants exit {codes}")
    if broken:
        print(f"the unchanged tests did not pass, or the work stopped for another reason: {', '.join(broken)}", file=sys.stderr)
        return 1
    if len(results) != len(found):
        print("cargo-mutants tested mutants outside this runner's share", file=sys.stderr)
        return 1
    # 0: all caught, 2: some missed, 3: some timed out. Missed mutants are the result, not a failure.
    return 0 if set(codes) <= {0, 2, 3} else 1


# ---- remember ----

def merge(state, found, current):
    """Add one runner's results, newest last, and drop what belongs to code that is gone."""
    for key, result in found["results"].items():
        state["results"].pop(key, None)
        state["results"][key] = result
    state["crates"].update(found["crates"])
    for key, result in list(state["results"].items()):
        crate = crate_of(result[3])
        if crate in current:
            if key in current[crate]:
                result[3] = current[crate][key]  # the line may have moved
            else:
                del state["results"][key]
    for crate, keys in current.items():
        first = state["first"].get(crate, keys)
        state["first"][crate] = [key for key in first if key in keys and key not in state["results"]]


def remember(args):
    planned = json.loads((args.plan_folder / "plan.json").read_text(encoding="utf-8"))
    state = json.loads((args.plan_folder / "state.json").read_text(encoding="utf-8"))
    paths, before = sorted(args.results.glob("*/results.json")), len(state["results"])
    merge(state, {"results": {}, "crates": {}}, planned["current"])
    for path in paths:
        merge(state, json.loads(path.read_text(encoding="utf-8")), planned["current"])
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "state.json").write_text(json.dumps(state), encoding="utf-8")

    current, cost = buildable(planned["current"], state), costs(state)
    new, rest, again = to_test(current, planned["versions"], state)
    lines = ["### Mutation testing so far", "",
             f"{len(paths)} of {len(planned['shares'])} runners reported. {before} results were known before, "
             f"{len(state['results'])} are now. Only each crate's own tests run.", "",
             "| crate | changes | tested | noticed by the tests | missed | left | missed, to test again |",
             "| --- | --- | --- | --- | --- | --- | --- |"]
    missed, seconds = [], 0.0
    for crate, keys in current.items():
        results = [state["results"][key] for key in keys if key in state["results"] and state["results"][key][0] != "waiting"]
        counts = Counter(result[0] for result in results)
        missed += [result[3] for result in results if result[0] == "missed"]
        left = len(new[crate]) + len(rest[crate])
        seconds += left * cost[crate][0]
        lines.append(f"| {crate} | {len(keys)} | {len(results)} | {percent(counts)} | {counts['missed']} "
                     f"| {left} | {len(again[crate])} |")
    runs = math.ceil(seconds / (RUNNERS * planned["minutes"] * 60))
    lines += ["", f"About {runs} more runs until every change listed here has a result.", ""]
    publish(lines)
    (args.output / "missed.txt").write_text("".join(f"{name}\n" for name in sorted(missed)), encoding="utf-8")
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True)
    one = commands.add_parser("plan")
    one.set_defaults(do=plan)
    one.add_argument("--state", type=Path, required=True, help="the kept results, if there are any")
    one.add_argument("--output", type=Path, required=True)
    one.add_argument("--crate", choices=CRATES, help="only this crate")
    one.add_argument("--minutes", type=float, default=300, help="time for each runner, builds included")
    one.add_argument("--limit", type=int, help="the most mutants per runner")
    one.add_argument("--salt", default="", help="changes the order in which mutants are taken")
    one = commands.add_parser("reach")
    one.set_defaults(do=reach)
    one.add_argument("--plan", type=Path, required=True)
    one.add_argument("--output", type=Path, required=True)
    one = commands.add_parser("run")
    one.set_defaults(do=run)
    one.add_argument("--reach", type=Path, help="the folder that `reach` wrote")
    one.add_argument("--plan", type=Path, required=True)
    one.add_argument("--runner", type=int, required=True)
    one.add_argument("--output", type=Path, required=True)
    one = commands.add_parser("remember")
    one.set_defaults(do=remember)
    one.add_argument("--plan-folder", type=Path, required=True)
    one.add_argument("--results", type=Path, required=True, help="a folder with one folder per runner")
    one.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    return args.do(args)


if __name__ == "__main__":
    sys.exit(main())
