#!/usr/bin/env python3
"""Require a painted frame from an extracted package, then close it cleanly."""
import os
import pathlib
import signal
import subprocess
import sys
import time

binary, frame = sys.argv[1:]
path = pathlib.Path(frame)
path.unlink(missing_ok=True)
environment = os.environ.copy()
environment["OPENAPP_DUMP_FRAME"] = frame
child = subprocess.Popen([binary], env=environment)
try:
    deadline = time.monotonic() + 15
    while not path.exists() and time.monotonic() < deadline:
        if child.poll() is not None:
            raise RuntimeError(f"package exited before painting: {child.returncode}")
        time.sleep(0.05)
    data = path.read_bytes()
    if not data.startswith(b"\x89PNG\r\n\x1a\n") or len(data) < 10_000:
        raise RuntimeError("package did not produce a painted PNG frame")
    child.send_signal(signal.SIGTERM)
    result = child.wait(timeout=5)
    if result != 0:
        raise RuntimeError(f"package did not shut down cleanly: {result}")
    print(f"PASS Ubuntu package first paint and SIGTERM: {path.name}, {len(data)} bytes")
finally:
    if child.poll() is None:
        child.kill()
        child.wait()
