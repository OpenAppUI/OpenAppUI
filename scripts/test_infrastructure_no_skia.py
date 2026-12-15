#!/usr/bin/env python3
"""Run actual infrastructure library unit tests without rendering-only dev deps.

Uses the repository lockfile and source files. This does not qualify native Skia,
widget integration, or non-Linux backends. Source openapp-cloud/env.sh first on
the prepared cloud host. Optional arguments are passed through to cargo nextest run.
"""
from pathlib import Path
import sys
import tempfile
import tomllib
from portable_harness import ROOT, dependency, run, value, write_project

for package, features in [
    ("openapp-i18n", ["hot-reload", "__test-support"]),
    ("openapp-platform-services", ["fs-watch", "__test-support"]),
]:
    PACKAGE_ROOT = ROOT / "crates" / package
    original = tomllib.loads((PACKAGE_ROOT / "Cargo.toml").read_text())
    with tempfile.TemporaryDirectory(prefix=f"{package}-unit-") as folder:
        project = Path(folder)
        lines = ["[package]", f"name = {value(package)}", 'version = "0.1.0"',
                 'edition = "2024"', "[workspace]", "[lib]",
                 f"path = {value(str(PACKAGE_ROOT / 'src/lib.rs'))}"]
        for table in ["features", "dependencies", "dev-dependencies"]:
            lines.append(f"[{table}]")
            for name, spec in original.get(table, {}).items():
                if table == "dev-dependencies" and name not in {
                    "openapp-test-worker", "openapp-signals", "openapp-trace",
                    "openapp-env", "openapp-geo", "openapp-async", "tempfile",
                    "proptest", "log", "icu_provider_blob", "icu_decimal", "icu_locale",
                }:
                    continue
                lines.append(f"{value(name)} = {value(spec if table == 'features' else dependency(spec, name, PACKAGE_ROOT))}")
        for target, tables in original.get("target", {}).items():
            for table, entries in tables.items():
                if table != "dependencies":
                    continue
                lines.append(f"[target.{value(target)}.{table}]")
                for name, spec in entries.items():
                    lines.append(f"{value(name)} = {value(dependency(spec, name, PACKAGE_ROOT))}")
        write_project(project, lines)
        # Each test gets its own process, preserving the signals thread contract
        # even for inherited tests which don't use the shared on_main worker.
        (project / "nextest.toml").write_text('[profile.default]\ntest-threads = 5\nretries = 0\nfail-fast = false\n')
        run(project, ["cargo", "nextest", "run", "--manifest-path", str(project / "Cargo.toml"),
                        "--config-file", str(project / "nextest.toml"),
                        "--no-default-features", "--features", ",".join(features), "--lib", *sys.argv[1:]],
                       features=["--no-default-features", "--features", ",".join(features)])
