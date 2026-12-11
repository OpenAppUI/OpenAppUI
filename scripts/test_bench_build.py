#!/usr/bin/env python3
"""Check source restoration and truthful exit status without compiling Cargo."""
import contextlib
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import bench_build


class BenchmarkSafety(unittest.TestCase):
    def exercise(self, fail_on_edit):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            original = b"pub fn existing() {}\r\n"
            for name in ("a.rs", "b.rs"):
                (root / name).write_bytes(original)
            code = (
                "from pathlib import Path; import sys; "
                "a=Path('a.rs').read_bytes(); b=Path('b.rs').read_bytes(); "
                "assert a==b; "
                "edited=b'__openapp_build_benchmark_probe' in a; "
                f"sys.exit(7 if edited and {fail_on_edit!r} else 0)"
            )
            with contextlib.redirect_stdout(io.StringIO()):
                rc = bench_build.measure(root, ("a.rs", "b.rs"),
                    [sys.executable, "-c", code], os.environ.copy(), root / "logs", 2)
            for name in ("a.rs", "b.rs"):
                self.assertEqual((root / name).read_bytes(), original)
            report = json.loads((root / "logs/results.json").read_text())
            return rc, report

    def test_success_restores_every_file_byte_for_byte(self):
        rc, report = self.exercise(False)
        self.assertEqual(rc, 0)
        self.assertEqual([r["phase"] for r in report["runs"]], ["prime", "edit-1", "edit-2"])

    def test_failure_restores_files_and_stops_measurement(self):
        rc, report = self.exercise(True)
        self.assertEqual(rc, 7)
        self.assertEqual(len(report["runs"]), 2)
        self.assertEqual(report["runs"][-1]["exit_code"], 7)

    def test_disconnected_progress_output_does_not_abort_builds(self):
        with mock.patch("builtins.print", side_effect=[BrokenPipeError, None, None]):
            rc, report = self.exercise(False)
        self.assertEqual(rc, 0)
        self.assertEqual(len(report["runs"]), 3)

    @unittest.skipUnless(os.name == "posix", "POSIX compiler process group")
    def test_interruption_stops_compilers_before_restoring_sources(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            original = b"pub fn existing() {}\n"
            (root / "a.rs").write_bytes(original)
            with mock.patch("bench_build.subprocess.Popen") as spawn, \
                 mock.patch("bench_build.os.killpg") as stop, \
                 contextlib.redirect_stdout(io.StringIO()):
                process = spawn.return_value.__enter__.return_value
                process.pid = 123456
                process.wait.side_effect = [0, KeyboardInterrupt, 0]
                with self.assertRaises(KeyboardInterrupt):
                    bench_build.measure(root, ("a.rs",), ["cargo"],
                        os.environ.copy(), root / "logs", 2)
                stop.assert_called_once_with(123456, bench_build.signal.SIGTERM)
            self.assertEqual((root / "a.rs").read_bytes(), original)


if __name__ == "__main__":
    unittest.main()
