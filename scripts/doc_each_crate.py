#!/usr/bin/env python3
"""Document every framework library crate ON ITS OWN with warnings denied.

`cargo doc --workspace` unifies features across the whole workspace, so an
intra-doc link to an item that exists only under a feature some OTHER crate
turns on resolves there and breaks for anyone who documents the crate alone
(docs.rs builds each crate alone, with its default features). This gate runs
one `cargo doc -p <crate> --no-deps --lib` per library crate under `crates/`,
each in its own feature resolution, with `-D warnings` added to RUSTDOCFLAGS,
and exits non-zero naming every crate that does not document clean.

`$CARGO` is honoured (a slot wrapper), else `cargo` from PATH.
`--crate NAME` (repeatable) limits the run to the named crates.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent


def library_crates(cargo):
    out = subprocess.run([cargo, "metadata", "--no-deps", "--format-version", "1"], cwd=ROOT,
                         check=True, capture_output=True, text=True).stdout
    crates_dir = (ROOT / "crates").resolve()
    names = []
    for package in json.loads(out)["packages"]:
        manifest = Path(package["manifest_path"]).resolve()
        if crates_dir not in manifest.parents:
            continue
        if any(kind in ("lib", "proc-macro") for target in package["targets"] for kind in target["kind"]):
            names.append(package["name"])
    return sorted(names)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--crate", action="append", default=[], help="document only this crate (repeatable)")
    args = parser.parse_args()
    cargo = os.environ.get("CARGO", "cargo")
    crates = library_crates(cargo)
    unknown = sorted(set(args.crate) - set(crates))
    if unknown:
        print(f"[doc-each-crate] not a library crate under crates/: {', '.join(unknown)}", file=sys.stderr)
        return 2
    if args.crate:
        crates = [name for name in crates if name in args.crate]
    env = dict(os.environ)
    flags = env.get("RUSTDOCFLAGS", "").split()
    if "warnings" not in [flags[i + 1] for i, flag in enumerate(flags[:-1]) if flag == "-D"]:
        flags += ["-D", "warnings"]
    env["RUSTDOCFLAGS"] = " ".join(flags)
    failed = []
    for name in crates:
        print(f"[doc-each-crate] {name}", file=sys.stderr, flush=True)
        result = subprocess.run([cargo, "doc", "-p", name, "--no-deps", "--lib"], cwd=ROOT, env=env)
        if result.returncode != 0:
            failed.append(name)
    if failed:
        print(f"[doc-each-crate] RED: {len(failed)} of {len(crates)} crates do not document clean on their own: "
              f"{', '.join(failed)}", file=sys.stderr)
        return 1
    print(f"[doc-each-crate] GREEN: {len(crates)} crates document clean on their own", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
