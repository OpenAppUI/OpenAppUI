#!/usr/bin/env python3
"""Self-test of scripts/nightly_mutants.py; needs no cargo."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import time
import unittest
from unittest import mock

import nightly_mutants as nightly

GRID, TEXT = "openapp-grid", "openapp-text"


def mutant(start, end, line, replacement="0"):
    return {"file": "crates/openapp-grid/src/a.rs", "genre": "FnValue", "replacement": replacement,
            "function": {"function_name": "f", "span": {"start": {"line": start, "column": 1}, "end": {"line": end, "column": 2}}},
            "span": {"start": {"line": line, "column": 5}, "end": {"line": line, "column": 9}}}


def named(crate, *keys):
    return {key: f"crates/{crate}/src/a.rs:1:1: {key}" for key in keys}


class KeyTests(unittest.TestCase):
    def test_a_moved_function_keeps_its_key_and_an_edited_one_does_not(self):
        lines = ["fn f() {", "    1234", "}"]
        key = nightly.mutant_key(mutant(1, 3, 2), lines)
        self.assertEqual(nightly.mutant_key(mutant(3, 5, 4), ["// new", "", *lines]), key)
        self.assertNotEqual(nightly.mutant_key(mutant(1, 3, 2), ["fn f() {", "    1235", "}"]), key)
        self.assertNotEqual(nightly.mutant_key(mutant(1, 3, 2, "1"), lines), key)

    def test_two_functions_with_the_same_text_have_keys_of_their_own(self):
        self.assertEqual(nightly.own_keys(["a", "b", "a", "c", "a"]), ["a-1", "b", "a-2", "c", "a-3"])


class PlanTests(unittest.TestCase):
    def test_new_code_comes_first_and_missed_mutants_wait_for_a_change_of_their_crate(self):
        current = {GRID: named(GRID, "caught", "missed", "waiting", "new")}
        state = {"results": {"caught": ["caught", 1, "v1", current[GRID]["caught"]],
                             "missed": ["missed", 1, "v1", current[GRID]["missed"]]},
                 "crates": {}, "first": {GRID: ["waiting"]}}
        self.assertEqual(nightly.to_test(current, {GRID: "v1"}, state), ({GRID: ["new"]}, {GRID: ["waiting"]}, {GRID: []}))
        self.assertEqual(nightly.to_test(current, {GRID: "v2"}, state)[2], {GRID: ["missed"]})
        empty = nightly.to_test(current, {GRID: "v1"}, nightly.empty_state())
        self.assertEqual(empty, ({GRID: []}, {GRID: list(current[GRID])}, {GRID: []}))

    def test_a_mutant_that_waits_for_all_tests_comes_first(self):
        current = {GRID: named(GRID, "waiting", "rest")}
        state = nightly.empty_state() | {"first": {GRID: ["waiting", "rest"]}}
        nightly.merge(state, {"results": {"waiting": ["waiting", 5, "v1", current[GRID]["waiting"]]}, "crates": {}}, current)
        self.assertEqual(nightly.to_test(current, {GRID: "v1"}, state), ({GRID: ["waiting"]}, {GRID: ["rest"]}, {GRID: []}))
        state["results"] |= {str(n): ["waiting", 9, "v", f"crates/{GRID}/src/a.rs:{n}"] for n in range(20)}
        self.assertEqual(nightly.costs(state), nightly.CRATES)

    def test_shares_hold_every_mutant_once_and_fit_the_time(self):
        work = {GRID: [f"g{n}" for n in range(500)], TEXT: [f"t{n}" for n in range(300)]}
        cost = {GRID: (4, 100), TEXT: (30, 400)}
        shares = nightly.share_out([work], cost, 3600, 10, "salt")
        self.assertCountEqual([key for share in shares for keys in share.values() for key in keys], work[GRID] + work[TEXT])
        for share in shares:
            seconds = sum(cost[crate][1] + len(keys) * cost[crate][0] for crate, keys in share.items())
            self.assertLessEqual(seconds, 3600 * nightly.FILL)
        self.assertNotEqual(shares, nightly.share_out([work], cost, 3600, 10, "other salt"))

    def test_there_are_never_more_shares_than_runners(self):
        work = {GRID: [f"g{n}" for n in range(5000)], TEXT: [f"t{n}" for n in range(5000)]}
        shares = nightly.share_out([work], {GRID: (4, 100), TEXT: (30, 400)}, 600, 3, "")
        self.assertEqual(len(shares), 3)
        limited = nightly.share_out([work], {GRID: (4, 100), TEXT: (30, 400)}, 600, 3, "", limit=2)
        self.assertEqual([sum(map(len, share.values())) for share in limited], [2, 2, 2])

    def test_a_crate_slower_than_a_whole_run_still_gets_one_mutant(self):
        self.assertEqual(nightly.share_out([{GRID: ["a", "b"]}], {GRID: (900, 900)}, 600, 5, ""),
                         [{GRID: [key]} for key in sorted("ab", key=lambda key: nightly.hashlib.sha256(f" {key}".encode()).digest())])

    def test_measured_times_replace_the_starting_values(self):
        state = nightly.empty_state()
        state["results"] = {str(n): ["caught", 9, "v", f"crates/{GRID}/src/a.rs:{n}"] for n in range(20)}
        state["crates"] = {GRID: {"start": 77, "unbuilt": []}}
        self.assertEqual(nightly.costs(state)[GRID], (9, 77))
        self.assertEqual(nightly.costs(nightly.empty_state()), nightly.CRATES)

    def test_every_listed_crate_exists(self):
        for crate in nightly.CRATES:
            self.assertTrue((nightly.ROOT / "crates" / crate / "Cargo.toml").is_file(), crate)


class ReachTests(unittest.TestCase):
    def test_a_planned_crate_is_recorded_once(self):
        listed = [("k1", mutant(1, 3, 2) | {"name": "a", "package": GRID}), ("k2", mutant(1, 3, 2) | {"name": "b", "package": GRID})]
        with tempfile.TemporaryDirectory() as folder:
            plan = Path(folder) / "plan.json"
            plan.write_text(json.dumps({"shares": [{TEXT: {}}, {GRID: {}}]}))
            with (mock.patch.object(nightly.reached_tests, "record") as record,
                  mock.patch.object(nightly.reached_tests, "match", return_value={"tests": [["g", "t", 1]], "reached": ["0", "1"]}),
                  mock.patch.object(nightly, "listed_mutants", return_value=listed), contextlib.redirect_stdout(io.StringIO())):
                for _ in range(2):
                    self.assertEqual(nightly.main(["reach", "--plan", str(plan), "--output", folder]), 0)
            self.assertEqual([call.args[0] for call in record.call_args_list], [GRID])
            tests, mutants = nightly.read_reach(Path(folder) / f"{GRID}.json.gz")
        self.assertEqual(tests, [["g", "t", 1]])
        self.assertEqual({key: (one["name"], one["reached_by"]) for key, one in mutants.items()}, {"k1": ("a", 0), "k2": ("b", 1)})


class RunTests(unittest.TestCase):
    def test_crates_with_other_options_get_a_run_of_their_own(self):
        groups = nightly.by_options([GRID, "openapp-paint", TEXT])
        self.assertEqual(groups, [[GRID, TEXT], ["openapp-paint"]])
        self.assertIn("--cargo-arg=openapp-paint/__graphite-test-support", nightly.test_command(groups[1], Path("out")))
        self.assertFalse([part for part in nightly.test_command(groups[0], Path("out")) if "graphite" in part])

    def test_the_sources_a_build_read_come_from_its_dep_info(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "a.d").write_text(f"{root}/liba.rmeta: src/a.rs {root}/src/b\\ c.rs /registry/x.rs\n\n"
                                      f"{root}/src/a.rs:\n")
            self.assertEqual(nightly.sources_read(root, root), {"src/a.rs", "src/b c.rs"})

    def test_outcomes_need_a_passing_baseline(self):
        def outcome(scenario, summary):
            return {"scenario": scenario, "summary": summary, "phase_results": [{"duration": 1.5}, {"duration": 2}]}

        with tempfile.TemporaryDirectory() as folder:
            self.assertEqual(nightly.read_outcomes(Path(folder)), ({}, None))
            path = Path(folder) / "mutants.out/outcomes.json"
            path.parent.mkdir()
            path.write_text(json.dumps({"outcomes": [outcome("Baseline", "Success"),
                                                     outcome({"Mutant": {"name": "a"}}, "MissedMutant")]}))
            self.assertEqual(nightly.read_outcomes(Path(folder)), ({"a": ("missed", 3.5)}, 3.5))
            path.write_text(json.dumps({"outcomes": [outcome("Baseline", "Failure")]}))
            self.assertEqual(nightly.read_outcomes(Path(folder)), ({}, None))

    def test_the_time_limit_interrupts_the_command(self):
        started = time.monotonic()
        code, stopped = nightly.run_for([sys.executable, "-c", "import time; time.sleep(60)"], 0.5)
        self.assertTrue(stopped)
        self.assertNotEqual(code, 0)
        self.assertLess(time.monotonic() - started, 30)
        self.assertEqual(nightly.run_for([sys.executable, "-c", "raise SystemExit(2)"], 30), (2, False))

    @unittest.skipUnless(sys.platform == "linux", "prlimit is a Linux tool")
    def test_a_test_that_collects_without_end_fails(self):
        script = ("import os, subprocess, sys; runner = os.environ['CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER'];"
                  "sys.exit(subprocess.run([*runner.split(), sys.executable, '-c', 'bytearray(7 * 1024**3)'],"
                  "stderr=subprocess.DEVNULL).returncode)")
        self.assertEqual(nightly.run_for([sys.executable, "-c", script], 30), (1, False))


class RememberTests(unittest.TestCase):
    def test_results_are_added_and_those_of_deleted_code_dropped(self):
        state = nightly.empty_state()
        state["results"] = {"gone": ["caught", 1, "v1", f"crates/{GRID}/src/a.rs:1:1: gone"],
                            "other": ["caught", 1, "v1", f"crates/{TEXT}/src/a.rs:1:1: other"]}
        current = {GRID: named(GRID, "tested", "waiting")}
        nightly.merge(state, {"results": {"tested": ["missed", 2, "v2", current[GRID]["tested"]]},
                              "crates": {GRID: {"start": 5, "unbuilt": []}}}, current)
        self.assertEqual(set(state["results"]), {"other", "tested"})
        self.assertEqual(state["first"], {GRID: ["waiting"]})
        # A mutant that turns up later is new code, not part of the first pass.
        current[GRID] |= named(GRID, "new")
        nightly.merge(state, {"results": {}, "crates": {}}, current)
        self.assertEqual(nightly.to_test(current, {GRID: "v2"}, state)[:2], ({GRID: ["new"]}, {GRID: ["waiting"]}))


if __name__ == "__main__":
    unittest.main()
