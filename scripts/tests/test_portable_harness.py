"""Boundary checks for portable test-project dependency policy."""
import subprocess
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import portable_harness as harness


class PortableHarnessTests(unittest.TestCase):
    def test_workspace_paths_and_features_keep_the_declaring_root(self):
        with patch.object(harness, "WORKSPACE", {"workspace": {"dependencies": {
            "example": {"path": "crates/example", "features": ["base"]}
        }}}):
            actual = harness.dependency({"workspace": True, "features": ["extra"],
                                         "default-features": False}, "example", Path("/elsewhere"))
        self.assertEqual(actual["path"], str(harness.ROOT / "crates/example"))
        self.assertEqual(actual["features"], ["base", "extra"])
        self.assertFalse(actual["default-features"])

    def test_dependency_drift_is_rejected(self):
        with tempfile.TemporaryDirectory() as folder:
            project = Path(folder)
            (project / "Cargo.lock").write_text('''version = 4
[[package]]
name = "unapproved-dependency"
version = "999.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
''')
            with self.assertRaisesRegex(RuntimeError, "Dependencies differ"):
                harness.validate_lock(project)

    def test_native_dependencies_are_rejected_before_tests_run(self):
        tree = subprocess.CompletedProcess([], 0, stdout="skia-bindings v0.97.2\n", stderr="")
        with patch.object(harness.subprocess, "run", return_value=tree):
            with self.assertRaisesRegex(RuntimeError, "unexpectedly enables Skia"):
                harness.verify_portable(Path("/unused"))


if __name__ == "__main__":
    unittest.main()
