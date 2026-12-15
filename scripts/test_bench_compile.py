"""Exercise source restoration and inventory checks without compiling Rust."""

import contextlib
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import bench_compile as bench


class CompileBenchmarkTests(unittest.TestCase):
    def scenario(self, fail_phase=None, baseline=False, overlap=False):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        source_path = "crates/openapp-widget/src/runtime.rs" if overlap else "crates/example/src/lib.rs"
        source = root / source_path
        source.parent.mkdir(parents=True)
        source.write_text("pub fn value() -> u32 { 2 }\n")
        if overlap:
            source.write_text(source.read_text() + "\n// scope context\n\npub fn shared() -> u32 { 4 }\n")
        fixture = root / "edit.patch"
        fixture.write_text(
            f"diff --git a/{source_path} b/{source_path}\n"
            f"--- a/{source_path}\n+++ b/{source_path}\n"
            "@@ -1 +1 @@\n-pub fn value() -> u32 { 1 }\n+pub fn value() -> u32 { 2 }\n"
        )
        if overlap:
            fixture.write_text(fixture.read_text().replace("@@ -1 +1 @@", "@@ -1,3 +1,3 @@") +
                               " \n // scope context\n")
        if baseline:
            (root / "Cargo.toml").write_text("codegen-units=256\n")
            optimization = root / "scripts/fixtures/test-compile-optimization.patch"
            optimization.parent.mkdir(parents=True)
            optimization.write_text(
                "diff --git a/Cargo.toml b/Cargo.toml\n"
                "--- a/Cargo.toml\n+++ b/Cargo.toml\n"
                "@@ -1 +1 @@\n-codegen-units=16\n+codegen-units=256\n"
            )
            if overlap:
                optimization.write_text(optimization.read_text() +
                    f"diff --git a/{source_path} b/{source_path}\n"
                    f"--- a/{source_path}\n+++ b/{source_path}\n"
                    "@@ -3,3 +3,3 @@\n // scope context\n \n"
                    "-pub fn shared() -> u32 { 3 }\n+pub fn shared() -> u32 { 4 }\n")
        target = root / "target/cargo-timings"
        target.mkdir(parents=True)
        (target / "cargo-timing.html").write_text("timing report")
        calls = []

        def run(command, log=None):
            if command[0] == "git" and command[1] == "apply":
                return subprocess.check_output(command, cwd=root, text=True)
            if command[:2] == ["git", "rev-parse"]:
                return "revision\n"
            if command[0] == "rustc":
                return "rustc 1.96.1\n"
            if log:
                if baseline:
                    self.assertEqual((root / "Cargo.toml").read_text(), "codegen-units=16\n")
                log.write_text("compiler output")
                calls.append(log.stem)
                if log.stem == "warm":
                    self.assertIn("{ 1 }", source.read_text())
                else:
                    self.assertIn("{ 2 }", source.read_text())
                self.assertIn("--workspace", command)
                self.assertIn("--no-run", command)
                if log.stem == fail_phase:
                    raise RuntimeError("compile failed")
                return 10.0
            if command[1] == "metadata":
                return json.dumps({"target_directory": str(root / "target")})
            if command[1:3] == ["nextest", "list"]:
                return json.dumps({"rust-suites": {"id": {
                    "package-name": "example", "binary-name": "suite", "testcases": {
                        "runs": {"ignored": False}, "ignored": {"ignored": True},
                    },
                }}})
            raise AssertionError(command)

        arguments = ["bench_compile.py", "--label", "test", "--output", str(root / "out"),
                     "--patch", str(fixture)]
        if baseline:
            arguments.append("--baseline")
        with patch.object(bench, "ROOT", root), patch.object(bench, "run", run), \
                patch("sys.argv", arguments), contextlib.redirect_stdout(io.StringIO()):
            if fail_phase:
                with self.assertRaisesRegex(RuntimeError, "compile failed"):
                    bench.main()
            else:
                bench.main()
        self.assertEqual(source.read_text(), "pub fn value() -> u32 { 2 }\n" +
                         ("\n// scope context\n\npub fn shared() -> u32 { 4 }\n" if overlap else ""))
        if baseline:
            self.assertEqual((root / "Cargo.toml").read_text(), "codegen-units=256\n")
        return root, calls

    def test_replays_real_edit_and_records_all_tests(self):
        root, calls = self.scenario()
        self.assertEqual(calls, ["warm", "compile"])
        report = json.loads((root / "out/report.json").read_text())
        self.assertEqual(report["inventory"]["tests"], 2)
        self.assertEqual(report["inventory"]["binaries"], 1)

    def test_failed_warm_build_restores_source(self):
        self.scenario("warm")

    def test_failed_measured_build_keeps_original_source(self):
        self.scenario("compile")

    def test_baseline_restores_both_optimization_and_workload_after_warm_failure(self):
        self.scenario("warm", baseline=True)

    def test_baseline_restores_optimized_source_after_success(self):
        self.scenario(baseline=True)

    def test_baseline_replays_and_restores_overlapping_fixture_files(self):
        self.scenario(baseline=True, overlap=True)

    def test_failed_warm_restores_overlapping_fixture_files(self):
        self.scenario("warm", baseline=True, overlap=True)

    def test_inventory_permits_added_regressions_but_rejects_lost_tests(self):
        def listing(cases):
            return {"rust-suites": {"id": {"package-name": "example", "binary-name": "suite",
                                          "testcases": {name: {"ignored": ignored}
                                                        for name, ignored in cases}}}}
        before = listing([("original", False), ("ignored", True)])
        after = listing([("original", False), ("ignored", True), ("new_regression", False)])
        self.assertEqual(bench.additional_tests(before, after),
                         [("example", "suite", "new_regression", False)])
        with self.assertRaisesRegex(RuntimeError, "lost 1 original tests"):
            bench.additional_tests(before, listing([("original", False)]))

    def test_rejects_environment_override_that_would_hide_profile_experiment(self):
        arguments = ["bench_compile.py", "--label", "test", "--output", "unused",
                     "--config", "profile.test.incremental=true"]
        with patch("sys.argv", arguments), patch.dict(os.environ, {"CARGO_INCREMENTAL": "0"}), \
                contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as error:
                bench.main()
        self.assertEqual(error.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
