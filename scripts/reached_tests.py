#!/usr/bin/env python3
"""Find out which tests of a crate reach which of its mutants.

The crate is built with rustc's coverage counters (`-C instrument-coverage`) and every test runs once,
in a process of its own as nextest always does it. A mutant counts as reached by a test if the
counters say that its place in the source ran. Only the crate and the workspace crates that build on
it are instrumented: the counters of everything else would only cost time.

Coverage cannot see every way in which a test depends on the code: tests read source files, and
constants are worked out by the compiler. So this only says which tests to try first, and whoever
uses it has to run all of them before calling a mutant missed.

The counters are read here, not with llvm-cov, which takes seconds for every test: a profile's layout
is in LLVM's InstrProfData.inc and that of the map from counters to source in its "Code Coverage
Mapping Format" document. Both carry a version, which is checked, so a new Rust release that changes
them stops the run instead of giving wrong answers.

cargo and nextest call this file too, in place of rustc and in front of every test process.
"""
from bisect import bisect_left
from collections import defaultdict
from concurrent.futures import ProcessPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time
import zlib

ROOT = Path(__file__).resolve().parent.parent
PROFILE_VERSION, MAP_VERSIONS = 10, {6, 7}  # LLVM 19 to 22 write these
HEADER, RECORD = 128, 64  # bytes of a profile's header, and of its record for one function
CODE_REGION = 0


# ---- recording ----

def instrumented(crate):
    """The crate and every workspace crate that depends on it, for itself or for its tests."""
    line = ["cargo", "metadata", "--no-deps", "--format-version", "1"]
    packages = json.loads(subprocess.run(line, cwd=ROOT, stdout=subprocess.PIPE, check=True).stdout)["packages"]
    found, size = {crate}, 0
    while len(found) > size:
        size = len(found)
        found |= {package["name"] for package in packages if found & {need["name"] for need in package["dependencies"]}}
    return sorted(found)


def record(crate, folder, options=()):
    """Run every test of the crate, and write what each one reached into `folder`."""
    for name in ("tests", "layouts"):
        (folder / name).mkdir(parents=True, exist_ok=True)
    script = Path(__file__).resolve()
    # Cargo keeps what was built with another wrapper apart, and it knows a wrapper by its path. Under
    # the same path it would take a crate built for another record, without counters, as up to date.
    wrapper = folder.resolve() / "rustc"
    wrapper.unlink(missing_ok=True)
    wrapper.symlink_to(script)
    env = dict(os.environ, RUSTC_WORKSPACE_WRAPPER=str(wrapper), REACHED_CRATES=" ".join(instrumented(crate)),
               REACHED_FOLDER=str(folder.resolve()), CARGO_INCREMENTAL="0",
               LLVM_PROFILE_FILE="/dev/null")  # for build scripts, and programs asked for their tests
    line = ["cargo", "nextest", "run", "--package", crate, *options]
    subprocess.run([*line, "--no-run"], cwd=ROOT, env=env, check=True)
    env["CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER"] = f"{sys.executable} {script}"
    # A test that fails with the counters in the program has still been recorded. The unchanged tests
    # have to pass without them, which the runners check.
    return subprocess.run([*line, "--no-fail-fast"], cwd=ROOT, env=env).returncode


def as_rustc(line):
    if os.environ.get("CARGO_PKG_NAME") in os.environ["REACHED_CRATES"].split():
        line = [*line, "-C", "instrument-coverage"]
    os.execvp(line[0], line)


def as_test(line):
    """Run one test and keep its counters. The part of a profile that is the same for every run of a
    program, the layout of the counters, is kept once."""
    if "--exact" not in line:  # nextest asks a program for the names of its tests
        os.execv(line[0], line)
    folder = Path(os.environ["REACHED_FOLDER"])
    memory = "/dev/shm" if os.path.isdir("/dev/shm") else None
    with tempfile.TemporaryDirectory(dir=memory) as profiles:
        started = time.monotonic()
        code = subprocess.call(line, env=dict(os.environ, LLVM_PROFILE_FILE=f"{profiles}/%p.profraw"))
        seconds = round(time.monotonic() - started, 3)
        parts = []
        # A test can start itself, or another test program, again: each process writes a profile.
        for path in Path(profiles).iterdir():
            profile = path.read_bytes()
            if len(profile) < HEADER:
                continue
            head = struct.unpack_from("<16Q", profile)
            if head[1] & 0xFFFFFFFF != PROFILE_VERSION:
                raise SystemExit(f"profiles have version {head[1] & 0xFFFFFFFF} now: check what changed in LLVM")
            records = HEADER + head[2]
            counters = records + head[3] * RECORD + head[4]
            layout = profile[records:records + head[3] * RECORD] + struct.pack("<Q", head[10])
            name = hashlib.sha256(layout).hexdigest()[:32]
            if not (folder / "layouts" / name).exists():
                unfinished = folder / "layouts" / f"{name}.{os.getpid()}"
                unfinished.write_bytes(layout)
                unfinished.rename(folder / "layouts" / name)
            parts.append((name, zlib.compress(profile[counters:counters + head[5] * 8], 1)))
    binary, test = os.environ["NEXTEST_BINARY_ID"], os.environ["NEXTEST_TEST_NAME"]
    head = {"binary": binary, "test": test, "seconds": seconds, "program": line[0],
            "parts": [(name, len(counters)) for name, counters in parts]}
    path = folder / "tests" / hashlib.sha256(f"{binary} {test}".encode()).hexdigest()[:32]
    path.write_bytes(json.dumps(head).encode() + b"\n" + b"".join(counters for _, counters in parts))
    return code if code >= 0 else 128 - code


# ---- reading the map from counters to source ----

def sections(program):
    """Section name -> (offset, size) of a 64-bit ELF file."""
    offset, = struct.unpack_from("<Q", program, 0x28)
    size, count, names = struct.unpack_from("<HHH", program, 0x3A)
    heads = [struct.unpack_from("<IIQQQQ", program, offset + number * size) for number in range(count)]
    start = heads[names][4]
    return {program[start + head[0]:program.index(b"\0", start + head[0])].decode(): head[4:6] for head in heads}


def number(data, at):
    """One LEB128 number. Returns it and where the next one starts."""
    result = shift = 0
    while True:
        byte = data[at]
        at += 1
        result |= (byte & 127) << shift
        if byte < 128:
            return result, at
        shift += 7


def file_lists(program, section):
    """Hash of a list -> its source files, named from the workspace's root."""
    at, size = section
    end, found = at + size, {}
    while at < end:
        _, length, _, version = struct.unpack_from("<IIII", program, at)
        if version not in MAP_VERSIONS:
            raise SystemExit(f"coverage maps have version {version} now: check what changed in LLVM")
        packed = program[at + 16:at + 16 + length]
        at = (at + 16 + length + 7) & ~7
        count, here = number(packed, 0)
        plain, here = number(packed, here)
        compressed, here = number(packed, here)
        text = zlib.decompress(packed[here:here + compressed]) if compressed else packed[here:here + plain]
        names, here = [], 0
        for _ in range(count):
            length, here = number(text, here)
            names.append(text[here:here + length].decode())
            here += length
        folder = names[0] + "/"  # the folder rustc ran in
        found[int.from_bytes(hashlib.md5(packed).digest()[:8], "little")] = [name.removeprefix(folder) for name in names]
    return found


def functions(program, section):
    """(name's hash, body's hash, hash of its file list, its map) of every function."""
    at, size = section
    end = at + size
    while at < end:
        name, length, body, files = struct.unpack_from("<QIQQ", program, at)
        yield name, body, files, program[at + 28:at + 28 + length]
        at = (at + 28 + length + 7) & ~7


def regions(packed, files):
    """A function's expressions, and its regions as (file, counter, (first line, column), (last line, column))."""
    count, at = number(packed, 0)
    used = []
    for _ in range(count):
        file, at = number(packed, at)
        used.append(files[file])
    count, at = number(packed, at)
    expressions = []
    for _ in range(count):
        left, at = number(packed, at)
        right, at = number(packed, at)
        expressions.append((left, right))
    found = []
    for file in used:
        count, at = number(packed, at)
        line = 0
        for _ in range(count):
            counter, at = number(packed, at)
            down, at = number(packed, at)
            first, at = number(packed, at)
            lines, at = number(packed, at)
            last, at = number(packed, at)
            line += down
            # Without a counter, the rest of the number is the kind of region. A gap has the top bit.
            if (counter & 3 or counter >> 2 == CODE_REGION) and not last >> 31:
                found.append((file, counter, (line, first), (line + lines, last)))
    return expressions, found


def count_of(counter, expressions, counts):
    kind, index = counter & 3, counter >> 2
    if kind == 0:
        return 0
    if kind == 1:
        return counts[index]
    left, right = (count_of(side, expressions, counts) for side in expressions[index])
    return left - right if kind == 2 else left + right


# ---- matching ----

def place(at):
    return at["line"], at["column"]


def regions_of_mutants(recorded, mutants):
    """number of a function -> [(number of a mutant, the counter that says if its place ran)].
    `recorded` has the regions of every compiled function; generic ones are there several times."""
    by_file, wanted, found = defaultdict(lambda: defaultdict(list)), defaultdict(list), defaultdict(list)
    for function, its in enumerate(recorded):
        for file, counter, first, last in its:
            by_file[file][first, last].append((function, counter))
    for index, mutant in enumerate(mutants):
        wanted[mutant["file"]].append((place(mutant["span"]["start"]), index))
    for file, places in wanted.items():
        spans, around, taken = sorted(by_file[file]), [], 0
        for at, index in sorted(places):
            while taken < len(spans) and spans[taken][0] <= at:
                around.append(spans[taken])
                taken += 1
            around = [span for span in around if span[1] > at]
            function = mutants[index]["function"]
            start, end = (place(function["span"][side]) for side in ("start", "end")) if function else ((0, 0), at)
            inside = [span for span in around if span[0] >= start]
            if inside and mutants[index]["genre"] != "FnValue":
                span = min(inside, key=lambda span: (span[1][0] - span[0][0], span[1][1] - span[0][1]))
            else:
                # A whole body, or a place without a counter, such as a pattern: whether the function ran.
                after = bisect_left(spans, (start,))
                span = spans[after] if after < len(spans) and spans[after][0] <= end else None
            if span:
                for number_, counter in by_file[file][span]:
                    found[number_].append((index, counter))
    return found


def read_program(work):
    """The tests of one program, and what they reached: [[binary, test, seconds]], {number of a mutant:
    a number with a bit for every test that reaches it}."""
    path, tests, mutants, folder = work
    program, files = Path(path).read_bytes(), {mutant["file"] for mutant in mutants}
    parts = sections(program)
    lists, names, expressions, recorded = file_lists(program, parts["__llvm_covmap"]), {}, [], []
    for name, body, listed, packed in functions(program, parts["__llvm_covfun"]):
        if files.isdisjoint(lists[listed]):
            continue
        its_expressions, its_regions = regions(packed, lists[listed])
        names[name, body] = len(recorded)
        expressions.append(its_expressions)
        recorded.append(its_regions)
    wanted = regions_of_mutants(recorded, mutants)

    def read_layout(name):
        """Where the counters of each function with mutants are: [(offset, bytes, number of the function)]."""
        layout, found = (folder / "layouts" / name).read_bytes(), []
        distance, = struct.unpack("<Q", layout[-8:])
        for at in range(0, len(layout) - 8, RECORD):
            name, body, counters = struct.unpack_from("<QQQ", layout, at)
            count, = struct.unpack_from("<I", layout, at + 48)
            function = names.get((name, body))
            if function in wanted:
                found.append(((counters - distance + at) % 2**64, count * 8, function))
        return found

    layouts, known, done, reached_by = {}, {}, [], defaultdict(int)
    for test in tests:
        head, _, packed = (folder / "tests" / test).read_bytes().partition(b"\n")
        head, at, reached = json.loads(head), 0, set()
        for name, size in head["parts"]:
            counters = zlib.decompress(packed[at:at + size])
            at += size
            if name not in layouts:
                layouts[name] = read_layout(name)
            for offset, length, function in layouts[name]:
                own = counters[offset:offset + length]
                if own.count(0) == length:
                    continue
                if (function, own) not in known:
                    counts = struct.unpack(f"<{length // 8}Q", own)
                    known[function, own] = [index for index, counter in wanted[function]
                                            if count_of(counter, expressions[function], counts)]
                reached.update(known[function, own])
        for index in reached:
            reached_by[index] |= 1 << len(done)
        done.append([head["binary"], head["test"], head["seconds"]])
    return done, dict(reached_by)


def match(folder, mutants):
    """{"tests": [[binary, test, seconds]], "reached": [for each mutant, the tests that reach it, one bit each]}"""
    programs = defaultdict(list)
    for path in sorted((folder / "tests").iterdir()):
        with open(path, "rb") as file:
            programs[json.loads(file.readline())["program"]].append(path.name)
    places = [{name: mutant[name] for name in ("file", "span", "function", "genre")} for mutant in mutants]
    work = sorted(((path, tests, places, folder) for path, tests in programs.items()), key=lambda one: -len(one[1]))
    tests, reached = [], [0] * len(mutants)
    with ProcessPoolExecutor() as pool:
        for its_tests, reached_by in pool.map(read_program, work):
            for index, bits in reached_by.items():
                reached[index] |= bits << len(tests)
            tests += its_tests
    return {"tests": tests, "reached": [f"{bits:x}" for bits in reached]}


if __name__ == "__main__":
    if "REACHED_CRATES" not in os.environ:
        sys.exit("scripts/nightly_mutants.py uses this file; see `nightly_mutants.py reach`")
    if Path(sys.argv[1]).name.startswith("rustc"):
        as_rustc(sys.argv[1:])
    sys.exit(as_test(sys.argv[1:]))
