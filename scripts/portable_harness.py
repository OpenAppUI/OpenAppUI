"""Shared Cargo project, dependency and portability policy for source harnesses."""
import json
from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
WORKSPACE = tomllib.loads((ROOT / "Cargo.toml").read_text())


def value(item):
    if isinstance(item, dict):
        return "{ " + ", ".join(f"{json.dumps(k)} = {value(v)}" for k, v in item.items()) + " }"
    return json.dumps(item)


def dependency(spec, name, package_root=ROOT):
    if isinstance(spec, str):
        return spec
    spec = dict(spec)
    if spec.pop("workspace", False):
        inherited = WORKSPACE["workspace"]["dependencies"][name]
        inherited = {"version": inherited} if isinstance(inherited, str) else dict(inherited)
        features = inherited.get("features", []) + spec.pop("features", [])
        inherited.update(spec)
        if features:
            inherited["features"] = features
        spec, package_root = inherited, ROOT
    if "path" in spec:
        spec["path"] = str((package_root / spec["path"]).resolve())
    return spec


def write_project(project, lines):
    lines = list(lines) + ["[patch.crates-io]"]
    for name, spec in WORKSPACE["patch"]["crates-io"].items():
        lines.append(f"{value(name)} = {value(dependency(spec, name))}")
    (project / "Cargo.toml").write_text("\n".join(lines) + "\n")
    (project / "Cargo.lock").write_bytes((ROOT / "Cargo.lock").read_bytes())


def validate_lock(project):
    def packages(path):
        return {(p["name"], p["version"], p.get("source"))
                for p in tomllib.loads(path.read_text())["package"] if p.get("source")}
    unexpected = packages(project / "Cargo.lock") - packages(ROOT / "Cargo.lock")
    if unexpected:
        raise RuntimeError(f"Dependencies differ from repository lockfile: {sorted(unexpected)}")


def verify_portable(project, features=()):
    result = subprocess.run(["cargo", "tree", "--offline", "--manifest-path", str(project / "Cargo.toml"),
                             "--prefix", "none", "--format", "{p}", *features],
                            check=True, cwd=ROOT, capture_output=True, text=True)
    if any(line.startswith(("skia-safe ", "skia-bindings ")) for line in result.stdout.splitlines()):
        raise RuntimeError("Portable test-support unexpectedly enables Skia")
    validate_lock(project)


def run(project, command, features=()):
    verify_portable(project, features)
    try:
        subprocess.run(command, check=True, cwd=ROOT)
    finally:
        validate_lock(project)
