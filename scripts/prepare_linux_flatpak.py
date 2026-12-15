#!/usr/bin/env python3
"""Prepare pinned offline Flatpak sources. No SDK or build-time downloads.

Uses cargo's checksum-verified vendor tree, the same source layout consumed by
flatpak-cargo-generator, and a pre-fetched, hash-checked Vulkan Skia archive.
Run after `cargo xtask package-linux-meta --output target/linux-package`.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tarfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skia", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=Path("target/linux-flatpak"))
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    output = (root / args.output).resolve()
    output.mkdir(parents=True, exist_ok=True)
    manifest = json.loads((root / "packaging/linux/com.openapp.HelloWindow.json").read_text())
    expected = manifest["modules"][0]["sources"][1]["sha256"]
    if hashlib.file_digest(args.skia.open("rb"), "sha256").hexdigest() != expected:
        parser.error("Skia archive differs from the pinned Vulkan prebuilt")
    vendor = output / "vendor"
    result = subprocess.run(["cargo", "vendor", "--locked", "--versioned-dirs", str(vendor)], cwd=root, text=True, stdout=subprocess.PIPE, check=True)
    config = result.stdout.replace(str(vendor), "vendor") + '\n[build]\ntarget-dir = "target"\n'
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=root).decode().split("\0")
    metadata = root / "target/linux-package/usr/share"
    with tarfile.open(output / "openapp-flatpak-source.tar.gz", "w:gz") as archive:
        for filename in tracked:
            if not filename or filename == ".cargo/config.toml":
                continue
            path = root / filename
            if path.is_file():
                archive.add(path, arcname=filename, recursive=False)
        archive.add(vendor, arcname="vendor")
        config_path = output / "vendor-config.toml"
        config_path.write_text(config)
        archive.add(config_path, arcname=".cargo/config.toml")
        for folder, suffix in [("applications", "desktop"), ("metainfo", "metainfo.xml")]:
            path = metadata / folder / f"com.openapp.HelloWindow.{suffix}"
            if suffix == "desktop":
                staged = output / path.name
                staged.write_text(path.read_text().replace('Exec="/usr/bin/hello-window"', 'Exec=hello-window'))
                path = staged
            archive.add(path, arcname=f"metadata/{path.name}")
    shutil.copy2(args.skia, output / "skia-binaries.tar.gz")
    (output / "com.openapp.HelloWindow.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(output / "com.openapp.HelloWindow.json")


if __name__ == "__main__":
    main()
