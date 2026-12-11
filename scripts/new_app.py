#!/usr/bin/env python3
"""Generate a standalone app pinned to one OpenApp Git revision, including its patches."""
import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def generate(destination, name, app_id, revision, repository="https://github.com/OpenAppUI/OpenAppUI.git"):
    destination = Path(destination)
    if not re.fullmatch(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*", name):
        raise ValueError("name must be a lowercase Cargo package name")
    if not re.fullmatch(r"[A-Za-z][A-Za-z0-9-]*(?:\.[A-Za-z][A-Za-z0-9-]*)+", app_id):
        raise ValueError("app id must be a reverse-domain identifier")
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("pin an exact 40-character framework commit")
    if destination.exists():
        raise ValueError("destination already exists; no files were overwritten")
    try:
        manifest = subprocess.run(
            ["git", "show", f"{revision}:Cargo.toml"], cwd=ROOT,
            check=True, capture_output=True, text=True,
        ).stdout
    except subprocess.CalledProcessError as error:
        raise ValueError("framework revision must exist in this checkout; fetch it first") from error
    workspace = tomllib.loads(manifest)
    # The app's MSRV is the pinned revision's, read like its toolchain channel.
    rust_version = workspace.get("workspace", {}).get("package", {}).get("rust-version")
    if not isinstance(rust_version, str):
        raise ValueError("framework revision must declare workspace.package.rust-version")
    toolchain_result = subprocess.run(
        ["git", "show", f"{revision}:rust-toolchain.toml"], cwd=ROOT,
        check=False, capture_output=True, text=True,
    )
    if toolchain_result.returncode:
        raise ValueError("framework revision must include rust-toolchain.toml")
    channel = tomllib.loads(toolchain_result.stdout)["toolchain"]["channel"]
    # The framework's patch roster is authoritative. No separately maintained list.
    patches = workspace["patch"]["crates-io"]
    for package, spec in patches.items():
        if "path" not in spec:
            raise ValueError(f"unsupported framework patch source for {package}")
    dep = '{ git = ' + json.dumps(repository) + ', rev = ' + json.dumps(revision) + ' }'
    lines = ['[package]', f'name = {json.dumps(name)}', 'version = "0.1.0"',
             'edition = "2024"', f'rust-version = {json.dumps(rust_version)}', 'publish = false',
             'authors = ["Application Developer"]',
             'description = "Desktop application built with OpenApp."',
             '[workspace]', '[dependencies]', f'openapp = {dep}',
             '[features]', 'devtools = ["openapp/devtools"]',
             'hot-reload = ["openapp/hot-reload"]', '[patch.crates-io]']
    lines += [f'{json.dumps(package)} = {dep}' for package in patches]
    lines += ['[package.metadata.packager]', f'identifier = {json.dumps(app_id)}',
              f'product-name = {json.dumps(name)}',
              'before-packaging-command = "cargo build --release"']
    # Dependency workspace profiles do not propagate to an independent app.
    # Carry the selected revision's release policy, rather than a second copy.
    release = workspace.get("profile", {}).get("release", {})
    if release:
        lines += ['[profile.release]']
        for key in ("opt-level", "lto", "codegen-units", "strip"):
            if key in release:
                lines.append(f'{key} = {json.dumps(release[key])}')
    destination.mkdir(parents=True)
    try:
        shutil.copytree(ROOT / "templates/desktop", destination, dirs_exist_ok=True)
        (destination / "Cargo.toml").write_text("\n".join(lines) + "\n")
        (destination / "rust-toolchain.toml").write_text(
            f'[toolchain]\nchannel = {json.dumps(channel)}\nprofile = "minimal"\n')
        source = (destination / "src/main.rs").read_text().replace('"APP_ID"', json.dumps(app_id)).replace('"APP_NAME"', json.dumps(name))
        (destination / "src/main.rs").write_text(source)
    except BaseException:
        shutil.rmtree(destination)
        raise
    return destination


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--name", required=True)
    parser.add_argument("--app-id", required=True)
    parser.add_argument("--revision", required=True, help="published framework commit; never a moving branch")
    parser.add_argument("--repository", default="https://github.com/OpenAppUI/OpenAppUI.git")
    args = parser.parse_args()
    try:
        result = generate(args.destination, args.name, args.app_id, args.revision, args.repository)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    print(result.resolve())


if __name__ == "__main__":
    main()
