#!/usr/bin/env python3
"""Publish OpenApp to crates.io: the published third-party copies, then the crates.

    python3 scripts/publish_crates.py            # list the plan, publish nothing
    python3 scripts/publish_crates.py --publish  # publish what is not on crates.io yet

Run `cargo login` with your own crates.io token first; this script never reads,
asks for or stores a token (cargo uses the one `cargo login` saved).

1. `cargo xtask audit-publishable` must PASS. It stages the workspace with the
   published copies (`openapp-winit`, `openapp-skia-safe`, ...) as members under
   `<target>/audit-publishable/workspace`, packages every publishable crate and
   builds each from its packaged sources against registry dependencies, the
   check `cargo publish` would run. Publishing happens from that staged
   workspace, so the copies are published from the sources the audit built.
2. The publish order is the dependency order: a crate goes after every crate of
   this repository it depends on (normal and build dependencies).
3. A version crates.io already has is skipped, so an interrupted run is resumed
   by running it again. Publishing cannot be undone: crates.io only allows
   yanking a version, which hides it from new dependents.
4. crates.io limits how fast new crates are created. On a "too many requests"
   answer the script waits until the time crates.io names, then retries.

`cargo publish --no-verify` is used because step 1 just built every crate from
the identical packaged sources; cargo still waits for each crate to appear in
the index before publishing the next.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CARGO = os.environ.get("CARGO", "cargo")
USER_AGENT = "openapp-publish-script (https://github.com/OpenAppUI/OpenAppUI)"


def log(message: str) -> None:
    print(f"publish_crates: {message}", file=sys.stderr, flush=True)


def metadata(root: Path) -> dict:
    out = subprocess.run([CARGO, "metadata", "--format-version", "1", "--locked"],
                         cwd=root, capture_output=True, text=True)
    if out.returncode != 0:
        sys.stderr.write(out.stderr)
        sys.exit("publish_crates: cargo metadata failed")
    return json.loads(out.stdout)


def publish_order(meta: dict) -> list[tuple[str, str]]:
    """(name, version) of every publishable member, dependencies first."""
    by_id = {p["id"]: p for p in meta["packages"]}
    members = set(meta["workspace_members"])
    publishable = {i for i in members if by_id[i]["publish"] != []}
    deps = {i: set() for i in publishable}
    for node in meta["resolve"]["nodes"]:
        if node["id"] not in publishable:
            continue
        for dep in node["deps"]:
            shipped = any(k["kind"] != "dev" for k in dep["dep_kinds"])
            if shipped and dep["pkg"] in publishable:
                deps[node["id"]].add(dep["pkg"])
    order, done = [], set()
    while len(done) < len(publishable):
        ready = sorted((i for i in publishable - done if deps[i] <= done),
                       key=lambda i: by_id[i]["name"])
        if not ready:
            sys.exit("publish_crates: dependency cycle among publishable crates")
        for i in ready:
            order.append((by_id[i]["name"], by_id[i]["version"]))
            done.add(i)
    return order


def index_path(name: str) -> str:
    n = name.lower()
    if len(n) <= 2:
        return f"{len(n)}/{n}"
    if len(n) == 3:
        return f"3/{n[0]}/{n}"
    return f"{n[:2]}/{n[2:4]}/{n}"


def on_crates_io(name: str, version: str) -> bool:
    request = urllib.request.Request(f"https://index.crates.io/{index_path(name)}",
                                     headers={"User-Agent": USER_AGENT})
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            lines = response.read().decode().splitlines()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return False
        raise
    return any(json.loads(line).get("vers") == version for line in lines if line.strip())


def retry_after(stderr: str) -> float | None:
    """Seconds until crates.io accepts the next new crate, from its 429 message."""
    if "429" not in stderr and "Too Many Requests" not in stderr:
        return None
    found = re.search(r"try again after ([A-Za-z]{3}, \d{1,2} [A-Za-z]{3} \d{4} [\d:]{8} GMT)", stderr)
    if not found:
        return 600.0
    when = datetime.strptime(found.group(1), "%a, %d %b %Y %H:%M:%S GMT").replace(tzinfo=timezone.utc)
    return max(30.0, (when - datetime.now(timezone.utc)).total_seconds() + 30)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--publish", action="store_true", help="publish (default: list the plan only)")
    parser.add_argument("--skip-audit", action="store_true",
                        help="reuse the staged workspace of an audit-publishable PASS from this checkout")
    args = parser.parse_args()

    if not args.skip_audit:
        log("cargo xtask audit-publishable (package and verify-build everything) ...")
        if subprocess.run([CARGO, "run", "--quiet", "--locked", "--package", "xtask", "--",
                           "audit-publishable"], cwd=ROOT).returncode != 0:
            sys.exit("publish_crates: audit-publishable did not PASS; nothing published")
    target = Path(metadata(ROOT)["target_directory"])
    staged = target / "audit-publishable" / "workspace"
    if not (staged / "Cargo.toml").is_file():
        sys.exit(f"publish_crates: no staged workspace at {staged}; run without --skip-audit")

    order = publish_order(metadata(staged))
    plan = [(name, version, on_crates_io(name, version)) for name, version in order]
    for name, version, present in plan:
        log(f"{'on crates.io  ' if present else 'to publish    '}{name} {version}")
    todo = [(n, v) for n, v, present in plan if not present]
    log(f"{len(todo)} of {len(plan)} to publish")
    if not args.publish or not todo:
        return

    for name, version in todo:
        while True:
            log(f"cargo publish -p {name} ({version})")
            out = subprocess.run([CARGO, "publish", "--locked", "--no-verify", "--allow-dirty", "-p", name],
                                 cwd=staged, capture_output=True, text=True)
            sys.stderr.write(out.stderr)
            if out.returncode == 0:
                break
            if on_crates_io(name, version):
                log(f"{name} {version} is on crates.io")
                break
            wait = retry_after(out.stderr)
            if wait is None:
                sys.exit(f"publish_crates: publishing {name} failed; fix it and run again (published crates are skipped)")
            log(f"crates.io rate limit: waiting {wait / 60:.0f} min before {name}")
            time.sleep(wait)
    log("done")


if __name__ == "__main__":
    main()
