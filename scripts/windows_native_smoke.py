"""Verify native HWND creation, minimize/restore, zero-area resize and close.

Runs only the supplied frame-dumping example process; captures fresh repaints
and exits nonzero on a panic, missing repaint or failed lifecycle transition.
"""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import uuid
from example_smoke import has_hello_text

if os.name != "nt":
    raise SystemExit("windows_native_smoke requires native Windows")

user = c.WinDLL("user32", use_last_error=True)
callback_type = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
user.EnumWindows.argtypes = [callback_type, w.LPARAM]
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetWindowThreadProcessId.restype = w.DWORD
user.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
user.IsWindowVisible.argtypes = [w.HWND]
user.IsIconic.argtypes = [w.HWND]
user.IsZoomed.argtypes = [w.HWND]
user.ShowWindow.argtypes = [w.HWND, c.c_int]
user.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
user.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
user.SetThreadDpiAwarenessContext.argtypes = [w.HANDLE]
user.SetThreadDpiAwarenessContext.restype = w.HANDLE


def client_size(hwnd):
    rect = w.RECT()
    assert user.GetClientRect(hwnd, c.byref(rect))
    return rect.right - rect.left, rect.bottom - rect.top


def own_window(pid):
    found = []

    @callback_type
    def visit(hwnd, _):
        owner = w.DWORD()
        user.GetWindowThreadProcessId(hwnd, c.byref(owner))
        if owner.value == pid and user.IsWindowVisible(hwnd):
            # GPU drivers can create visible zero-area helper HWNDs in this
            # process. Operate only on the example's actual top-level window.
            title = c.create_unicode_buffer(256)
            user.GetWindowTextW(hwnd, title, len(title))
            if title.value == "hello-window":
                found.append(hwnd)
        return True

    user.EnumWindows(visit, 0)
    return found[0] if found else None


def settle(child, seconds=1.5):
    time.sleep(seconds)
    assert child.poll() is None, f"demo exited unexpectedly: {child.returncode}"


def capture(name, prior_mtime):
    assert FRAME.exists() and FRAME.stat().st_mtime_ns > prior_mtime, "no fresh repaint"
    destination = OUT / name
    shutil.copyfile(FRAME, destination)
    text_present, detail = has_hello_text(destination)
    assert text_present, f"repaint has no Hello label: {detail}"


def main():
    global OUT, FRAME
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True, help="built hello-window.exe")
    parser.add_argument("--output", type=Path, required=True, help="capture and transcript directory")
    args = parser.parse_args()
    binary = args.binary.resolve()
    if not binary.is_file():
        parser.error(f"binary does not exist: {binary}")
    # The observer needs physical client dimensions too; Windows otherwise
    # virtualizes these reads for Python's default DPI-unaware thread.
    assert user.SetThreadDpiAwarenessContext(w.HANDLE(-4))  # PER_MONITOR_AWARE_V2
    OUT = args.output.resolve()
    OUT.mkdir(parents=True, exist_ok=True)
    FRAME = OUT / f"frame-{uuid.uuid4().hex}.png"
    results = []
    with (OUT / "native-smoke.log").open("wb") as log:
        child = subprocess.Popen([str(binary)],
                                 cwd=OUT, env=dict(os.environ, OPENAPP_DUMP_FRAME=str(FRAME)),
                                 stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 10
            hwnd = None
            while hwnd is None and time.monotonic() < deadline:
                hwnd = own_window(child.pid)
                time.sleep(0.05)
            assert hwnd, "demo did not create a visible HWND"
            settle(child)
            capture("windows-hello-window-boot.png", 0)
            results.append({"stage": "boot", "client": client_size(hwnd)})
            user.ShowWindow(hwnd, 6)  # SW_MINIMIZE
            settle(child)
            assert user.IsIconic(hwnd)
            results.append({"stage": "minimized", "iconic": True})
            before = FRAME.stat().st_mtime_ns
            user.ShowWindow(hwnd, 9)  # SW_RESTORE
            settle(child)
            assert not user.IsIconic(hwnd)
            capture("windows-hello-window-restored.png", before)
            results.append({"stage": "restored", "client": client_size(hwnd)})
            assert user.SetWindowPos(hwnd, None, 0, 0, 1, 1, 0x2 | 0x4 | 0x10)
            tiny = client_size(hwnd)
            results.append({"stage": "tiny outer size", "client": tiny})
            assert 0 in tiny, f"tiny resize did not produce a zero client dimension: {tiny}"
            settle(child)
            before = FRAME.stat().st_mtime_ns
            user.ShowWindow(hwnd, 3)  # SW_MAXIMIZE
            settle(child, 2)
            assert user.IsZoomed(hwnd)
            capture("windows-hello-window-maximized.png", before)
            results.append({"stage": "maximized", "client": client_size(hwnd)})
            assert user.PostMessageW(hwnd, 0x10, 0, 0)  # WM_CLOSE
            child.wait(timeout=10)
            assert child.returncode == 0, f"close exited {child.returncode}"
            results.append({"stage": "native close", "exit": child.returncode})
        finally:
            if child.poll() is None:
                child.terminate()
                child.wait(timeout=10)
            (OUT / "native-smoke-results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
