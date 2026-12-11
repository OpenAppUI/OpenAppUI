#!/usr/bin/env python3
"""Run async-resource lifecycle tests without native graphics dependencies."""
import json
import sys
import subprocess
import tempfile
import tomllib
from pathlib import Path
from portable_harness import ROOT, dependency, run, value, write_project

modules = [
    "resource_ownership",
    "behav_p5_2_resource_generation_token",
    "behav_p5_2_resource_scope_disposal",
    "behav_p5_2_resource_source_tracking",
]
with tempfile.TemporaryDirectory(prefix="openapp-async-ownership-") as folder:
    project = Path(folder)
    (project / "src").mkdir()
    # Compile the actual umbrella source without its unconditional host GPU
    # dependency tables. This qualifies application wiring, not native rendering.
    umbrella = project / "umbrella"
    umbrella.mkdir()
    original = tomllib.loads((ROOT / "crates/openapp/Cargo.toml").read_text())
    umbrella_lines = ['[package]', 'name = "openapp"', 'version = "0.2.0"',
                      'edition = "2021"', '[lib]',
                      f'path = {value(str(ROOT / "crates/openapp/src/lib.rs"))}']
    for table in ["features", "dependencies"]:
        umbrella_lines.append(f"[{table}]")
        for name, spec in original[table].items():
            resolved = spec if table == "features" else dependency(spec, name, ROOT / "crates/openapp")
            umbrella_lines.append(f"{value(name)} = {value(resolved)}")
    (umbrella / "Cargo.toml").write_text("\n".join(umbrella_lines) + "\n")
    lines = ['[package]', 'name = "async-ownership-tests"', 'version = "0.1.0"',
             'edition = "2021"', '[workspace]', '[features]', 'default = ["real-executor"]', 'real-executor = []', 'net-ureq = []', '[dependencies]']
    for name, features in {
        "openapp": ["async-tokio"],
        "openapp-widget": ["__test-support"],
        "openapp-signals": ["__test-support"],
        "openapp-async": ["tokio"],
        "openapp-test-worker": [],
    }.items():
        lines.append(f'{value(name)} = {value({"path": str(umbrella if name == "openapp" else ROOT / "crates" / name), "default-features": False, "features": features})}')
    write_project(project, lines)
    (project / "src/lib.rs").write_text("\n".join(
        f'#[cfg(test)]\n#[path = {json.dumps(str(ROOT / "crates/openapp-widget/tests/behav_5" / (name + ".rs")))}]\nmod {name};'
        for name in modules
    ))
    with (project / "src/lib.rs").open("a") as source:
        for name, path in {
            "gallery": "examples/image-gallery/src/lib.rs",
            "gallery_ownership": "examples/image-gallery/tests/misc/ownership.rs",
        }.items():
            source.write(f'\n#[cfg(test)]\n#[path = {json.dumps(str(ROOT / path))}]\nmod {name};\n')
    try:
        run(project, ["cargo", "test", "--offline", "--manifest-path", str(project / "Cargo.toml"), *sys.argv[1:]])
    except subprocess.CalledProcessError as error:
        if error.stderr:
            print(error.stderr, file=sys.stderr)
        raise
