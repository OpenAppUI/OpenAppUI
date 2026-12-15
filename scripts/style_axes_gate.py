#!/usr/bin/env python3
"""Executable style-axes build/test selections, discovered from Cargo metadata.

The isolated umbrella and example checks intentionally run as separate commands:
workspace feature unification is not evidence that any of them builds alone.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import command_path

ROOT = Path(__file__).resolve().parent.parent
FIVE = ["openapp-style", "openapp-text", "openapp-widget", "openapp-widgets", "openapp"]


def executable(argv):
    # w5-14b datum: `$CARGO nextest` makes cargo export ITS OWN path as CARGO to
    # the nextest subcommand, so a slot wrapper in CARGO is lost for nextest's
    # build (shared-target cross-branch rmeta). Run cargo-nextest directly; it
    # reads CARGO from the environment, where the wrapper still is.
    if argv[1:2] == ["nextest"]:
        return command_path.resolve(["cargo-nextest", *argv[1:]])
    return command_path.resolve(argv)


def metadata():
    result = subprocess.run(executable(["cargo", "metadata", "--no-deps", "--format-version", "1"]),
                            cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True)
    return json.loads(result.stdout)


def examples(meta):
    members = set(meta["workspace_members"])
    return sorted(p["name"] for p in meta["packages"] if p["id"] in members
                  and Path(p["manifest_path"]).is_relative_to(ROOT / "examples"))


def commands_for(mode, example_names):
    if mode == "default-features":
        return [["cargo", "check", "-p", "openapp", "--message-format=json"],
                ["cargo", "check", "--workspace", "--exclude", "xtask", "--message-format=json"],
                *[["cargo", "check", "-p", name, "--message-format=json"] for name in example_names]]
    return [["cargo", "nextest", "run", *[arg for name in FIVE + example_names for arg in ["-p", name]]]]


def check_command(argv, members, names):
    """Fail on compiler exit or any first-party warning; retain provenance."""
    started = time.monotonic()
    print("[style-axes] " + " ".join(argv), flush=True)
    first_party, dependencies, cargo_diagnostics = [], [], []
    process = subprocess.Popen(executable(argv), cwd=ROOT, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, text=True, encoding="utf-8")
    for line in process.stdout:
        try:
            item = json.loads(line)
        except json.JSONDecodeError:
            print(line, end="", flush=True)
            if line.startswith("warning:"):
                cargo_diagnostics.append(line.rstrip())
                if any(line.startswith(f"warning: {name}@") for name in names):
                    first_party.append({"package": "cargo build-script warning", "rendered": line.rstrip()})
            continue
        if item.get("reason") != "compiler-message":
            continue
        message = item["message"]
        if message["level"] not in ("warning", "error"):
            continue
        diagnostic = {"package": item["package_id"], "level": message["level"],
                      "code": message.get("code"), "rendered": message.get("rendered", message["message"])}
        print(diagnostic["rendered"], end="", flush=True)
        if message["level"] == "warning":
            (first_party if item["package_id"] in members else dependencies).append(diagnostic)
    compiler_exit = process.wait()
    return {"argv": argv, "compiler_exit": compiler_exit,
            "exit": compiler_exit or (1 if first_party else 0),
            "first_party_warnings": first_party, "dependency_warnings": dependencies,
            "cargo_diagnostics": cargo_diagnostics, "elapsed_seconds": round(time.monotonic() - started, 3)}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["default-features", "five-plus-examples"])
    parser.add_argument("--describe", action="store_true", help="print the same command plan used by execution")
    parser.add_argument("--report", type=Path)
    args, extra = parser.parse_known_args(argv)
    if extra[:1] == ["--"]:
        extra = extra[1:]
    if args.mode == "default-features" and extra:
        parser.error("default-feature checks accept no feature/target overrides")
    meta = metadata()
    example_names = examples(meta)
    commands = commands_for(args.mode, example_names)
    commands[-1].extend(extra)
    report = {"mode": args.mode, "examples": example_names, "commands": commands, "results": []}
    if args.describe:
        print(json.dumps(report, indent=2))
        return 0
    members = set(meta["workspace_members"])
    names = [p["name"] for p in meta["packages"] if p["id"] in members]
    code = 0
    for command in commands:
        if args.mode == "default-features":
            result = check_command(command, members, names)
        else:
            started = time.monotonic()
            code = subprocess.run(executable(command), cwd=ROOT).returncode
            result = {"argv": command, "exit": code, "elapsed_seconds": round(time.monotonic() - started, 3)}
        report["results"].append(result)
        code = result["exit"]
        if code:
            break
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
    return code


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"style-axes gate could not execute: {error}", file=sys.stderr)
        sys.exit(2)
