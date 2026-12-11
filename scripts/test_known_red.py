#!/usr/bin/env python3
"""One fail-closed known-red self-test home; legacy entry points delegate here."""
import contextlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import devtools_gate as gate

BINARY = "openapp-devtools::p4_2"
KNOWN = f"{BINARY} module::known"
NEW = f"{BINARY} module::planted_regression"


def events(failures=(), passes=("module::green",)):
    meta = {"crate": "openapp-devtools", "test_binary": "p4_2", "kind": "test"}
    result = [{"type": "suite", "event": "started", "test_count": len(failures) + len(passes), "nextest": meta}]
    for names, status in ((passes, "ok"), (failures, "failed")):
        for name in names:
            raw = f"{BINARY}${name}"
            result.extend([{"type": "test", "event": "started", "name": raw},
                           {"type": "test", "event": status, "name": raw}])
    result.append({"type": "suite", "event": "failed" if failures else "ok",
                   "passed": len(passes), "failed": len(failures), "ignored": 0, "nextest": meta})
    return result


class GateTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="openapp gate ")
        self.addCleanup(self.tmp.cleanup)
        self.report = Path(self.tmp.name) / "report.jsonl"
        self.allowed = {KNOWN: {"reason": "Fixture feature not implemented", "card": "dr-03"}}

    def check(self, rows, code, allowed=None):
        self.report.write_text("".join(json.dumps(row) + "\n" for row in rows))
        with contextlib.redirect_stdout(io.StringIO()):
            gate.adjudicate(self.report, code, self.allowed if allowed is None else allowed)

    def test_all_green(self):
        self.check(events(), 0, {})

    def test_exact_known_red(self):
        self.check(events(("module::known",)), 100)

    def test_planted_unexpected_red_fails_then_removal_passes(self):
        with self.assertRaisesRegex(ValueError, "UNEXPECTED RED"):
            self.check(events(("module::known", "module::planted_regression")), 100)
        self.check(events(("module::known",)), 100)

    def test_same_failure_count_different_identity_fails(self):
        with self.assertRaisesRegex(ValueError, "UNEXPECTED RED"):
            self.check(events(("module::planted_regression",)), 100)

    def test_compile_runner_and_signal_errors_never_excused(self):
        for code in (101, 102, 1, 2, 4, 70, 130, -9):
            with self.subTest(code=code), self.assertRaisesRegex(ValueError, "build/runner"):
                self.check(events(("module::known",)), code)

    def test_truncated_summary_fails_even_with_success_exit(self):
        for code in (0, 100):
            with self.subTest(code=code), self.assertRaisesRegex(ValueError, "summary"):
                self.check(events()[:-1], code, {})

    def test_missing_test_result_fails(self):
        rows = events(("module::known",))
        del rows[-2]
        with self.assertRaisesRegex(ValueError, "before all started"):
            self.check(rows, 100)

    def test_summary_mismatch_fails(self):
        rows = events(("module::known",))
        rows[-1]["failed"] = 2
        with self.assertRaisesRegex(ValueError, "mismatch"):
            self.check(rows, 100)

    def test_exit_code_disagreement_fails(self):
        for rows, code in ((events(), 100), (events(("module::known",)), 0)):
            with self.subTest(code=code), self.assertRaisesRegex(ValueError, "disagrees"):
                self.check(rows, code)

    def test_duplicate_result_fails(self):
        rows = events()
        rows.insert(-1, rows[-2])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.check(rows, 0, {})

    def test_registry_entry_missing_from_run_fails(self):
        with self.assertRaisesRegex(ValueError, "NOT RUN"):
            self.check(events(), 0)

    def test_now_green_known_red_is_reported_but_passes(self):
        self.check(events(passes=("module::known",)), 0)

    def test_w708a_workspace_and_devtools_reject_the_same_malformed_record(self):
        import known_red_gate as workspace_gate
        self.report.write_text("".join(json.dumps(row) + "\n" for row in events()) + '{"type":\n')
        with self.assertRaises(ValueError):
            gate.read_report(self.report)
        with self.assertRaises(ValueError, msg="a malformed JSONL record cannot be silently discarded by the workspace gate"):
            workspace_gate.parse_jsonl(str(self.report))

    def test_malformed_json_fails(self):
        self.report.write_text('{"type":')
        with self.assertRaises(ValueError):
            gate.read_report(self.report)

    def test_registry_requires_reasons_and_exact_unique_ids(self):
        for rows in ([{"id": KNOWN}],
                     [{"id": KNOWN, "reason": "why", "card": "dr-03"}] * 2,
                     [{"id": "openapp-devtools::* *", "reason": "why", "card": "dr-03"}]):
            self.report.write_text("[devtools]\n" + "".join("# " + row.get("card", "") + "\n# " + row.get("reason", "") + "\n" + row["id"] + "\n" for row in rows))
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                gate.registry(self.report)

    def test_clippy_is_part_of_the_verdict(self):
        with contextlib.redirect_stdout(io.StringIO()):
            gate.clippy_verdict(0)
        for code in (1, 101, -9):
            with self.subTest(code=code), self.assertRaisesRegex(ValueError, "clippy exited"):
                gate.clippy_verdict(code)

    def test_release_symbol_gate_is_part_of_the_verdict(self):
        with contextlib.redirect_stdout(io.StringIO()):
            gate.release_symbol_verdict(0)
        for code in (1, 2, -9):
            with self.subTest(code=code), self.assertRaisesRegex(ValueError, "release symbol"):
                gate.release_symbol_verdict(code)

    def test_report_mode_requires_the_step_exits_and_honours_them(self):
        registry = Path(self.tmp.name) / "registry.txt"
        registry.write_text("[devtools]\n")
        self.report.write_text("".join(json.dumps(row) + "\n" for row in events()))
        base = [sys.executable, str(gate.HERE / "devtools_gate.py"), "--registry", str(registry),
                "--report", str(self.report), "--exit-code", "0"]
        clippy, release = "--clippy-exit-code", "--release-symbol-exit-code"
        for extra, expected in (([], 2), ([clippy, "0"], 2), ([release, "0"], 2),
                                ([clippy, "101", release, "0"], 1),
                                ([clippy, "0", release, "1"], 1),
                                ([clippy, "0", release, "0"], 0)):
            run = subprocess.run(base + extra, capture_output=True, text=True)
            with self.subTest(extra=extra):
                self.assertEqual(run.returncode, expected, run.stdout + run.stderr)

    def test_actual_runner_with_mock_cargo_propagates_verdict(self):
        root = Path(self.tmp.name)
        mock = root / "cargo"
        # Stub writes machine output and captures argv so filtering or accidental
        # cargo-test fallback cannot turn the gate into an incomplete run.
        mock_body = '''import json, os, sys
from pathlib import Path
with open(os.environ["MOCK_ARGS"], "a") as log:
    log.write(json.dumps(sys.argv[1:]) + "\\n")
if sys.argv[1] == "clippy":
    sys.exit(int(os.environ["MOCK_CLIPPY"]))
if sys.argv[1] == "metadata":
    print(json.dumps({"target_directory": os.environ["MOCK_DIR"]}))
    sys.exit(0)
if sys.argv[1] == "build":
    # Model the actual per-package artifacts: clock is checked directly and
    # through the umbrella before the original DevTools worlds.
    package = sys.argv[sys.argv.index("-p") + 1]
    members = ["openapp_clock"] if package == "openapp-clock" else ["openapp_devtools"]
    if package == "openapp":
        members.append("openapp_clock")
    for member in members:
        if member == "openapp_clock":
            mode = os.environ.get("MOCK_CLOCK_MODE", "normal")
            on = ("__test-support" in sys.argv and mode != "empty") or mode == "leak"
            value = "clock-on" if on else "clock-off"
        else:
            on = "devtools" in sys.argv or os.environ.get("MOCK_LEAK") == "1"
            value = "on" if on else "off"
        rlib = Path(os.environ["MOCK_DIR"]) / (member + "-" + value + ".rlib")
        rlib.write_text(value)
        print(json.dumps({"reason": "compiler-artifact", "target": {"name": member},
                          "filenames": [str(rlib)]}))
    sys.exit(0)
print(Path(os.environ["MOCK_REPORT"]).read_text(), end="")
sys.exit(int(os.environ["MOCK_EXIT"]))
'''
        if os.name == "nt":
            # Windows-port Wave 0 (dev-04): no shebang execution on Windows; a
            # `cargo.cmd` on PATH (resolved via PATHEXT) forwards to the mock.
            (root / "cargo.py").write_text(mock_body)
            mock = root / "cargo.cmd"
            mock.write_text(f'@"{sys.executable}" "%~dp0cargo.py" %*\r\n', encoding="utf-8", newline="")
        else:
            mock.write_text(f"#!{sys.executable}\n" + mock_body)
            mock.chmod(0o755)
        nm = root / "mock-nm"
        nm_body = '''import sys
from pathlib import Path
value = Path(sys.argv[1]).read_text()
if value == "on":
    print("0000000000000000 T _RNvCs0_16openapp_devtools5inner")
if value == "clock-on":
    print("0000000000000000 T _RNvCs0_13openapp_clock11clock_scope")
'''
        if os.name == "nt":
            (root / "mock-nm.py").write_text(nm_body, encoding="utf-8")
            nm = root / "mock-nm.cmd"
            nm.write_text(f'@"{sys.executable}" "%~dp0mock-nm.py" %*\r\n', encoding="utf-8", newline="")
        else:
            nm.write_text(f"#!{sys.executable}\n" + nm_body)
            nm.chmod(0o755)
        registry = root / "registry.txt"
        registry.write_text("[devtools]\n")
        env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"],
                   MOCK_REPORT=str(self.report), MOCK_ARGS=str(root / "args"), TMPDIR=str(root),
                   MOCK_DIR=str(root), NM=str(nm), CARGO=str(mock), PYTHONIOENCODING="utf-8")
        for rows, code, clippy, leak, clock, expected in (
                (events(), 0, 0, "0", "normal", 0),
                (events(("module::planted_regression",)), 100, 0, "0", "normal", 1),
                (events(), 101, 0, "0", "normal", 1), (events(), 0, 101, "0", "normal", 1),
                (events(), 0, 0, "1", "normal", 1),
                (events(), 0, 0, "0", "leak", 1),
                (events(), 0, 0, "0", "empty", 1),
                (events(), 0, 0, "0", "normal", 0)):
            self.report.write_text("".join(json.dumps(row) + "\n" for row in rows))
            (root / "args").write_text("")
            run = subprocess.run([sys.executable, str(gate.HERE / "devtools_gate.py"),
                                  "--registry", str(registry)],
                                 env=dict(env, MOCK_EXIT=str(code), MOCK_CLIPPY=str(clippy),
                                          MOCK_LEAK=leak, MOCK_CLOCK_MODE=clock),
                                 capture_output=True, text=True)
            self.assertEqual(run.returncode, expected, run.stdout + run.stderr)
        calls = [json.loads(line) for line in (root / "args").read_text().splitlines()]
        nextest, clippy, metadata, builds = calls[0], calls[1], calls[2], calls[3:]
        self.assertEqual(metadata[0], "metadata")
        import release_symbol_gate as rsg
        gate_dir = str(root / "release-symbol-gate" / rsg.worktree_key(rsg.ROOT))
        self.assertTrue(all(b[b.index("--target-dir") + 1] == gate_dir for b in builds),
                        "every release build goes to the gate's own, per-worktree target dir")
        self.assertEqual([b[:4] for b in builds],
                         [["build", "--release", "-p", "openapp-clock"],
                          ["build", "--release", "-p", "openapp-clock"],
                          ["build", "--release", "-p", "openapp"],
                          ["build", "--release", "-p", "openapp-devtools"],
                          ["build", "--release", "-p", "openapp-devtools"],
                          ["build", "--release", "-p", "openapp"],
                          ["build", "--release", "-p", "openapp"]])
        self.assertIn("--no-default-features", builds[0])
        self.assertIn("__test-support", builds[1])
        self.assertNotIn("__test-support", builds[2])
        self.assertIn("--no-default-features", builds[3])
        self.assertIn("devtools", builds[4])
        self.assertNotIn("devtools", builds[5])
        self.assertIn("devtools", builds[6])
        self.assertEqual(nextest[:3], ["nextest", "run", "-p"])
        self.assertIn("devtools,widget-body", nextest)
        self.assertIn("--ignore-default-filter", nextest)
        # The ONE filter: the GUI-session native probes run in staff_test's
        # OPENAPP_NATIVE_E2E leg (w5-68); every other devtools test runs here.
        self.assertEqual(nextest.count("-E"), 1)
        self.assertEqual(nextest[nextest.index("-E") + 1], "not binary(native_lifecycle)")
        self.assertEqual(clippy[:3], ["clippy", "--workspace", "--all-targets"])
        self.assertIn("devtools,widget-body", clippy)
        self.assertEqual(clippy[-2:], ["-D", "warnings"])
        self.assertNotIn("--no-deps", clippy)


class ReleaseSymbolGateDirectory(unittest.TestCase):
    """w5-68: the release gate builds in ITS worktree's directory — a shared one
    let another worktree's rlib (same slot-normalized hash, relative source
    paths) pass as fresh here."""

    def test_each_worktree_gets_its_own_release_build_dir(self):
        import release_symbol_gate as rsg
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            self.assertNotEqual(rsg.worktree_key(Path(a)), rsg.worktree_key(Path(b)))
            self.assertEqual(rsg.worktree_key(Path(a)), rsg.worktree_key(Path(a)))


class SharedTranscriptTests(unittest.TestCase):
    def setUp(self):
        import known_red
        self.core = known_red
        self.tmp = tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        self.path = Path(self.tmp.name) / "transcript.log"
        self.allowed = {KNOWN: {"reason": "fixture", "card": "w7-08a"}}

    def judge(self, text, code=100):
        self.path.write_text(text, encoding="utf-8")
        return self.core.judge(self.core.read_transcript(self.path), code, self.allowed)

    def failure(self, name=KNOWN):
        return f"FAIL [ 0.1s] (1/2) {name}\n"

    def test_human_and_jsonl_use_the_same_identity_and_verdict(self):
        text = self.failure() + "Summary [1.0s] 2 tests run: 1 passed (1 slow, 1 leaky), 1 failed, 0 skipped\n"
        self.assertEqual(self.judge(text), [])
        rows = events(("module::known",))
        self.path.write_text("".join(json.dumps(row) + "\n" for row in rows))
        self.assertEqual(self.core.judge(self.core.read_jsonl(self.path), 100, self.allowed), [])

    def test_same_count_different_identity_and_unknown_timeout_fail(self):
        for prefix in (self.failure(NEW), self.failure(NEW).replace("FAIL", "TIMEOUT")):
            with self.subTest(prefix=prefix), self.assertRaisesRegex(ValueError, "UNEXPECTED RED"):
                self.judge(prefix + "Summary [1s] 2 tests run: 1 passed, 1 failed, 0 skipped\n")

    def test_missing_malformed_duplicate_or_inconsistent_summary_fails_with_green_exit(self):
        for text in ("", "error: could not compile crate\n",
                     "Summary [1s] 2 tests run: 1 passed, 1 failed, 0 skipped\n",
                     "Summary [1s] 3 tests run: 2 passed (1 slow, 1 leaky, 1 failed, 0 skipped\n",
                     "Summary [1s] 1 tests run: 1 passed, 0 skipped\n" * 2):
            with self.subTest(text=text), self.assertRaises(ValueError):
                self.judge(text, 0)

    def test_ansi_and_clean_summary_are_parsed_in_an_ascii_locale(self):
        self.judge("\x1b[31m" + self.failure() + "\x1b[0mSummary [1s] 2 tests run: 1 passed, 1 failed, 0 skipped\n")
        self.assertEqual(self.judge("Summary [1s] 1 tests run: 1 passed, 0 skipped\n", 0), [])
        run = subprocess.run([sys.executable, "-X", "utf8=0", str(gate.HERE / "known_red_gate.py"),
                              "--exit-code", "0", "--transcript", str(self.path)],
                             env=dict(os.environ, LC_ALL="C", PYTHONCOERCECLOCALE="0"), capture_output=True)
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_build_runner_or_signal_exit_cannot_be_registered_with_exact_failures(self):
        text = self.failure() + "Summary [1s] 2 tests run: 1 passed, 1 failed, 0 skipped\n"
        for code in (1, 2, 101, 130, -9):
            with self.subTest(code=code), self.assertRaisesRegex(ValueError, "build/runner"):
                self.judge(text, code)

    def test_library_jsonl_identity_matches_the_human_binary_id(self):
        rows=events(("module::known",))
        for row in rows:
            if row["type"]=="suite":
                row["nextest"]={"crate":"openapp-devtools","test_binary":"openapp_devtools","kind":"lib"}
            else:
                row["name"]=row["name"].replace(BINARY,"openapp-devtools::openapp_devtools")
        self.path.write_text("".join(json.dumps(row)+"\n" for row in rows))
        report=self.core.read_jsonl(self.path)
        self.assertEqual(report.failed,frozenset({"openapp-devtools module::known"}),
                         "libtest-json-plus includes the library target name; the human nextest ID is the package alone")

    def test_all_checked_in_worlds_have_exact_unique_entries_with_reasons_and_closers(self):
        # Was: every world was forced to retain at least one known failure.
        # A fully repaired world has zero exceptions, but its explicit section
        # must remain and every remaining exception keeps its exact identity.
        declared = [line.strip()[1:-1] for line in self.core.REGISTRY.read_text().splitlines()
                    if line.strip().startswith("[") and line.strip().endswith("]")]
        self.assertEqual(sorted(declared), ["default", "devtools", "linux"])
        for section in declared:
            entries = self.core.registry(sections=(section,))
            for key, row in entries.items():
                self.assertEqual(self.core.identity(key), key)
                self.assertTrue(row["reason"], key); self.assertTrue(row["card"], key)
        self.assertFalse((gate.HERE / "known_red_tests_linux.txt").exists())
        self.assertFalse((gate.HERE / "devtools_known_reds.json").exists())


import known_red

META={'crate':'fixture','test_binary':'cases','kind':'test'}
def suite(status,**kw):return dict(type='suite',event=status,nextest=META,**kw)
def event(name,status):return dict(type='test',event=status,name='fixture::cases$'+name)
def fixture():
 return [suite('started',test_count=3),event('one','started'),event('one','ok'),event('manual','started'),suite('ok',passed=1,failed=0,ignored=1,filtered_out=0,measured=0),suite('started',test_count=3),event('two','started'),event('two','ok'),suite('ok',passed=1,failed=0,ignored=1,filtered_out=1,measured=0)]
def roster():return dict(expected=['fixture::cases$one','fixture::cases$two'],allowed=['fixture::cases$one','fixture::cases$two','fixture::cases$manual'],ignored=['fixture::cases$manual'])
class NativeRosterControls(unittest.TestCase):
 def parse(self,rows,reg=None):
  with tempfile.TemporaryDirectory()as tmp:
   path=Path(tmp)/'native.jsonl';path.write_text(''.join(json.dumps(row)+'\n'for row in rows));return known_red.read_jsonl(path,roster()if reg is None else reg)
 def test_split_suite_and_only_frozen_dangling_ignored_identity_are_accepted(self):
  report=self.parse(fixture());self.assertEqual((report.total,len(report.failed)),(2,0));self.assertEqual(report.results['fixture::cases manual'],'ignored');self.assertTrue(report.complete_identities)
 def test_actual_failure_remains_failed(self):
  rows=fixture();rows[2]['event']='failed';rows[4].update(event='failed',passed=0,failed=1);report=self.parse(rows);self.assertEqual(report.failed,frozenset({'fixture::cases one'}))
 def test_same_count_different_identity_fails(self):
  rows=fixture();rows[6]['name']='fixture::cases$planted';rows[7]['name']='fixture::cases$planted'
  with self.assertRaisesRegex(ValueError,'identity|frozen roster'):self.parse(rows)
 def test_unfinished_selected_case_cannot_be_promoted_to_ignored(self):
  rows=fixture();del rows[2];rows[3]['passed']=0
  with self.assertRaisesRegex(ValueError,'identities|finish'):self.parse(rows)
 def test_overlapping_suite_start_fails(self):
  rows=fixture();rows.insert(1,suite('started',test_count=3))
  with self.assertRaisesRegex(ValueError,'overlapping'):self.parse(rows)
 def test_retry_across_disjoint_suite_parts_fails(self):
  rows=fixture();rows[6]['name']='fixture::cases$one';rows[7]['name']='fixture::cases$one'
  with self.assertRaisesRegex(ValueError,'duplicate'):self.parse(rows)
 def test_ignored_summary_cannot_hide_ordinary_result(self):
  rows=fixture();rows[2]['event']='ignored'
  with self.assertRaisesRegex(ValueError,'unexpected ignored'):self.parse(rows)
 def test_missing_suite_end_fails(self):
  with self.assertRaisesRegex(ValueError,'summary'):self.parse(fixture()[:-1])
 def test_summary_count_tampering_fails(self):
  rows=fixture();rows[-1]['passed']=2
  with self.assertRaisesRegex(ValueError,'mismatch'):self.parse(rows)
 def test_duplicate_frozen_identity_fails(self):
  reg=roster();reg['expected'].append(reg['expected'][0])
  with self.assertRaisesRegex(ValueError,'duplicate'):self.parse(fixture(),reg)
 def test_slow_record_has_no_verdict_but_must_be_live(self):
  rows=fixture();rows.insert(2,event('one','slow'));self.assertEqual(self.parse(rows).total,2)
  rows=fixture();rows.insert(1,event('one','slow'))
  with self.assertRaisesRegex(ValueError,'unmatched slow'):self.parse(rows)
 def test_roster_enrollment_never_authorizes_an_unregistered_failure(self):
  rows=fixture();rows[2]['event']='failed';rows[4].update(event='failed',passed=0,failed=1)
  with self.assertRaisesRegex(ValueError,'UNEXPECTED RED'):known_red.judge(self.parse(rows),100,{})
 def test_frozen_ignored_entry_cannot_excuse_a_registered_test_not_running(self):
  with self.assertRaisesRegex(ValueError,'NOT RUN'):known_red.judge(self.parse(fixture()),0,{'fixture::cases manual':{'reason':'fixture','card':'w7-13'}},require_all=True)
 def test_worker_case_lifetime_can_span_suite_summaries_with_one_global_terminal(self):
  rows=fixture();terminal=rows.pop(2);rows[3]['passed']=0;rows.insert(6,terminal);rows[-1]['passed']=2
  self.assertEqual(self.parse(rows).total,2)
 def test_suite_count_cannot_underreport_results_plus_frozen_ignored_cases(self):
  rows=fixture();rows[0]['test_count']=1
  with self.assertRaisesRegex(ValueError,'underreports'):self.parse(rows)
 def test_original_no_roster_reader_still_rejects_ambiguous_split_report(self):
  with tempfile.TemporaryDirectory()as tmp:
   p=Path(tmp)/'old.jsonl';p.write_text(''.join(json.dumps(row)+'\n'for row in fixture()))
   with self.assertRaisesRegex(ValueError,'duplicate|mismatch'):known_red.read_jsonl(p)

class CardTests(unittest.TestCase):
    # api-h1: a public-API heat card closes a census red like a w-card does.
    def test_api_heat_cards_are_closers_and_prose_is_not(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "registry.txt"
            path.write_text("[default]\n# API heat 1 census; closer: card api-h1\nfixture::cases census::arm\n")
            self.assertEqual(known_red.registry(path)["fixture::cases census::arm"]["card"], "api-h1")
            path.write_text("[default]\n# API heat census, no card\nfixture::cases census::arm\n")
            with self.assertRaisesRegex(ValueError, "missing reason/card"):
                known_red.registry(path)


if __name__ == "__main__":
    unittest.main(verbosity=2)
