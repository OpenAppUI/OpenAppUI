#!/usr/bin/env python3
"""Transport for xtask's Cargo roster and single standalone predicate.

Was: fold and consolidate each carried their own member list/keep rules.
The optional snapshot lets a whole fold invocation reuse one metadata read.
"""
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent.parent
_EXECUTABLE = None

def workspace_relative(start, workspace):
    """Strict membership by file identity, including Windows path namespaces."""
    start = Path(start).resolve(strict=True)
    workspace = Path(workspace).resolve(strict=True)
    for ancestor in (start, *start.parents):
        if ancestor.samefile(workspace):
            return start.relative_to(ancestor)
    raise ValueError("gate roster belongs to a different workspace")

def load(start=ROOT, snapshot=None):
    global _EXECUTABLE
    if snapshot is not None:
        data = json.loads(Path(snapshot).read_text(encoding="utf-8"))
    else:
        executable = os.environ.get("OPENAPP_XTASK")
        command = [executable] if executable else [os.environ.get("OPENAPP_CARGO", os.environ.get("CARGO", "cargo")),
                                                   "run", "--quiet", "-p", "xtask", "--"]
        run = subprocess.run(command + ["gate-roster", "--root", str(Path(start).resolve())],
                             cwd=ROOT, text=True, encoding="utf-8", capture_output=True)
        if run.returncode:
            raise RuntimeError(f"gate-roster exited {run.returncode}: {run.stderr}")
        data = json.loads(run.stdout)
    if data.get("schema_version") != 1 or not all(isinstance(data.get(key), list) for key in
                                                ("members", "sources", "standalone", "test_directories")):
        raise ValueError("invalid gate roster snapshot")
    workspace_relative(start, data["root"])
    _EXECUTABLE = data["executable"]
    return data

def keep(crate, snapshot=None, data=None):
    data = load(crate, snapshot) if data is None else data
    member = workspace_relative(crate, data["root"])
    relative = member.as_posix()
    return sorted(row["stem"] for row in data["standalone"] if row["member"] == relative and row["reasons"])

def code_view(source):
    global _EXECUTABLE
    if _EXECUTABLE is None:
        _EXECUTABLE = os.environ.get("OPENAPP_XTASK") or load(ROOT)["executable"]
    # Preserve UTF-8 byte offsets: text-mode stdin expands LF to CRLF on Windows.
    run = subprocess.run([_EXECUTABLE, "rust-source-view", "--stdin"], input=source.encode("utf-8"),
                         capture_output=True, check=True)
    return json.loads(run.stdout.decode("utf-8"))["code"]
