"""Test mutants of one crate, each with the tests that reach it first.

cargo-mutants runs every test of the crate for every mutant. Here a mutant is first tested only with
the tests that reach its place in the source (scripts/reached_tests.py says which), and only the test
programs that hold them are rebuilt. Most mutants are caught there.

One that gets through is not called missed yet: a test can depend on code that it does not run, for
example by reading the source file. It waits until there are enough others in other functions, and
then all of them are put into the source together and every test of the crate runs once. If all pass,
every one of them is missed. If some fail, the group is halved, with only the failed tests, until
each failure has its mutant.
"""
from collections import defaultdict
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parent.parent
MARK = " /* ~ changed by cargo-mutants ~ */"

# The mutants tested together with all tests. A larger group costs less for each of them, until a
# failure in almost every group has to be looked for.
GROUP = 80

# First only the tests in the few programs that hold most of them, and the quickest of those: every
# program takes seconds to link, and most mutants fall to the first tests that reach them.
FIRST_PROGRAMS, FIRST_TESTS = 2, 300

# A test that takes more seconds than this is left to the run of all tests: a few sweeps over every
# widget take minutes and reach almost everything, and one run of them can serve a whole group.
SLOW = 20

# Arguments longer than this do not fit on a command line (Linux allows 128 KiB for one).
LONGEST_FILTER = 100_000

# nextest's exit codes, and a line about a test that failed, which can also start with a signal's name.
TESTS_FAILED, NO_LIST = 100, 104
FAILURE = re.compile(r"^ +(?!PASS|SLOW|LEAK |START)[A-Z][A-Z-]* \[ *([\d.]+)s\] +(?:\([^)]*\) +)?(\S+) (\S+)$", re.M)

PASSED, FAILED, HUNG, UNBUILT = "passed", "failed", "hung", "unbuilt"


class Stopped(Exception):
    """The runner's time is up."""


# ---- the source ----

def lines_of(mutant):
    """First and last line of the function a mutant is in, or of the mutant itself."""
    span = (mutant["function"] or mutant)["span"]
    return span["start"]["line"], span["end"]["line"]


def apart(mutants, keys):
    """The first keys whose mutants are all in functions of their own, at most GROUP."""
    taken, chosen = defaultdict(list), []
    for key in keys:
        first, last = lines_of(mutants[key])
        its = taken[mutants[key]["file"]]
        if all(last < start or end < first for start, end in its):
            its.append((first, last))
            chosen.append(key)
        if len(chosen) == GROUP:
            break
    return chosen


def mutated(text, mutants):
    """`text` with all these mutants in it, and for each the lines its function has then."""
    starts, at = [0], text.find("\n")
    while at >= 0:
        starts.append(at + 1)
        at = text.find("\n", at + 1)
    places, moved, out, done = [], 0, [], 0
    for mutant in sorted(mutants, key=lambda mutant: mutant["span"]["start"]["line"]):
        start, end = (starts[mutant["span"][side]["line"] - 1] + mutant["span"][side]["column"] - 1
                      for side in ("start", "end"))
        change = mutant["replacement"] + MARK
        first, last = lines_of(mutant)
        grown = change.count("\n") - text.count("\n", start, end)
        places.append((first + moved, last + moved + grown, mutant["name"]))
        moved += grown
        out += [text[done:start], change]
        done = end
    return "".join([*out, text[done:]]), places


class Changed:
    """The source with these mutants in it, for as long as the `with` block lasts."""

    def __init__(self, mutants):
        self.by_file, self.before, self.places = defaultdict(list), {}, {}
        for mutant in mutants:
            self.by_file[mutant["file"]].append(mutant)

    def __enter__(self):
        for name, its in self.by_file.items():
            self.before[name] = (ROOT / name).read_bytes()
            text, self.places[name] = mutated(self.before[name].decode(), its)
            (ROOT / name).write_bytes(text.encode())
        return self

    def __exit__(self, *_):
        for name, data in self.before.items():
            (ROOT / name).write_bytes(data)

    def blamed(self, log):
        """The names of the mutants in whose functions the compiler reported errors."""
        found = set()
        for block in re.split(r"\n(?=error|warning)", log):
            if block.startswith("error") and (at := re.search(r"--> (\S+?):(\d+):\d+", block)):
                line = int(at[2])
                found |= {name for first, last, name in self.places.get(at[1], ()) if first <= line <= last}
        return found


# ---- the tests ----

class Judge:
    """`tests`: [[nextest's name of the program, test, seconds]]. `mutants`: key -> what cargo-mutants
    lists, and "reached_by": a number with a bit for every test, set if the test reaches the mutant."""

    def __init__(self, crate, mutants, tests, runner, deadline):
        self.crate, self.mutants, self.tests = crate, mutants, tests
        self.runner, self.deadline = runner, deadline
        self.results, self.waiting = {}, []  # key -> (status, seconds); keys that got through
        self.full = 0.0  # seconds of the run of all tests on the unchanged code
        self.broken = False  # whether something other than a mutant stopped the work
        self.seconds = {(program, test): seconds for program, test, seconds in tests}

    def patience(self, chosen):
        """Seconds until a test is stopped: one that takes three times as long as the slowest is not going to end."""
        return max(60, round(3 * max((self.seconds.get(test, 0) for test in chosen or self.seconds), default=0)))

    def command(self, patience, *arguments):
        """Run nextest; returns its exit code, output and seconds."""
        limit = f"timeout --signal=KILL {patience}"
        env = dict(os.environ, CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER=f"{limit} {self.runner}", CARGO_TERM_COLOR="never")
        started = time.monotonic()
        process = subprocess.Popen(["cargo", "nextest", "run", "--package", self.crate, *arguments], cwd=ROOT, env=env,
                                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace",
                                   start_new_session=True)
        try:
            log, _ = process.communicate(timeout=max(1, self.deadline - started))
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGINT)
            try:
                process.communicate(timeout=60)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.communicate()
            raise Stopped from None
        return process.returncode, log, time.monotonic() - started

    def test(self, chosen=None, everything=False):
        """Build and run the chosen tests [(program, test)], or all. Stops at the first failure unless
        `everything`. Returns (PASSED, FAILED, HUNG or UNBUILT, the failed tests, log)."""
        targets, only = [], []
        if chosen is not None:
            by_program = defaultdict(list)
            for program, test in chosen:
                by_program[program].append(test)
            for program in sorted(by_program):
                kind, _, name = program.partition("::")[2].rpartition("/")
                targets += [f"--{kind or 'test'}", name] if name else ["--lib"]
            only = " | ".join(f"(binary_id(={program}) & ({' | '.join(f'test(={test})' for test in tests)}))"
                              for program, tests in by_program.items())
            if len(only) > LONGEST_FILTER:  # then all tests of these programs, without those that need more patience
                slow = [f"test(={test})" for (_, test), seconds in self.seconds.items() if seconds > SLOW]
                only = f"not ({' | '.join(slow) or 'none()'})"
            only = ["-E", only]
        patience = self.patience(chosen)
        code, log, _ = self.command(patience, *targets, "--no-run")
        if code:
            return UNBUILT, set(), log
        code, log, _ = self.command(patience, *targets, *only, "--no-fail-fast" if everything else "--max-fail=1:immediate")
        if code == NO_LIST:  # a program did not even get to name its tests
            return FAILED, set(chosen or ()), log
        if code not in (0, TESTS_FAILED):
            raise RuntimeError(f"nextest ended with {code}:\n{log[-4000:]}")
        failed = {(found[2], found[3]): float(found[1]) for found in FAILURE.finditer(log)}
        if bool(code) != bool(failed):
            raise RuntimeError(f"nextest ended with {code}, but these tests failed: {failed}\n{log[-4000:]}")
        hung = any(seconds >= patience for seconds in failed.values())
        return (HUNG if hung else FAILED) if code else PASSED, set(failed), log

    def check_unchanged(self):
        """Whether all tests pass on the unchanged code; without that, no mutant can be judged."""
        started = time.monotonic()
        try:
            outcome, failed, log = self.test(everything=True)
        except (Stopped, RuntimeError) as error:
            outcome, failed, log = None, set(), str(error)
        self.full = time.monotonic() - started
        if outcome != PASSED:
            print(log[-4000:], sorted(failed), sep="\n", flush=True)
        return outcome == PASSED

    def rounds(self, key):
        """The tests that reach a mutant, but for slow ones, in the order to run them: [[(program, test)]]."""
        by_program, reached_by = defaultdict(list), self.mutants[key]["reached_by"]
        for at, (program, test, seconds) in enumerate(self.tests):
            if reached_by >> at & 1 and seconds <= SLOW:
                by_program[program].append((seconds, test))
        order = sorted(by_program, key=lambda program: (-len(by_program[program]), program))
        first = {(program, test) for program in order[:FIRST_PROGRAMS]
                 for _, test in sorted(by_program[program])[:FIRST_TESTS]}
        rest = {(program, test) for program in order for _, test in by_program[program]} - first
        return [sorted(chosen) for chosen in (first, rest) if chosen]

    def try_reaching(self, key):
        """Judge one mutant by the tests that reach it, or let it wait for the full run."""
        started, mutant = time.monotonic(), self.mutants[key]
        status = None
        with Changed([mutant]):
            for chosen in self.rounds(key):
                outcome, _, _ = self.test(chosen)
                if outcome != PASSED:
                    status = {UNBUILT: "unviable", HUNG: "timeout", FAILED: "caught"}[outcome]
                    break
        self.note(key, status, time.monotonic() - started)

    def note(self, key, status, seconds):
        seconds += self.results.pop(key, (None, 0))[1]
        if status is None:
            if key not in self.waiting:
                self.waiting.append(key)
            status = "waiting"
        self.results[key] = (status, round(seconds, 1))
        print(f"{status:9}{seconds:7.1f} s  {self.mutants[key]['name']}", flush=True)

    def try_all(self):
        """Run every test once on a group of the waiting mutants, and judge all of them."""
        group = apart(self.mutants, self.waiting)
        started = time.monotonic()
        statuses = self.judge_group(group, None)
        share = (time.monotonic() - started) / len(group)
        for key in group:
            self.waiting.remove(key)
            self.note(key, statuses[key], share)

    def judge_group(self, group, chosen):
        """key -> status, by these tests or by all. Nothing in `chosen` fails on the unchanged code."""
        statuses = {}
        while group:
            with Changed([self.mutants[key] for key in group]) as changed:
                outcome, failed, log = self.test(chosen, everything=True)
                blamed = changed.blamed(log) if outcome == UNBUILT else set()
            if outcome == PASSED:
                return statuses | dict.fromkeys(group, "missed")
            if outcome == UNBUILT:
                unviable = [key for key in group if self.mutants[key]["name"] in blamed] or group[:len(group) == 1]
                if unviable:
                    statuses |= dict.fromkeys(unviable, "unviable")
                    group = [key for key in group if key not in unviable]
                    continue
                failed = chosen
            elif len(group) == 1:
                return statuses | {group[0]: "caught"}
            failed = failed or chosen
            half = len(group) // 2
            return statuses | self.judge_group(group[:half], failed) | self.judge_group(group[half:], failed)
        return statuses

    def run(self, keys, waiting=()):
        """Judge as many mutants as there is time for; `waiting` got through in an earlier run. What
        waits for the run of all tests in the end has the status "waiting"."""
        waiting = set(waiting) | {key for key in keys if not self.mutants[key]["reached_by"]}
        reached = [key for key in keys if key not in waiting]
        self.waiting += [key for key in keys if key in waiting]
        try:
            for key in reached:
                # The last thing to do is a full run for what got through.
                if len(self.waiting) >= GROUP:
                    self.try_all()
                if time.monotonic() + 1.5 * self.full + 600 > self.deadline:
                    break
                self.try_reaching(key)
            while self.waiting and time.monotonic() + 1.5 * self.full < self.deadline:
                self.try_all()
        except Stopped:
            pass
        except RuntimeError as error:  # the results so far are right
            self.broken = True
            print(error, file=sys.stderr, flush=True)
        return self.results
