import importlib.util
from pathlib import Path
import re
import tempfile
import subprocess
import tomllib
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("new_app", Path(__file__).resolve().parents[1] / "new_app.py")
module = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(module)

REVISION = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=module.ROOT, text=True).strip()

class StarterTests(unittest.TestCase):
    def test_standalone_manifest_uses_one_revision_and_runtime_identity(self):
        with tempfile.TemporaryDirectory() as folder:
            dest = module.generate(Path(folder) / "app", "my-app", "com.example.App", REVISION)
            data = tomllib.loads((dest / "Cargo.toml").read_text())
            root = tomllib.loads((module.ROOT / "Cargo.toml").read_text())
            self.assertIn("workspace", data)
            for key in ("opt-level", "lto", "codegen-units", "strip"):
                self.assertEqual(data["profile"]["release"][key], root["profile"]["release"][key])
            toolchain = tomllib.loads((dest / "rust-toolchain.toml").read_text())
            self.assertEqual(toolchain["toolchain"]["channel"], tomllib.loads((module.ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"])
            self.assertTrue((dest / "assets/logo.svg").is_file())
            # The patched third-party crates come through openapp's own dependencies.
            self.assertNotIn("patch", data)
            self.assertNotIn("patch", root)
            dependency = data["dependencies"]["openapp"]
            self.assertEqual(dependency["rev"], REVISION)
            self.assertNotIn("path", dependency)
            self.assertEqual(data["package"]["metadata"]["packager"]["identifier"], "com.example.App")
            self.assertEqual((dest / "src/main.rs").read_text().count('"com.example.App"'), 2)
            with self.assertRaises(ValueError):
                module.generate(dest, "my-app", "com.example.App", REVISION)

    def _with_framework_manifest(self, edit):
        """Run generate() against HEAD with its Cargo.toml rewritten by `edit`."""
        real_run = subprocess.run

        def fake_run(args, *rest, **kwargs):
            result = real_run(args, *rest, **kwargs)
            if args[:2] == ["git", "show"] and args[2].endswith(":Cargo.toml"):
                result = subprocess.CompletedProcess(args, 0, edit(result.stdout), "")
            return result

        return mock.patch.object(module.subprocess, "run", fake_run)

    def test_rust_version_follows_the_pinned_revision(self):
        def raise_msrv(manifest):
            section = manifest.index("[workspace.package]")
            head, tail = manifest[:section], manifest[section:]
            return head + re.sub(r'rust-version\s*=\s*"[^"]*"', 'rust-version = "1.97"', tail, count=1)

        with tempfile.TemporaryDirectory() as folder, self._with_framework_manifest(raise_msrv):
            dest = module.generate(Path(folder) / "app", "my-app", "com.example.App", REVISION)
            data = tomllib.loads((dest / "Cargo.toml").read_text())
            self.assertEqual(data["package"]["rust-version"], "1.97")
        with tempfile.TemporaryDirectory() as folder:
            dest = module.generate(Path(folder) / "app", "my-app", "com.example.App", REVISION)
            root = tomllib.loads((module.ROOT / "Cargo.toml").read_text())
            data = tomllib.loads((dest / "Cargo.toml").read_text())
            self.assertEqual(data["package"]["rust-version"], root["workspace"]["package"]["rust-version"])

    def test_revision_without_rust_version_creates_nothing(self):
        def drop_msrv(manifest):
            section = manifest.index("[workspace.package]")
            head, tail = manifest[:section], manifest[section:]
            return head + re.sub(r'rust-version\s*=\s*"[^"]*"\n', "", tail, count=1)

        with tempfile.TemporaryDirectory() as folder, self._with_framework_manifest(drop_msrv):
            dest = Path(folder) / "app"
            with self.assertRaises(ValueError):
                module.generate(dest, "my-app", "com.example.App", REVISION)
            self.assertFalse(dest.exists())

    def test_invalid_inputs_create_nothing(self):
        with tempfile.TemporaryDirectory() as folder:
            dest = Path(folder) / "app"
            for name, app_id, revision in [("../escape", "com.example.App", REVISION), ("app", "bad\nid", REVISION), ("app", "com.example.App", "main")]:
                with self.assertRaises(ValueError):
                    module.generate(dest, name, app_id, revision)
                self.assertFalse(dest.exists())

if __name__ == '__main__':
    unittest.main()
