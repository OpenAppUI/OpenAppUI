#!/usr/bin/env python3
"""glibc / libstdc++ floor of a Linux release binary (linux-port ldev-09, L-R20).

A Linux binary runs only where the C and C++ runtimes provide every symbol
VERSION it references. Building on a newer distro silently raises that floor, so
this gate reads the dynamic symbol table (`objdump -T`) and fails when a STRONG
reference names a `GLIBC_x` or `GLIBCXX_x` newer than the recorded floor, or a
WEAK one names a `GLIBC_x` newer than the weak ceiling (a weak reference only
needs the newer libc when the symbol is actually called).

Floors: the L-R20 measurement of the Ubuntu 24.04 build (GLIBC_2.35 and
GLIBCXX_3.4.30 strong, GLIBC_2.39 weak). Lowering a floor (building release
artifacts on an older distro, the L-R20 recommendation) is an edit here; raising
one is a supported-distro decision, never a silent drift.

Usage:
    scripts/glibc_floor.py BINARY [BINARY ...]
    scripts/glibc_floor.py --self-test
"""
from __future__ import annotations

import argparse
import re
import subprocess
import sys

GLIBC_STRONG = (2, 35)
GLIBCXX_STRONG = (3, 4, 30)
GLIBC_WEAK = (2, 39)

# `objdump -T` rows: address, flags (7 columns, ' w ' marks a weak symbol),
# section, size, `(VERSION)` or bare `VERSION`, name.
VERSION = re.compile(r"\(?\b(GLIBCXX|GLIBC)_([0-9]+(?:\.[0-9]+)*)\)?")


def parse(dump: str) -> list[tuple[str, tuple[int, ...], bool, str]]:
    """(library, version, weak, symbol) for every versioned glibc/libstdc++ reference."""
    refs = []
    for line in dump.splitlines():
        match = VERSION.search(line)
        if not match or "*UND*" not in line:
            continue
        flags = line[: line.find("*UND*")]
        weak = re.search(r"\s[wW]\s", flags) is not None
        version = tuple(int(x) for x in match.group(2).split("."))
        symbol = line.split()[-1]
        refs.append((match.group(1), version, weak, symbol))
    return refs


def violations(refs) -> list[str]:
    out = []
    for library, version, weak, symbol in refs:
        if library == "GLIBC":
            ceiling = GLIBC_WEAK if weak else GLIBC_STRONG
        else:
            ceiling = GLIBCXX_STRONG
        if version > ceiling:
            kind = "weak" if weak else "strong"
            out.append(f"{symbol}: {kind} {library}_{'.'.join(map(str, version))} "
                       f"> floor {library}_{'.'.join(map(str, ceiling))}")
    return out


def self_test() -> list[str]:
    dump = "\n".join([
        "0000000000000000      DF *UND*\t0000000000000000 (GLIBC_2.2.5) free",
        "0000000000000000      DF *UND*\t0000000000000000 (GLIBC_2.34) __libc_start_main",
        "0000000000000000  w   DF *UND*\t0000000000000000 (GLIBC_2.38) __isoc23_strtol",
        "0000000000000000      DF *UND*\t0000000000000000 (GLIBCXX_3.4.29) _ZSt4endl",
        "0000000000001000 g    DF .text\t0000000000000010  Base        main",
    ])
    failures = []
    refs = parse(dump)
    if len(refs) != 4:
        failures.append(f"parse: want 4 versioned references, got {refs}")
    if violations(refs):
        failures.append(f"a binary under the floor reported {violations(refs)}")
    over = parse(dump + "\n0000000000000000      DF *UND*\t0000000000000000 (GLIBC_2.39) pidfd_spawnp"
                 + "\n0000000000000000  w   DF *UND*\t0000000000000000 (GLIBC_2.41) x_weak"
                 + "\n0000000000000000      DF *UND*\t0000000000000000 (GLIBCXX_3.4.33) _ZNew")
    if len(violations(over)) != 3:
        failures.append(f"over-floor references: want 3 violations, got {violations(over)}")
    return failures


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("binaries", nargs="*")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    failures = self_test()
    print(f"[glibc-floor] self-test: {'ok' if not failures else 'FAIL'}")
    if args.self_test or failures:
        for f in failures:
            print(f"  {f}", file=sys.stderr)
        return 1 if failures else 0
    if not args.binaries:
        parser.error("name at least one binary (or --self-test)")
    for binary in args.binaries:
        dump = subprocess.run(["objdump", "-T", binary], check=True,
                              capture_output=True, text=True).stdout
        refs = parse(dump)
        found = {lib: max((v for l, v, w, _ in refs if l == lib and not w), default=())
                 for lib in ("GLIBC", "GLIBCXX")}
        weak = max((v for l, v, w, _ in refs if l == "GLIBC" and w), default=())
        print(f"[glibc-floor] {binary}: strong GLIBC_{'.'.join(map(str, found['GLIBC']))}, "
              f"GLIBCXX_{'.'.join(map(str, found['GLIBCXX'])) or '-'}, "
              f"weak GLIBC_{'.'.join(map(str, weak)) or '-'}")
        bad = violations(refs)
        for line in bad:
            print(f"  {line}", file=sys.stderr)
        failures += [f"{binary}: {b}" for b in bad]
    if failures:
        print(f"[glibc-floor] FAIL: {len(failures)} reference(s) above the floor", file=sys.stderr)
        return 1
    print("[glibc-floor] PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
