#!/usr/bin/env python3
"""Self-test of scripts/judge_mutants.py, with tests that only look at the text of the source; needs no cargo."""
import contextlib
import io
from pathlib import Path
import sys
import tempfile
import time
import unittest
from unittest import mock

import judge_mutants as judging

FILE = "src/a.rs"
SOURCE = "".join(f"fn f{number}() {{\n    a{number} + b\n}}\n" for number in range(8))
UNIT, OTHER = ("c", "unit"), ("c::other", "reads_the_source")


def mutant(number, replacement, reached_by=0):
    first = 3 * number + 1
    text = f"a{number} + b"
    return {"name": f"{number} {replacement}", "file": FILE, "genre": "FnValue", "replacement": replacement, "reached_by": reached_by,
            "function": {"function_name": "f", "span": {"start": {"line": first, "column": 1}, "end": {"line": first + 2, "column": 2}}},
            "span": {"start": {"line": first + 1, "column": 5}, "end": {"line": first + 1, "column": 5 + len(text)}}}


class ReadingJudge(judging.Judge):
    """The program does not build with `broken` in the source, and a test fails if its word is there."""
    words = {UNIT: "wrong", OTHER: "unlike"}

    def __init__(self, mutants):
        super().__init__("c", mutants, [[*UNIT, 1], [*OTHER, 2]], "", time.monotonic() + 1000)
        self.runs = []

    def test(self, chosen=None, everything=False):
        text = (judging.ROOT / FILE).read_text()
        self.runs.append((chosen, text.count(judging.MARK)))
        if "broken" in text:
            line = text[:text.index("broken")].count("\n") + 1
            return judging.UNBUILT, set(), f"warning: x\n --> {FILE}:1:1\nerror[E1]: y\n  --> {FILE}:{line}:5\n"
        failed = {test for test in chosen or self.words if self.words[test] in text}
        return (judging.FAILED if failed else judging.PASSED), failed, ""


class JudgeTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / FILE
        self.path.parent.mkdir()
        self.path.write_text(SOURCE)
        root = mock.patch.object(judging, "ROOT", Path(folder.name))
        root.start()
        self.addCleanup(root.stop)

    def judge(self, mutants, waiting=()):
        judge = ReadingJudge(mutants)
        with contextlib.redirect_stdout(io.StringIO()):
            results = judge.run(list(mutants), waiting)
        self.assertEqual(self.path.read_text(), SOURCE)
        return judge, {key: status for key, (status, _) in results.items()}

    def test_reached_mutants_are_tried_alone_and_the_rest_together(self):
        judge, found = self.judge({"caught": mutant(0, "wrong", 1), "unviable": mutant(1, "broken", 1), "through": mutant(2, "fine", 1),
                                   "unreached": mutant(3, "fine"), "two\nlines": mutant(4, "fine\n    fine")})
        self.assertEqual(found, {"caught": "caught", "unviable": "unviable", "through": "missed", "unreached": "missed",
                                 "two\nlines": "missed"})
        self.assertEqual(judge.runs, [([UNIT], 1)] * 3 + [(None, 3)])

    def test_a_mutant_that_only_a_test_that_does_not_reach_it_notices_is_caught(self):
        mutants = {str(number): mutant(number, "fine") for number in range(8)}
        mutants["5"] = mutant(5, "unlike", 1)
        judge, found = self.judge(mutants)
        self.assertEqual(found, {str(number): "caught" if number == 5 else "missed" for number in range(8)})
        # After the one run of all tests, only the test that failed runs again.
        self.assertEqual([chosen for chosen, _ in judge.runs], [[UNIT], None] + [{OTHER}] * (len(judge.runs) - 2))

    def test_mutants_that_do_not_build_leave_their_group(self):
        mutants = {str(number): mutant(number, "broken\n" if number in (2, 5) else "fine") for number in range(8)}
        self.assertEqual(self.judge(mutants)[1], {key: "unviable" if key in "25" else "missed" for key in mutants})

    def test_mutants_of_one_function_are_not_tested_together(self):
        judge, found = self.judge({"a": mutant(0, "fine"), "b": mutant(0, "unlike"), "c": mutant(1, "fine")})
        self.assertEqual(found, {"a": "missed", "b": "caught", "c": "missed"})
        self.assertEqual([count for _, count in judge.runs], [2, 1])

    def test_a_mutant_that_waited_since_an_earlier_run_is_not_tried_alone_again(self):
        judge, found = self.judge({"a": mutant(0, "fine", 3)}, waiting=["a", "of another runner"])
        self.assertEqual((found, judge.runs), ({"a": "missed"}, [(None, 1)]))

    def test_without_time_for_all_tests_what_got_through_waits(self):
        judge = ReadingJudge({"a": mutant(0, "fine", 1), "b": mutant(1, "wrong", 1)})
        judge.full = 400
        judge.deadline = time.monotonic() + 1300

        def slow(chosen=None, everything=False, test=judge.test):
            judge.deadline -= 800  # as if this had taken so long
            return test(chosen, everything)

        with mock.patch.object(judge, "test", slow), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual({key: status for key, (status, _) in judge.run(["a", "b"]).items()}, {"a": "waiting"})

    def test_the_first_round_takes_few_programs(self):
        tests = [[f"c::p{number % 4}", f"t{number}", number] for number in range(11)]
        judge = judging.Judge("c", {"a": mutant(0, "", 2**11 - 1)}, tests, "", 0)
        first, rest = judge.rounds("a")
        self.assertEqual({program for program, _ in first}, {"c::p0", "c::p1"})
        self.assertEqual({program for program, _ in rest}, {"c::p2", "c::p3"})
        self.assertEqual(len(first) + len(rest), 11)
        self.assertEqual((judge.patience(first), judge.patience(None)), (60, 60))

    def test_slow_tests_are_left_to_the_run_of_all_tests(self):
        tests = [["c", "quick", 1], ["c", "slow", 100]]
        judge = judging.Judge("c", {"a": mutant(0, "", 3), "b": mutant(1, "", 2)}, tests, "", 0)
        self.assertEqual((judge.rounds("a"), judge.rounds("b")), ([[("c", "quick")]], []))
        self.assertEqual((judge.patience([("c", "quick")]), judge.patience(None)), (60, 300))


class CommandTests(unittest.TestCase):
    def judge(self, script, seconds=60):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        cargo = Path(folder.name) / "cargo"
        cargo.write_text(f"#!{sys.executable}\nimport sys, time\n{script}")
        cargo.chmod(0o755)
        path = mock.patch.dict(judging.os.environ, PATH=f"{folder.name}:{judging.os.environ['PATH']}")
        path.start()
        self.addCleanup(path.stop)
        return judging.Judge("c", {}, [], "", time.monotonic() + seconds)

    def test_failed_tests_are_read_from_nextest(self):
        judge = self.judge("""if "--no-run" in sys.argv: sys.exit()
print('''        PASS [   0.008s] (1/5) c::misc a::passes
        SLOW [> 60.000s] (───) c::misc a::slow
        FAIL [   0.010s] (2/5) c::misc a::fails
     SIGKILL [   0.010s] ( 3/5) c hangs
     Summary [   0.020s] 3/5 tests run: 1 passed, 2 failed, 0 skipped
        FAIL [   0.010s] (2/5) c::misc a::fails''')
sys.exit(100)""")
        self.assertEqual(judge.test()[:2], (judging.FAILED, {("c::misc", "a::fails"), ("c", "hangs")}))
        with mock.patch.object(judge, "patience", lambda _: 0.01):
            self.assertEqual(judge.test()[0], judging.HUNG)

    def test_too_many_chosen_tests_become_whole_programs_without_the_slow_tests(self):
        judge = self.judge("if '--no-run' not in sys.argv: print(sys.argv); sys.exit(100 if 'x' * 9 in str(sys.argv) else 0)")
        judge.seconds = {("c", "slow"): 100, ("c", "x"): 1}
        outcome, _, log = judge.test([("c", f"{number}{'x' * 100}") for number in range(1000)])
        self.assertEqual(outcome, judging.PASSED)
        self.assertIn("'--lib', '-E', 'not (test(=slow))'", log)

    def test_a_program_that_cannot_list_its_tests_has_failed(self):
        judge = self.judge("sys.exit(0 if '--no-run' in sys.argv else 104)")
        self.assertEqual(judge.test([("c", "x")])[:2], (judging.FAILED, {("c", "x")}))

    def test_only_programs_with_chosen_tests_are_built(self):
        judge = self.judge("print(sys.argv); sys.exit(101)")
        outcome, _, log = judge.test([("c", "x"), ("c::misc", "y"), ("c::bin/tool", "z")])
        self.assertEqual(outcome, judging.UNBUILT)
        self.assertIn("'--lib', '--bin', 'tool', '--test', 'misc', '--no-run'", log)

    def test_an_unknown_end_of_nextest_is_an_error_and_the_time_limit_stops_it(self):
        judge = self.judge("sys.exit(0 if '--no-run' in sys.argv else 4)")
        with self.assertRaises(RuntimeError):
            judge.test()
        with mock.patch.object(judge, "try_reaching", lambda _: judge.test()), contextlib.redirect_stderr(io.StringIO()):
            judge.mutants = {"a": mutant(0, "fine", 1)}
            judge.deadline += 1000
            self.assertEqual((judge.run(["a"]), judge.broken), ({}, True))
        with self.assertRaises(judging.Stopped):
            self.judge("time.sleep(60)", seconds=0.5).test()


if __name__ == "__main__":
    unittest.main()
