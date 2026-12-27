#!/usr/bin/env python3
"""Self-test of scripts/nightly_mutants.py; needs no cargo."""
from collections import Counter
import datetime
import json
from pathlib import Path
import re
import sys
import tempfile
import time
import unittest

import nightly_mutants as nightly


class NightlyMutantsTests(unittest.TestCase):
    def test_a_runner_covers_its_crates_in_consecutive_runs(self):
        first = datetime.date(2027, 1, 1)
        for runner in range(len(nightly.RUNNERS)):
            slices = nightly.slices(runner)
            seen = [nightly.tonight(first + datetime.timedelta(days=run // nightly.PARTS), run % nightly.PARTS + 1, runner)
                    for run in range(len(slices))]
            self.assertCountEqual(seen, slices)

    def test_the_workflow_starts_every_runner(self):
        workflow = (nightly.ROOT / ".github/workflows/mutants.yml").read_text(encoding="utf-8")
        starts = [datetime.datetime(2027, 1, 1, int(hour), int(minute))
                  for minute, hour in re.findall(r'- cron: "(\d+) (\d+) \* \* \*"', workflow)]
        self.assertEqual([nightly.part_at(start) for start in starts], [1, 2])
        self.assertIn(f"runner: {list(range(len(nightly.RUNNERS)))}", workflow)

    def test_every_listed_crate_exists_once(self):
        crates = [crate for runner in nightly.RUNNERS for group, _ in runner for crate in group]
        self.assertEqual(len(crates), len(set(crates)))
        for crate in crates:
            self.assertTrue((nightly.ROOT / "crates" / crate / "Cargo.toml").is_file(), crate)

    def test_the_sources_a_build_read_come_from_its_dep_info(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "a.d").write_text(f"{root}/liba.rmeta: src/a.rs {root}/src/b\\ c.rs /registry/x.rs\n\n"
                                      f"{root}/src/a.rs:\n")
            self.assertEqual(nightly.sources_read(root, root), {"src/a.rs", "src/b c.rs"})

    def test_outcomes_are_counted_and_an_interrupted_run_is_reported(self):
        def mutant(name, summary):
            return {"scenario": {"Mutant": {"name": name}}, "summary": summary}

        with tempfile.TemporaryDirectory() as folder:
            self.assertFalse(nightly.read_outcomes(Path(folder))[3])
            (Path(folder) / "mutants.out").mkdir()
            (Path(folder) / "mutants.out/outcomes.json").write_text(json.dumps({"outcomes": [
                {"scenario": "Baseline", "summary": "Success"}, mutant("a", "CaughtMutant"),
                mutant("b", "MissedMutant"), mutant("c", "Timeout"), mutant("d", "Unviable")]}))
            counts, missed, timeouts, baseline = nightly.read_outcomes(Path(folder))
        self.assertTrue(baseline)
        self.assertEqual((missed, timeouts, sum(counts.values())), (["b"], ["c"], 4))
        text = nightly.report("grid", 10, counts, missed, timeouts, True)
        self.assertIn("**2 of 3** changes (66.7%)", text)
        self.assertIn("with 6 mutants left", text)
        self.assertNotIn("%", nightly.report("grid", 10, Counter(), [], [], True))

    def test_the_time_limit_interrupts_the_command(self):
        started = time.monotonic()
        code, stopped = nightly.run_for([sys.executable, "-c", "import time; time.sleep(60)"], 0.5)
        self.assertTrue(stopped)
        self.assertNotEqual(code, 0)
        self.assertLess(time.monotonic() - started, 30)

    @unittest.skipUnless(sys.platform == "linux", "prlimit is a Linux tool")
    def test_a_test_that_collects_without_end_fails(self):
        script = ("import os, subprocess, sys; runner = os.environ['CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER'];"
                  "sys.exit(subprocess.run([*runner.split(), sys.executable, '-c', 'bytearray(7 * 1024**3)'],"
                  "stderr=subprocess.DEVNULL).returncode)")
        self.assertEqual(nightly.run_for([sys.executable, "-c", script], 30), (1, False))

    def test_the_exit_code_is_passed_on(self):
        self.assertEqual(nightly.run_for([sys.executable, "-c", "raise SystemExit(2)"], 30), (2, False))


if __name__ == "__main__":
    unittest.main()
