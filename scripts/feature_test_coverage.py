#!/usr/bin/env python3
"""Match syntax-inventoried test cfgs to executable CI legs and compiler lists.

--plan performs the feature-closure audit. The default also obtains nextest's
compiler-backed inventory for a covering set of CI worlds. It never treats
--no-run, doctests, ignored tests, or unmatched nextest filters as execution.
"""
import argparse
import ast
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import style_axes_gate as house

ROOT = house.ROOT
VALUE_OPTIONS = {"-p", "--package", "--exclude", "--features", "-F", "--target", "--test", "--bin", "--example", "--bench", "-E", "--filter-expr", "--profile", "-P"}
SELECTION_OPTIONS = {"-p", "--package", "--exclude", "--features", "-F", "--target", "--test", "--bin", "--example", "--bench", "-E", "--filter-expr", "--profile", "-P", "--workspace", "--no-default-features", "--all-features", "--lib", "--tests", "--bins", "--examples", "--benches", "--all-targets", "--release", "--ignore-default-filter"}


def truth(expr, features, flags):
    if "eq" in expr:
        key, value = expr["eq"]
        return None if key == "feature" and features is None else value in features if key == "feature" else f"{key}={json.dumps(value)}" in flags
    if "flag" in expr:
        return expr["flag"] in flags
    if "not" in expr:
        value = truth(expr["not"], features, flags)
        return None if value is None else not value
    for operator in ("all", "any"):
        if operator in expr:
            values = [truth(x, features, flags) for x in expr[operator]]
            if operator == "all":
                return False if False in values else None if None in values else True
            return True if True in values else None if None in values else False
    raise ValueError(f"unknown cfg expression: {expr}")


def run_capture(argv):
    result = subprocess.run(house.executable(argv), cwd=ROOT, text=True, capture_output=True)
    if result.returncode:
        raise RuntimeError(f"command failed ({result.returncode}): {shlex.join(argv)}\n{result.stderr}")
    return result.stdout


def host_info():
    version = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    host = next(line[6:] for line in version.splitlines() if line.startswith("host: "))
    cfg = subprocess.run(["rustc", "--print", "cfg", "--target", host], capture_output=True, text=True, check=True).stdout
    return host, set(cfg.splitlines()) | {"test"}


def python_commands(path):
    node = ast.parse(path.read_text(encoding="utf-8"))
    for call in ast.walk(node):
        if not isinstance(call, ast.Call) or not isinstance(call.func, ast.Attribute):
            continue
        if not isinstance(call.func.value, ast.Name) or call.func.value.id != "subprocess" or call.func.attr != "run" or not call.args:
            continue
        arg = call.args[0]
        # Resolve only the executable path; the literal Cargo selection is
        # unchanged. This wrapper lets Windows spawn PATHEXT commands as well.
        if (isinstance(arg, ast.Call) and isinstance(arg.func, ast.Attribute)
                and isinstance(arg.func.value, ast.Name)
                and arg.func.value.id == "command_path" and arg.func.attr == "resolve"
                and len(arg.args) == 1 and not arg.keywords):
            arg = arg.args[0]
        if isinstance(arg, (ast.List, ast.Tuple)) and all(isinstance(x, ast.Constant) and isinstance(x.value, str) for x in arg.elts):
            yield [x.value for x in arg.elts]


def macos_target_commands(args):
    import importlib.util
    spec = importlib.util.spec_from_file_location("macos_test_targets", ROOT / "scripts" / "macos_test_targets.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    passthrough = [x for x in args if x != "--run"]
    return [module.run_command(pkg, s) + passthrough for pkg, s in sorted(module.selection().items())]


def expand_command(command):
    if any(x in command for x in ("${", "$(`", "$(", "`")):
        return []
    try:
        argv = shlex.split(command, comments=True)
    except ValueError:
        return []
    # The command proper ends at the first shell operator (`2>&1 | tee log`,
    # `| Tee-Object`, `&& ...`): what follows is plumbing, not cargo arguments.
    for index, token in enumerate(argv):
        if token in ("|", "||", "&&", ";") or re.fullmatch(r"\d*>&?\d*|\d*>>?", token):
            argv = argv[:index]
            break
    # An Xvfb wrapper (`xvfb-run -a -s "-screen 0 ..." cargo ...`, the Linux
    # full-suite leg) runs the same cargo command under a virtual display.
    if argv[:1] == ["xvfb-run"]:
        index = 1
        while index < len(argv) and argv[index] != "cargo":
            index += 2 if argv[index] in ("-s", "--server-args", "-n", "--server-num", "-f", "--auth-file", "-e", "--error-file", "-p", "--xauth-protocol") else 1
        argv = argv[index:]
    if not argv:
        return []
    if argv[0] == "cargo":
        return [argv]
    if argv[0] in ("python", "python3") and len(argv) > 1 and argv[1].startswith("scripts/"):
        path = ROOT / argv[1]
        if path.name == "macos_test_targets.py":
            # The macOS `test` job's selector builds its commands at run time
            # (per-package `cargo nextest run -p P [--lib] --test T...`), which
            # the subprocess-literal scan below cannot see; ask it directly.
            return macos_target_commands(argv[2:]) if "--run" in argv[2:] else []
        if path.name == "style_axes_gate.py" and len(argv) > 2 and "--describe" not in argv:
            return house.commands_for(argv[2], house.examples(house.metadata()))
        return list(python_commands(path))
    if argv[0] in ("bash", "sh") and len(argv) > 1 and argv[1].startswith("scripts/"):
        return [argv for line in (ROOT / argv[1]).read_text(encoding="utf-8").replace("\\\n", " ").splitlines()
                for argv in expand_command(line.strip())]
    return []


def ci_legs(host):
    wanted = None if host is None else "macos" if "apple" in host else "windows" if "windows" in host else "ubuntu"
    result = []
    for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
        lines = path.read_text(encoding="utf-8").splitlines(); job = None; runner = None; in_jobs = False; index = 0
        while index < len(lines):
            line = lines[index]
            if line == "jobs:": in_jobs = True
            match = re.match(r"^  ([\w-]+):\s*$", line)
            if in_jobs and match: job = match[1]; runner = None
            match = re.match(r"^    runs-on:\s*(.+)", line)
            if match: runner = match[1].strip("\"'")
            match = re.match(r"^\s+run:\s*(.*)", line)
            if not match or not runner or wanted is not None and not runner.startswith(wanted):
                index += 1; continue
            body = match[1]
            if body in ("|", ">", "|-", ">-"):
                indent = len(line) - len(line.lstrip()); block = []; index += 1
                while index < len(lines) and (not lines[index].strip() or len(lines[index]) - len(lines[index].lstrip()) > indent):
                    block.append(lines[index].strip()); index += 1
                body = "\n".join(block)
            else: index += 1
            for command in body.replace("\\\n", " ").splitlines():
                for argv in expand_command(command.strip()):
                    if argv[:3] != ["cargo", "nextest", "run"] and argv[:2] != ["cargo", "test"]: continue
                    if "--no-run" in argv or "--doc" in argv: continue
                    key = hashlib.sha256(json.dumps(argv).encode()).hexdigest()[:12]
                    result.append({"id": key, "argv": argv, "workflow": str(path.relative_to(ROOT)), "job": job, "runner": runner})
    return list({leg["id"]: leg for leg in result}.values())


def options(argv):
    start = 3 if argv[:3] == ["cargo", "nextest", "run"] else 2
    result = {}; positional = []; index = start
    while index < len(argv):
        token = argv[index]
        if token == "--":
            positional.extend(x for x in argv[index + 1:] if not x.startswith("-"))
            if "--ignored" in argv[index + 1:]: result["run-ignored"] = ["only"]
            if "--include-ignored" in argv[index + 1:]: result["run-ignored"] = ["all"]
            break
        if token == "--run-ignored": result["run-ignored"] = [argv[index + 1]]; index += 2; continue
        if token in VALUE_OPTIONS:
            result.setdefault(token, []).append(argv[index + 1]); index += 2; continue
        if token in SELECTION_OPTIONS: result[token] = []
        elif not token.startswith("-") and argv[1] == "test": positional.append(token)
        index += 1
    result["test-name"] = positional
    return result


def selected_packages(opts, meta):
    by_id = {p["id"]: p["name"] for p in meta["packages"]}
    if "--workspace" in opts: chosen = {by_id[x] for x in meta["workspace_members"]}
    elif "-p" in opts or "--package" in opts:
        import fnmatch
        patterns = opts.get("-p", []) + opts.get("--package", [])
        chosen = {p["name"] for p in meta["packages"] if any(fnmatch.fnmatchcase(p["name"], pattern) for pattern in patterns)}
    else: chosen = {by_id[x] for x in meta.get("workspace_default_members", meta["workspace_members"])}
    return chosen - set(opts.get("--exclude", []))


def target_selected(site, opts):
    kinds = site["target_kind"]
    explicit = any(k in opts for k in ("--lib", "--test", "--tests", "--bin", "--bins", "--example", "--examples", "--bench", "--benches"))
    if not explicit or "--all-targets" in opts: return True
    if "--lib" in opts and any(k in kinds for k in ("lib", "proc-macro")): return True
    import fnmatch
    for kind in ("test", "bin", "example", "bench"):
        if kind in kinds and (f"--{kind}s" in opts or any(fnmatch.fnmatchcase(site["target"], p) for p in opts.get(f"--{kind}", []))): return True
    return False


def feature_world(leg, meta, host, flags):
    opts = options(leg["argv"])
    args = ["cargo", "tree"]
    for option in ("--workspace", "--no-default-features", "--all-features", "-p", "--package", "--exclude", "--features", "-F", "--target"):
        if option in opts:
            if opts[option]:
                for value in opts[option]: args.extend([option, value])
            else: args.append(option)
    if "--target" not in opts: args.extend(["--target", host])
    args.extend(["-e", "normal,dev", "--prefix", "none", "-f", "{p}|{f}"])
    features = {}
    for line in run_capture(args).splitlines():
        match = re.match(r"^(\S+) v[^|]+\|([^ ]*)", line)
        if match: features.setdefault(match[1], set()).update(x for x in match[2].split(",") if x)
    world = dict(leg, options=opts, packages=sorted(selected_packages(opts, meta)), features={k: sorted(v) for k, v in features.items()})
    world["flags"] = sorted(flags - ({"debug_assertions"} if "--release" in opts else set()))
    return world


def candidate(site, world):
    opts = world["options"]
    if site["package"] not in world["packages"] or not target_selected(site, opts): return False
    features = set(world["features"].get(site["package"], [])); flags = set(world["flags"])
    if not truth(site["requires"], features, flags): return False
    ignored = truth(site["ignored_when"], features, flags)
    mode = opts.get("run-ignored", ["default"])[0]
    if site["kind"] == "function" and (ignored and mode == "default" or not ignored and mode == "only"): return False
    return all(value in site["test"] for value in opts["test-name"])


def plan(inventory, all_platforms=False):
    meta = house.metadata(); host, flags = host_info()
    worlds = []
    for leg in ci_legs(None if all_platforms else host):
        if not all_platforms or leg["runner"].startswith("macos") and "apple" in host or leg["runner"].startswith("windows") and "windows" in host:
            targets = [host]
        elif leg["runner"].startswith("windows"):
            # ci.yml specifies this hosted runner's MSVC host. This is a
            # candidate plan; the compiler audit below always uses its real host.
            targets = ["x86_64-pc-windows-msvc"]
        elif leg["runner"].startswith("macos"):
            # Both supported desktop architectures are considered for static
            # eligibility. Actual-host compiler reports are the final authority.
            targets = ["aarch64-apple-darwin", "x86_64-apple-darwin"]
        else:
            targets = ["x86_64-unknown-linux-gnu"]
        for target in targets:
            if target == host: target_flags = flags
            else:
                cfg = subprocess.run(["rustc", "--print", "cfg", "--target", target], capture_output=True, text=True, check=True).stdout
                target_flags = set(cfg.splitlines()) | {"test"}
            worlds.append(feature_world(leg, meta, target, target_flags))
    sites = inventory["sites"] if all_platforms else [site for site in inventory["sites"] if truth(site["requires"], None, flags) is not False]
    missing = [site for site in sites if not any(candidate(site, world) for world in worlds)]
    revision = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
    return {"host": host, "revision": revision, "inventory_sites": inventory["sites"], "sites": sites,
            "other_platform_sites": len(inventory["sites"]) - len(sites), "worlds": worlds, "uncovered": missing}


def site_id(site):
    return json.dumps(site, sort_keys=True, separators=(",", ":"))


def aggregate(reports):
    if not reports or len({r["revision"] for r in reports}) != 1:
        raise ValueError("compiler reports must exist and describe the same revision")
    universe = {site_id(site): site for report in reports for site in report["inventory_sites"]}
    covered = set()
    for report in reports:
        if "compiler_evidence" not in report:
            raise ValueError("a command plan is not compiler evidence")
        for evidence in report["compiler_evidence"]:
            covered.update(site_id(report["sites"][i]) for i in evidence["covered_sites"])
    return {"revision": reports[0]["revision"], "hosts": [r["host"] for r in reports],
            "source_sites": len(universe), "covered_sites": len(covered),
            "uncovered": [universe[key] for key in sorted(universe.keys() - covered)]}


def list_command(world, sites=None):
    args = ["cargo", "nextest", "list"]
    for option, values in world["options"].items():
        if option not in SELECTION_OPTIONS: continue
        if values:
            for value in values: args.extend([option, value])
        else: args.append(option)
    # Keep the CI package/feature closure intact, but compile only targets
    # containing the still-unproved cfg sites. Selecting fewer packages would
    # change feature unification and would not represent the CI world.
    target_options = {"--lib", "--test", "--tests", "--bin", "--bins", "--example", "--examples", "--bench", "--benches", "--all-targets"}
    if sites and not target_options.intersection(world["options"]):
        targets = set()
        for site in sites:
            kind = site["target_kind"][0]
            if kind in ("lib", "proc-macro"): targets.add(("--lib", ""))
            elif kind in ("test", "bin", "example", "bench"): targets.add((f"--{kind}", site["target"]))
        for option, value in sorted(targets):
            args.append(option)
            if value: args.append(value)
    if world["options"]["test-name"]:
        args.extend(["-E", " & ".join(f"test(/{re.escape(name)}/)" for name in world["options"]["test-name"])])
    return args + ["--message-format", "json"]


def compiled_match(site, world, listing):
    for suite in listing["rust-suites"].values():
        if suite["package-name"] != site["package"] or suite["binary-name"] != site["target"] or suite["status"] != "listed": continue
        cases = suite["testcases"]
        for name, case in cases.items():
            if site["kind"] != "target" and name != site["test"] and not (site["kind"] == "generated-module" and name.startswith(site["test"])): continue
            if case["filter-match"]["status"] != "matches": continue
            mode = world["options"].get("run-ignored", ["default"])[0]
            if case["ignored"] and mode == "default" or not case["ignored"] and mode == "only": continue
            return True
    return False


def verify(report, destination):
    destination.mkdir(parents=True, exist_ok=True)
    pending = set(range(len(report["sites"]))); remaining = report["worlds"].copy(); evidence = []
    while pending and remaining:
        world = max(remaining, key=lambda w: sum(candidate(report["sites"][i], w) for i in pending))
        remaining.remove(world)
        eligible = [i for i in pending if candidate(report["sites"][i], world)]
        if not eligible: break
        argv = list_command(world, [report["sites"][i] for i in eligible])
        print("[feature inventory] " + shlex.join(argv), file=sys.stderr, flush=True)
        raw = run_capture(argv); listing = json.loads(raw)
        (destination / f"{world['id']}.json").write_text(raw, encoding="utf-8", newline="\n")
        covered = []
        for i in eligible:
            match = compiled_match(report["sites"][i], world, listing)
            if match:
                pending.remove(i); covered.append(i)
        evidence.append({"world": world["id"], "argv": argv, "covered_sites": covered})
    report["compiler_evidence"] = evidence
    report["compiler_uncovered"] = [report["sites"][i] for i in sorted(pending)]
    return not pending


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan", action="store_true")
    parser.add_argument("--partial", action="store_true", help="emit this actual host's compiler evidence for a required cross-host union")
    parser.add_argument("--aggregate", type=Path, nargs="+")
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args(argv)
    if args.aggregate:
        report = aggregate([json.loads(path.read_text(encoding="utf-8")) for path in args.aggregate])
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
        return 0 if not report["uncovered"] else 1
    inventory = json.loads(run_capture(["cargo", "run", "--quiet", "-p", "xtask", "--", "feature-test-inventory"]))
    report = plan(inventory)
    okay = not report["uncovered"]
    if not args.plan: okay = verify(report, args.report.parent / (args.report.stem + "-compiler"))
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(report['sites'])} cfg candidate sites; {len(report['uncovered'])} without an executable CI leg")
    return 0 if okay or args.partial and not args.plan else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        print(f"feature coverage could not be verified: {error}", file=sys.stderr)
        sys.exit(2)
