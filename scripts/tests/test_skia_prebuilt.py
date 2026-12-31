"""Archive qualification metadata must survive packaging unchanged."""
import argparse
import contextlib
import io
import json
import subprocess
import tomllib
from contextlib import ExitStack
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import skia_prebuilt as prebuilt


class SkiaArchiveTests(unittest.TestCase):
    def package(self, root, definitions):
        native = root / "native"
        native.mkdir()
        for name in ("libskia.a", "bindings.rs", "LICENSE_SKIA"):
            (native / name).write_text("fixture")
        if definitions is not None:
            (native / "skia-defines.txt").write_bytes(definitions)
        key = "fixture-x86_64-unknown-linux-gnu-textlayout"
        output = (
            f"TRYING TO DOWNLOAD AND INSTALL SKIA BINARIES: 0.97.2/{key}\n"
            "cargo:rustc-link-lib=static=skia\n"
            f"cargo:rustc-link-search=native={native}\n"
        )
        args = argparse.Namespace(
            features="binary-cache,textlayout", work=str(root / "work"),
            out=str(root / "dist"), skia_safe="0.97.2",
            target="x86_64-unknown-linux-gnu", binaries_url=None, predicted_key="",
        )
        with ExitStack() as stack:
            stack.enter_context(patch.object(prebuilt, "make_probe_crate", return_value=root))
            self.build = stack.enter_context(patch.object(prebuilt, "cargo_build"))
            stack.enter_context(patch.object(
                prebuilt, "build_script_output", return_value=(output, root / "output")))
            prebuilt.cmd_build(args)
        return root / "dist" / f"skia-binaries-{key}.tar.gz"

    def test_preserves_exact_native_definitions(self):
        with tempfile.TemporaryDirectory() as folder:
            definitions = b"-DSK_RELEASE\n-DSK_SUPPORT_GPU=1\n"
            archive = self.package(Path(folder), definitions)
            with tarfile.open(archive) as tar:
                self.assertEqual(
                    tar.extractfile("skia-binaries/skia-defines.txt").read(), definitions)

    def test_skia_is_built_optimized(self):
        # skia-bindings passes the probe's OPT_LEVEL to Skia as -O<n>, after GN's -O3.
        with tempfile.TemporaryDirectory() as folder:
            self.package(Path(folder), b"-DSK_RELEASE\n")
            env = self.build.call_args.args[3]
            self.assertEqual(env["CARGO_PROFILE_DEV_OPT_LEVEL"], "3")

    def test_rejects_archive_without_native_definitions(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            with self.assertRaises(SystemExit):
                self.package(root, None)
            self.assertEqual(list((root / "dist").glob("*.tar.gz")), [])

    def test_qualification_probe_uses_real_patched_bindings(self):
        with tempfile.TemporaryDirectory() as folder:
            crate = prebuilt.make_probe_crate(Path(folder), "0.97.2", ["binary-cache", "textlayout"], qualified=True)
            manifest = tomllib.loads((crate / "Cargo.toml").read_text())
            self.assertEqual(set(manifest["patch"]["crates-io"]), {"skia-safe", "skia-bindings"})
            source = (crate / "src/main.rs").read_text()
            self.assertIn("layout_with_first_line_indent", source)
            self.assertIn("paint_lines", source)
            self.assertIn("assert!(paragraph.max_intrinsic_width() > 0.0)", source)

    def test_plan_rebuilds_unqualified_assets_and_includes_cpu_key(self):
        args = argparse.Namespace(targets="x86_64-unknown-linux-gnu", repo="owner/repo", force=False)
        gpu = "skia-binaries-fixture-x86_64-unknown-linux-gnu-textlayout-vulkan.tar.gz"
        cpu = "skia-binaries-fixture-x86_64-unknown-linux-gnu-textlayout.tar.gz"
        with patch.object(prebuilt, "lock_version", return_value="0.97.2"), \
             patch.object(prebuilt, "vcs_half_hash", return_value="fixture"), \
             patch.object(prebuilt, "resolved_features", return_value=["binary-cache", "textlayout", "vulkan"]), \
             patch.object(prebuilt, "release_assets", return_value={gpu, cpu}):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                prebuilt.cmd_plan(args)
            rows = json.loads(output.getvalue())["matrix"]["include"]
            self.assertEqual({row["variant"] for row in rows}, {"textlayout", "textlayout-vulkan"})
            with patch.object(prebuilt, "release_assets", return_value={gpu, cpu, gpu + prebuilt.QUALIFICATION_SUFFIX, cpu + prebuilt.QUALIFICATION_SUFFIX}):
                output = io.StringIO()
                with contextlib.redirect_stdout(output):
                    prebuilt.cmd_plan(args)
                self.assertFalse(json.loads(output.getvalue())["any"])

    def test_metadata_rejects_guessed_or_malformed_definitions(self):
        with tempfile.TemporaryDirectory() as folder:
            archive = self.package(Path(folder), b"SK_RELEASE\n")
            with self.assertRaises(SystemExit):
                prebuilt.archive_metadata(archive, "x86_64-unknown-linux-gnu")

    def test_verify_marks_only_successful_patched_smoke(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            archive = self.package(root, b"-DSK_RELEASE\n")
            args = argparse.Namespace(archive=str(archive), features="binary-cache,textlayout",
                                      work=str(root / "verify"), skia_safe="0.97.2", target="x86_64-unknown-linux-gnu")
            with patch.object(prebuilt, "cargo_build") as build, \
                 patch.object(prebuilt, "build_script_output", return_value=("DOWNLOAD AND INSTALL SUCCEEDED", root / "output")), \
                 patch.object(prebuilt, "host_triple", return_value=args.target), \
                 patch.object(prebuilt, "run", return_value=subprocess.CompletedProcess([], 1)):
                with self.assertRaises(SystemExit):
                    prebuilt.cmd_verify(args)
                self.assertFalse(Path(str(archive) + prebuilt.QUALIFICATION_SUFFIX).exists())
            with patch.object(prebuilt, "cargo_build") as build, \
                 patch.object(prebuilt, "build_script_output", return_value=("DOWNLOAD AND INSTALL SUCCEEDED", root / "output")), \
                 patch.object(prebuilt, "host_triple", return_value=args.target), \
                 patch.object(prebuilt, "run", return_value=subprocess.CompletedProcess([], 0)):
                prebuilt.cmd_verify(args)
                metadata = json.loads(Path(str(archive) + prebuilt.QUALIFICATION_SUFFIX).read_text())
                self.assertEqual(metadata["qualification"], "openapp-patched-paragraph-v1")
                self.assertEqual(metadata["archive_sha256"], prebuilt.hashlib.sha256(archive.read_bytes()).hexdigest())
                probe = build.call_args.args[0]
                self.assertIn("patch.crates-io", (probe / "Cargo.toml").read_text())

    def test_fetch_rejects_archive_with_mismatched_qualification(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            archive = self.package(root, b"-DSK_RELEASE\n")
            metadata = prebuilt.archive_metadata(archive, "x86_64-unknown-linux-gnu")
            metadata.update(qualification="openapp-patched-paragraph-v1", archive_sha256="wrong")
            Path(str(archive) + prebuilt.QUALIFICATION_SUFFIX).write_text(json.dumps(metadata))
            args = argparse.Namespace(tag="test", target="x86_64-unknown-linux-gnu", dest=str(archive.parent), repo="owner/repo", github_env=False)
            downloaded = [archive.name, archive.name + prebuilt.QUALIFICATION_SUFFIX]
            with patch.object(prebuilt, "download_release_assets", return_value=downloaded), \
                 patch.object(prebuilt, "lock_version", return_value="0.97.2"):
                with self.assertRaises(SystemExit):
                    prebuilt.cmd_fetch(args)


class FetchTests(unittest.TestCase):
    """`fetch` downloads release assets over plain HTTPS with no login."""

    class Response:
        def __init__(self, body):
            self.body, self.at = body, 0

        def read(self, size=-1):
            chunk = self.body[self.at:] if size < 0 else self.body[self.at:self.at + size]
            self.at += len(chunk)
            return chunk

        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

    def serve(self, requests):
        release = {"assets": [
            {"name": "skia-binaries-k-x86_64-unknown-linux-gnu-textlayout.tar.gz", "url": "https://api/a1"},
            {"name": "skia-binaries-k-aarch64-apple-darwin-textlayout.tar.gz", "url": "https://api/a2"},
        ]}

        def urlopen(req, timeout):
            requests.append(req)
            if req.full_url.endswith("/releases/tags/skia-binaries-0.97.2"):
                return self.Response(prebuilt.json.dumps(release).encode())
            return self.Response(b"archive:" + req.full_url.encode())
        return urlopen

    def test_downloads_matching_assets_without_credentials(self):
        requests = []
        with tempfile.TemporaryDirectory() as folder, ExitStack() as stack:
            stack.enter_context(patch.dict(prebuilt.os.environ, {}, clear=False))
            prebuilt.os.environ.pop("GH_TOKEN", None)
            prebuilt.os.environ.pop("GITHUB_TOKEN", None)
            stack.enter_context(patch.object(prebuilt.urllib.request, "urlopen", self.serve(requests)))
            got = prebuilt.download_release_assets(
                prebuilt.RELEASE_REPO, "skia-binaries-0.97.2",
                prebuilt.re.compile(r"skia-binaries-.*-x86_64-unknown-linux-gnu.*\.tar\.gz"), Path(folder))
            self.assertEqual(got, ["skia-binaries-k-x86_64-unknown-linux-gnu-textlayout.tar.gz"])
            self.assertEqual((Path(folder) / got[0]).read_bytes(), b"archive:https://api/a1")
            self.assertEqual(sorted(p.name for p in Path(folder).iterdir()), got)
        self.assertEqual(requests[0].full_url,
                         f"https://api.github.com/repos/{prebuilt.RELEASE_REPO}/releases/tags/skia-binaries-0.97.2")
        self.assertTrue(all(not r.has_header("Authorization") and not r.unredirected_hdrs for r in requests))

    def test_a_token_reaches_the_api_host_only(self):
        requests = []
        with tempfile.TemporaryDirectory() as folder, ExitStack() as stack:
            stack.enter_context(patch.dict(prebuilt.os.environ, {"GH_TOKEN": "t0ken"}))
            stack.enter_context(patch.object(prebuilt.urllib.request, "urlopen", self.serve(requests)))
            prebuilt.download_release_assets(
                "fork/repo", "skia-binaries-0.97.2", prebuilt.re.compile(r".*darwin.*"), Path(folder))
        self.assertTrue(requests)
        for req in requests:
            # Unredirected: a redirect to the asset storage does not carry it.
            self.assertEqual(req.unredirected_hdrs.get("Authorization"), "Bearer t0ken")
            self.assertFalse("Authorization" in req.headers)

    def test_a_missing_release_is_a_named_error(self):
        def urlopen(req, timeout):
            raise prebuilt.urllib.error.HTTPError(req.full_url, 404, "Not Found", None, None)
        with tempfile.TemporaryDirectory() as folder, \
                patch.object(prebuilt.urllib.request, "urlopen", urlopen), \
                patch("sys.stderr") as stderr, self.assertRaises(SystemExit):
            prebuilt.download_release_assets("a/b", "skia-binaries-0.0.0", prebuilt.re.compile(".*"), Path(folder))
        self.assertIn("release skia-binaries-0.0.0 not found in a/b", "".join(
            call.args[0] for call in stderr.write.call_args_list))


if __name__ == "__main__":
    unittest.main()
