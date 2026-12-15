#!/usr/bin/env python3
"""Example smoke: GUI frames and isolated completion/lifecycle witnesses.

Card w5-69 (a cargo build is a gate step, not a test): this replaces the
`tests/common/run_app_dump.rs` harness, which ran `cargo build --release -p
<example>` from inside a test. Each example is built ONCE here, then run with
`OPENAPP_DUMP_FRAME=<png>` (the production frame-dump hook in
`SkiaPainter::end_frame`; the same variable keeps the window from stealing
focus) for its wait, killed, and its dump checked. The PNG path is printed for
a LOOK. Every step prints its status; the script exits non-zero on any
failure.

`--self-test` runs only the pure checks (the platform binary name, including
the Windows `.exe` path, and the PNG ink reader), on any host, with no build.

`--all` sweeps every example instead of the default hello-window alone
(linux-port ldev-07): GUI demos are built in ONE cargo invocation (shared
dependencies build once). Every GUI app must paint a real, non-uniform frame;
the APP-WORLD leaf witnesses are additionally built alone and must exit 0.
The opt-in native quit probe builds alone with its required feature and must
produce complete two-window teardown receipts in every applicable mode.
An example that cannot run on this host is skipped
with its reason (`HOST_SKIPS`), never silently.

Side by side (README "WORKERS RUN SIDE BY SIDE", 2026-10-02): the dump and the
log are named per CHECKOUT (`<example>.<checkout>.png`), so two workers' smokes
never race on one file; the frame wait is a BOUNDED POLL (the dump appears when
the first frame lands and is complete when its size holds across two polls;
under load a process start can take seconds — CoreText enumerates
`target/debug/deps` as a bundle), not a fixed sleep: the assertion is unchanged
(a real, inked frame), the budget is `FRAME_BUDGET` seconds, and the time the
frame took is printed as the datum.

`$CARGO` is honoured (a slot wrapper), else `cargo` from PATH. The build goes
into its OWN target dir, `<target>/example-smoke` — a gate never builds into
the shared profile dirs (docs/build/style-axes/README.md, "STALE
`target/release`": stale rustc artifacts there fail every release build E0514).
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import tomllib

ROOT = Path(__file__).resolve().parent.parent

# (example package, the dump must exceed this many bytes, the dump must show at
# least this many distinct colours, the open card that owns a KNOWN failure —
# printed with the failure, never excusing it: the leg still exits non-zero)
EXAMPLES = [
    # Windows-port Wave 1 (build-06), was tests/misc_8
    # conf_win_hello_window_live_smoke: a real frame landed. Every host.
    ("hello-window", 4096, 16, None),
]

# The frame wait: poll for the dump up to this many seconds. Alone a frame
# lands in well under a second; beside two workspace runs a process start was
# measured at several seconds (2026-10-02, twice red at a fixed 2 s wait).
FRAME_BUDGET = 30.0
POLL = 0.1

# The checkout this script runs from — the dump and log carry its name so that
# two checkouts' smokes in the one `example-smoke` dir never race on a file.
CHECKOUT = ROOT.name

# Card w5-84 — APP-WORLD witnesses: leaf binaries whose ONLY dependency is the
# umbrella with the features an app asks for. Each is built ALONE (`-p`), so
# Cargo resolves the app's feature world, not the test world `--workspace`
# unifies; it runs to completion and must exit 0.
# (package, run budget in seconds — the binary's own budget is 30 s)
APP_WORLD = [
    ("app-world-async", 90.0),
    ("app-world-clock", 90.0),
    ("app-world-hot-reload", 90.0),
    ("app-world-umbrella-api", 90.0),
]

# This opt-in __test-support binary requires mode arguments and verifies native
# teardown receipts. It is not a frame-dump demo; run it in its own feature
# world so the production GUI build cannot borrow its __test-support features.
NATIVE_QUIT = "quit-native-probe"

# `--all`: every example package under examples/ (ldev-07). The floor is "a
# frame that is not a uniform fill": some examples are one button or two
# coloured panes by design (drag-drop-smoke's dump is ~1 KB), so the sweep does
# not borrow hello-window's text-ink floor.
ALL_MIN_BYTES = 256
ALL_MIN_COLOURS = 3


def wait_for_frame(child: subprocess.Popen, png: Path, min_bytes: int) -> tuple[int | None, float]:
    """The bounded poll: return (early exit status or None, seconds taken) once
    `png` exceeds `min_bytes` with a size that held across two polls (fully
    written), the child exits on its own, or `FRAME_BUDGET` passes."""
    started = time.monotonic()
    early, last = None, -1
    while time.monotonic() - started < FRAME_BUDGET:
        early = child.poll()
        size = png.stat().st_size if png.exists() else 0
        if early is not None or (size > min_bytes and size == last):
            break
        last = size
        time.sleep(POLL)
    return early, time.monotonic() - started


# Examples that cannot run on a host, by `sys.platform` prefix, with the reason
# and the card that lifts it. Printed as SKIP, never counted as a pass.
# Sniff's committed PR #154 integration (83a9e269c3) supplies the Linux
# getdents64/statx scanner and LinuxTrayService::install. Batch 7's manifest
# package identities and APP_WORLD/clock checks remain below unchanged.
# Linux scanner and native frame now have witnesses; no remaining host skips.
HOST_SKIPS = {}


def host_skips() -> dict[str, str]:
    for prefix, skips in HOST_SKIPS.items():
        if sys.platform.startswith(prefix):
            return skips
    return {}


def all_examples(root: Path = ROOT) -> list[str]:
    # Cargo accepts package identities; checkout directory names can differ.
    # An example the root manifest excludes (its own workspace, such as the
    # hot-patch demo) is not a package `cargo build --workspace -p` can name.
    workspace = root / "Cargo.toml"
    excluded = {
        (root / path).resolve()
        for path in (
            tomllib.loads(workspace.read_text()).get("workspace", {}).get("exclude", [])
            if workspace.is_file()
            else []
        )
    }
    manifests = sorted(
        p for p in (root / "examples").glob("*/Cargo.toml") if p.parent.resolve() not in excluded
    )
    return sorted(tomllib.loads(p.read_text())["package"]["name"] for p in manifests)


def requires_frame(package: str) -> bool:
    """GUI demos paint frames; App-World and native-quit witnesses verify exits."""
    return package not in {name for name, _ in APP_WORLD} | {NATIVE_QUIT}


def png_colour_counts(path: Path) -> tuple[dict[bytes, int], int]:
    """RGB counts and pixel count from Skia's 8-bit non-interlaced PNG."""
    import struct
    import zlib
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"{path}: not a PNG")
    pos, idat, width = 8, b"", 0
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if depth != 8 or colour not in (2, 6) or interlace:
                raise ValueError(f"{path}: unsupported PNG layout")
            bpp = 4 if colour == 6 else 3
        elif kind == b"IDAT":
            idat += body
        pos += 12 + length
    raw = zlib.decompress(idat)
    stride = width * bpp
    prev = bytearray(stride)
    counts: dict[bytes, int] = {}
    for row in range(height):
        start = row * (stride + 1)
        kind, line = raw[start], bytearray(raw[start + 1:start + 1 + stride])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if kind == 1:
                line[i] = (line[i] + a) & 0xFF
            elif kind == 2:
                line[i] = (line[i] + b) & 0xFF
            elif kind == 3:
                line[i] = (line[i] + (a + b) // 2) & 0xFF
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 0xFF
        for x in range(0, stride, bpp):
            px = bytes(line[x:x + 3])
            counts[px] = counts.get(px, 0) + 1
        prev = line
    return counts, width * height


def png_ink(path: Path) -> tuple[int, float]:
    """Distinct colours and share of the dominant colour; stdlib only."""
    counts, total = png_colour_counts(path)
    return len(counts), (max(counts.values()) / total if total else 1.0)


def has_hello_text(path: Path) -> tuple[bool, str]:
    """Require the enabled Primary button's white label, beyond its blue gradient.

    The gradient alone passes the generic colour-count check. Near-white label
    ink is independent of DPI, font metrics and antialiasing at the glyph edge.
    """
    counts, _ = png_colour_counts(path)
    pixels = sum(count for rgb, count in counts.items() if min(rgb) >= 230)
    return pixels >= 8, f"{pixels} near-white label pixels"


def has_ink(path: Path, min_colours: int = 16) -> tuple[bool, str]:
    """A real frame: at least `min_colours` colours (16 = more than a background
    and a border: text, controls, ink) and no single colour covering more than
    99.5% of it."""
    colours, dominant = png_ink(path)
    return (colours >= min_colours and dominant < 0.995,
            f"{colours} colours, dominant {dominant:.1%}")


def exe_suffix() -> str:
    return ".exe" if sys.platform == "win32" else ""


def release_binary_name(example: str, suffix: str) -> str:
    """The built example's file name (was run_app_dump::release_binary_name)."""
    return f"{example}{suffix}"


def release_binary(target: Path, example: str, suffix: str) -> Path:
    return target / "release" / release_binary_name(example, suffix)


def self_test() -> list[str]:
    """The pure checks, every host (was tests/misc_12 conf_run_app_dump_exe_suffix)."""
    failures = []

    def check(got, want, what):
        if got != want:
            failures.append(f"{what}: got {got!r}, want {want!r}")

    check(release_binary_name("hello-window", ".exe"), "hello-window.exe", "windows name")
    check(release_binary_name("hello-window", ""), "hello-window", "unix name")
    live = release_binary_name("hello-window", exe_suffix())
    check(live.startswith("hello-window") and len(live) == len("hello-window") + len(exe_suffix()),
          True, f"live name {live!r} round-trips the host suffix")
    target = Path("t")
    check(release_binary(target, "hello-window", ".exe"), target / "release" / "hello-window.exe",
          "windows binary path")
    check(release_binary(target, "hello-window", ""), target / "release" / "hello-window",
          "unix binary path")
    # The ink reader, on two synthetic PNGs (every filter type the encoder may
    # pick is exercised by the gradient rows).
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        inventory_root = Path(tmp) / "inventory"
        manifest = inventory_root / "examples" / "folder-name" / "Cargo.toml"
        manifest.parent.mkdir(parents=True)
        manifest.write_text('[package]\nname = "actual-package-name"\nversion = "0.1.0"\n')
        check(all_examples(inventory_root), ["actual-package-name"],
              "example package identity comes from its manifest, not its folder")
        check(requires_frame("hello-window"), True, "a GUI app must paint a frame")
        for package, _ in APP_WORLD:
            check(requires_frame(package), False,
                  f"{package}: an isolated exit witness does not require a GUI frame")
        check(requires_frame(NATIVE_QUIT), False,
              "the opt-in native quit probe uses its lifecycle receipt contract")
        valid_quit = quit_receipt("command", ["Command"])
        check(quit_succeeded(0, valid_quit, "command", ["Command"]), True,
              "a successful native quit requires the complete teardown receipt")
        check(quit_succeeded(1, valid_quit, "command", ["Command"]), False,
              "a receipt cannot excuse a failed native subprocess")
        check(quit_succeeded(0, valid_quit.replace("dropped=2", "dropped=1"),
                             "command", ["Command"]), False,
              "a live root cannot pass the native quit witness")
        flat, busy = Path(tmp) / "flat.png", Path(tmp) / "busy.png"
        write_test_png(flat, 32, 16, lambda x, y: (255, 255, 255))
        write_test_png(busy, 32, 16, lambda x, y: (x * 8 % 256, y * 16 % 256, (x ^ y) * 8 % 256))
        check(has_ink(flat)[0], False, "a uniform frame has no ink")
        check(has_ink(busy)[0], True, "a varied frame has ink")
        gradient, labelled = Path(tmp) / "gradient.png", Path(tmp) / "labelled.png"
        write_test_png(gradient, 32, 16, lambda x, y: (20 + x, 40 + y, 180 + x))
        write_test_png(labelled, 32, 16, lambda x, y: ((255, 255, 255) if 8 <= x < 16 and y == 8
                                                       else (20 + x, 40 + y, 180 + x)))
        check(has_ink(gradient)[0], True, "a textless gradient passes the generic frame check")
        check(has_hello_text(gradient)[0], False, "the hello text tripwire rejects a textless gradient")
        check(has_hello_text(labelled)[0], True, "the hello text tripwire sees label ink")
        check(png_ink(flat), (1, 1.0), "uniform frame: 1 colour covering all of it")
        check(has_ink(flat, ALL_MIN_COLOURS)[0], False, "the sweep floor still rejects a uniform frame")
        panes = Path(tmp) / "panes.png"
        write_test_png(panes, 32, 16, lambda x, y: ((200, 220, 240) if x < 16
                                                    else (255, 240, 200) if y else (40, 130, 200)))
        check(has_ink(panes)[0], False, "two panes are under hello-window's text floor")
        check(has_ink(panes, ALL_MIN_COLOURS)[0], True, "two panes pass the sweep floor")
    return failures


def write_test_png(path: Path, width: int, height: int, colour) -> None:
    """A tiny RGBA PNG with a different filter type on each row (self-test only)."""
    import struct
    import zlib
    rows, prev = b"", bytes(width * 4)
    for y in range(height):
        line = bytes(v for x in range(width) for v in (*colour(x, y), 255))
        kind = y % 5
        out = bytearray(line)
        for i in range(len(line)):
            a = line[i - 4] if i >= 4 else 0
            b, c = prev[i], (prev[i - 4] if i >= 4 else 0)
            pred = [0, a, b, (a + b) // 2,
                    (lambda p: a if abs(p - a) <= abs(p - b) and abs(p - a) <= abs(p - c)
                     else b if abs(p - b) <= abs(p - c) else c)(a + b - c)][kind]
            out[i] = (line[i] - pred) & 0xFF
        rows += bytes([kind]) + bytes(out)
        prev = line

    def chunk(kind: bytes, body: bytes) -> bytes:
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def target_dir(cargo: str) -> Path:
    """The target directory cargo builds into (a read-only metadata query)."""
    out = subprocess.run(
        [cargo, "metadata", "--format-version", "1", "--no-deps"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout
    return Path(json.loads(out)["target_directory"])


def smoke(cargo: str, examples: list[tuple[str, int, int, str | None]]) -> list[str]:
    failures = []
    out_dir = target_dir(cargo) / "example-smoke"
    out_dir.mkdir(parents=True, exist_ok=True)
    skips = host_skips()
    for example in [e for e, *_ in examples if e in skips]:
        print(f"[example-smoke] {example}: SKIP on {sys.platform} — {skips[example]}", flush=True)
    examples = [e for e in examples if e[0] not in skips]
    # One build for every example: shared dependencies (Skia, the framework)
    # compile once instead of once per example.
    build_log = out_dir / "build.log"
    with open(build_log, "w") as out:
        packages = [arg for e, *_ in examples for arg in ("-p", e)]
        code = subprocess.run(
            [cargo, "build", "--release", *packages, "--target-dir", str(out_dir)],
            cwd=ROOT, stdout=out, stderr=subprocess.STDOUT, check=False,
        ).returncode
    print(f"[example-smoke] build of {len(examples)} example(s): exit {code} (log: {build_log})",
          flush=True)
    if code != 0:
        return failures + [f"build exit {code} (log: {build_log})"]
    for example, min_bytes, min_colours, open_card in examples:
        if not requires_frame(example):
            print(f"[example-smoke] {example}: covered by the isolated app-world exit leg", flush=True)
            continue
        log = out_dir / f"{example}.{CHECKOUT}.log"
        png = out_dir / f"{example}.{CHECKOUT}.png"
        png.unlink(missing_ok=True)
        binary = release_binary(out_dir, example, exe_suffix())
        env = dict(os.environ, OPENAPP_DUMP_FRAME=str(png))
        with open(log, "w") as out:
            try:
                child = subprocess.Popen([str(binary)], cwd=ROOT, env=env,
                                         stdout=out, stderr=subprocess.STDOUT)
            except OSError as error:
                failures.append(f"{example}: could not run {binary}: {error}")
                continue
            early, took = wait_for_frame(child, png, min_bytes)
            if early is None:
                child.kill()
                child.wait()
        if early is not None:
            how = "aborted (SIGABRT)" if early == -6 else f"exited early with status {early}"
            print(f"[example-smoke] {example}: {how} after {took:.1f} s (log: {log})", flush=True)
        size = png.stat().st_size if png.exists() else 0
        inked, ink_note = (has_ink(png, min_colours) if size > min_bytes
                           else (False, "no dump" if size == 0 else "dump under the size floor"))
        if example == "hello-window" and inked:
            labelled, text_note = has_hello_text(png)
            inked = inked and labelled
            ink_note += "; " + text_note
        verdict = "ok" if size > min_bytes and inked else "FAIL"
        print(f"[example-smoke] {example}: frame dump {png} = {size} bytes "
              f"(need > {min_bytes}), {ink_note} (need >= {min_colours}) "
              f"after {took:.1f} s of {FRAME_BUDGET:.0f} {verdict}", flush=True)
        if size <= min_bytes or not inked or early is not None:
            what = ("aborted" if early == -6 else "exited early" if early is not None
                    else "no frame rendered" if size <= min_bytes else "uniform frame (no ink)")
            note = f" — open: {open_card}" if open_card else ""
            failures.append(f"{example} {what}{note}")
    return failures


def app_world(cargo: str) -> list[str]:
    failures = []
    out_dir = target_dir(cargo) / "example-smoke"
    out_dir.mkdir(parents=True, exist_ok=True)
    for package, seconds in APP_WORLD:
        log = out_dir / f"{package}.{CHECKOUT}.log"
        with open(log, "w") as out:
            code = subprocess.run(
                [cargo, "build", "--release", "-p", package, "--target-dir", str(out_dir)],
                cwd=ROOT, stdout=out, stderr=subprocess.STDOUT, check=False,
            ).returncode
        print(f"[example-smoke] {package}: build exit {code} (log: {log})", flush=True)
        if code != 0:
            failures.append(f"{package}: build exit {code}")
            continue
        binary = release_binary(out_dir, package, exe_suffix())
        started = time.monotonic()
        try:
            run = subprocess.run([str(binary)], cwd=ROOT, capture_output=True, text=True,
                                 timeout=seconds, check=False)
        except subprocess.TimeoutExpired:
            failures.append(f"{package}: no verdict within {seconds} s")
            continue
        took = time.monotonic() - started
        for line in (run.stdout + run.stderr).splitlines():
            print(f"[example-smoke] {package}: {line}", flush=True)
        verdict = "ok" if run.returncode == 0 else "FAIL"
        print(f"[example-smoke] {package}: exit {run.returncode} after {took:.1f} s {verdict}", flush=True)
        if run.returncode != 0:
            failures.append(f"{package}: exit {run.returncode} — {run.stderr.strip()[-300:]}")
    return failures


def quit_receipt(mode: str, reasons: list[str]) -> str:
    return (f"mode={mode}\ncreated=2\ndropped=2\nobservers=2\n"
            f"reasons=[{', '.join(reasons)}]\napp_signal=8\nfinal=1\n")


def quit_succeeded(code: int, data: str | None, mode: str, reasons: list[str]) -> bool:
    return code == 0 and data == quit_receipt(mode, reasons)


def native_quit(cargo: str) -> list[str]:
    """Build the opt-in probe alone and check real two-window teardown."""
    out_dir = target_dir(cargo) / "example-smoke"
    evidence = out_dir / f"native-quit-{CHECKOUT}"
    evidence.mkdir(parents=True, exist_ok=True)
    build_log = evidence / "build.log"
    with build_log.open("w") as out:
        code = subprocess.run(
            [cargo, "build", "--release", "-p", NATIVE_QUIT, "--features", "probe",
             "--target-dir", str(out_dir)], cwd=ROOT, stdout=out,
            stderr=subprocess.STDOUT, check=False,
        ).returncode
    print(f"[example-smoke] {NATIVE_QUIT}: isolated probe build exit {code} (log: {build_log})",
          flush=True)
    if code != 0:
        return [f"{NATIVE_QUIT}: build exit {code}"]
    cases = {
        "command": ["Command"],
        "veto-retry": ["Command", "Command"],
        "last-window": ["LastWindow"],
        "chrome-only": ["LastWindow"],
        "session-cancel": ["SessionTermination", "SessionTermination"],
        "session-commit": ["SessionTermination"],
    }
    if sys.platform == "darwin":
        cases.update({"appkit": ["Command"], "appkit-veto-retry": ["Command", "Command"]})
    failures = []
    for mode, reasons in cases.items():
        receipt = evidence / f"{mode}.txt"
        receipt.unlink(missing_ok=True)
        frame = evidence / f"{mode}.png"
        frame.unlink(missing_ok=True)
        env = dict(os.environ, OPENAPP_QUIT_PROBE_OUTPUT=str(receipt),
                   OPENAPP_DUMP_FRAME=str(frame))
        with (evidence / f"{mode}.log").open("w") as out:
            try:
                run = subprocess.run(
                    [str(release_binary(out_dir, NATIVE_QUIT, exe_suffix())), mode],
                    cwd=ROOT, env=env, stdout=out, stderr=subprocess.STDOUT,
                    timeout=20, check=False,
                )
            except subprocess.TimeoutExpired:
                failures.append(f"{NATIVE_QUIT} {mode}: no verdict within 20 s")
                continue
        data = receipt.read_text() if receipt.exists() else None
        passed = quit_succeeded(run.returncode, data, mode, reasons)
        print(f"[example-smoke] {NATIVE_QUIT} {mode}: exit {run.returncode}, "
              f"complete teardown receipt={passed} (evidence: {evidence})", flush=True)
        if not passed:
            failures.append(f"{NATIVE_QUIT} {mode}: exit {run.returncode}, receipt={data!r}")
    return failures


def showcase_devtools(cargo: str) -> list[str]:
    """Open the shipped showcase inspector through its factory and paint frame one.

    The runtime window-open dispatcher is headless here: this leg needs no
    desktop window and asserts both inspector content and the companion control.
    The Rust witness rejects a uniform raster and a wrong secondary body.
    """
    import hashlib
    checkout = hashlib.sha256(str(ROOT).encode()).hexdigest()[:12]
    out_dir = target_dir(cargo) / "example-smoke" / f"showcase-devtools-{checkout}"
    out_dir.mkdir(parents=True, exist_ok=True)
    log = out_dir / "run.log"
    command = [cargo, "test", "-p", "openapp-workspace-tests", "--test", "misc_12",
               "--features", "devtools", "conf_w596_showcase_devtools_body::", "--", "--nocapture"]
    env = dict(os.environ, OPENAPP_DUMP_DIR=str(out_dir))
    frames = [out_dir / "conf_w596_showcase_devtools_body" / f"showcase-{name}.png" for name in ("inspector", "companion")]
    for frame in frames:
        frame.unlink(missing_ok=True)
    with log.open("w") as output:
        code = subprocess.run(command, cwd=ROOT, env=env, stdout=output,
                              stderr=subprocess.STDOUT, check=False).returncode
    transcript = log.read_text(errors="replace")
    complete = "test result: ok. 2 passed; 0 failed" in transcript
    inked = all(frame.exists() and has_ink(frame, 16)[0] for frame in frames)
    print(f"[example-smoke] showcase-devtools: exit {code}, two witnesses={complete}, "
          f"inked frames={inked} (log: {log})", flush=True)
    return [] if code == 0 and complete and inked else [f"showcase-devtools: failed (log: {log})"]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="only the pure checks, no build")
    parser.add_argument("--all", action="store_true",
                        help="every example (ldev-07 sweep), not just hello-window")
    parser.add_argument("--showcase-devtools", action="store_true",
                        help="only the headless showcase inspector/companion first-frame leg")
    args = parser.parse_args()
    failures = self_test()
    print(f"[example-smoke] self-test: {'ok' if not failures else 'FAIL'}", flush=True)
    if not failures and not args.self_test:
        # Completion witnesses do not create windows or write frame PNGs.
        # Run them separately below, in their own Cargo feature world.
        examples = ([(e, ALL_MIN_BYTES, ALL_MIN_COLOURS, None) for e in all_examples()
                     if requires_frame(e)]
                    if args.all else EXAMPLES)
        try:
            cargo = os.environ.get("CARGO", "cargo")
            if not args.showcase_devtools:
                failures += smoke(cargo, examples)
                failures += app_world(cargo)
                if args.all:
                    failures += native_quit(cargo)
            failures += showcase_devtools(cargo)
        except (OSError, subprocess.CalledProcessError, ValueError, KeyError) as error:
            failures.append(str(error))
    if failures:
        print("[example-smoke] FAIL:\n  " + "\n  ".join(failures), file=sys.stderr)
        return 1
    print("[example-smoke] PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
